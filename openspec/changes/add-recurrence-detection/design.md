# Design

## Context

Builds on `add-camt-import` (transactions with creditor ID, mandate, IBAN, normalised fields;
transfer links). The detector lives in `restgeld-core` and is pure: input = transactions plus
stored user decisions, output = series with members, statistics and confidence. Persistence and
UI wrap it. The user's rules from the brainstorm: below 100 % nothing is decided silently in the
strict mode; obvious cases (salary on similar days with the same amount, rent) count automatically;
the threshold exists but is hidden under "Advanced" because it confuses users.

## Goals / Non-Goals

**Goals:**
- Deterministic, explainable detection whose results are stable across re-runs.
- User decisions are never overwritten by a re-run.
- Fast enough to re-run on every import (10,000 transactions in well under a second).

**Non-Goals:**
- Category guessing (no merchant category codes in CAMT; "Supermarket" vs "Fuel" is the user's
  naming via edit/merge).
- Machine learning or online services.
- Logos/icons for merchants (the user ruled out fake icons).

## Decisions

### D1 Pipeline
1. Filter: drop transfers, user-removed members and transactions matched to planned entries.
2. Key: `mandate:<creditorId>/<mandateRef>` > `iban:<IBAN>` > `name:<normalised>`; split by sign.
   The name is the ultimate counterparty when present, else the counterparty name, else (credit
   card entries) the merchant part of the remittance text: the GLS card export carries one
   constant party name on every debit and puts the merchant into a single `Ustrd` line
   (found by count-only inspection of the user's export, 10 Dec 2026).
   A user merge maps several keys to one series id before step 3.
3. Per candidate (sorted by date): try fixed-series fit for each cadence; if none fits and the
   debit-count rule holds, build a spending group; otherwise discard.
4. Score confidence; apply certain rule; compute ended state relative to the data date of the
   account of the series' latest booking (that account's newest booking date), not the wall clock
   and not the newest booking over all accounts: accounts are exported at different times, and an
   older export of one account must neither end its series nor skip their dates. Group windows and
   the occurrences still expected use the same date.
5. Merge with stored decisions (D4) and emit.

### D2 Cadence fit
For each cadence compute intervals between consecutive occurrences; monthly-type cadences use
calendar months with day-of-month anchors (anchor = median day; days ≥ 28 collapse to "end of
month"). An occurrence fits if within the tolerance table in the spec. Allow at most one missed
period inside the history for detection (not for the certain rule). Pick the cadence with the most
fitting intervals; ties go to the longer cadence. Weekend/holiday shifts are absorbed by the
tolerance; no holiday calendar.

### D3 Confidence score
`conf = round(100 · K · (0.40·R + 0.30·A + 0.30·C))`, capped at 99 unless the certain rule holds
(then exactly 100).
- K key strength: mandate 1.0, IBAN 0.9, name 0.75.
- R regularity: fixed = share of intervals in tolerance; group = share of periods in the window
  with at least one debit.
- A amount stability: fixed = 1 − min(1, coefficient of variation of amounts after the last level
  change); group = 1 − min(1, CV of period sums).
- C count: min(1, (n − 1) / 5).
Weights are constants in one place with unit tests pinning example scores, so tuning is explicit.

### D4 Persistence and stable identity
Detected series are not stored: detection is a pure function of the transactions plus the user's
decisions and runs in milliseconds, so it is recomputed after every change. The series key (JSON)
is the stable identity. Only the user's side is stored:
`series_decisions(key, decision none|confirmed|rejected, estimate_choice, user_name,
user_amount_cents, user_cadence, user_anchor, restored_at)`,
`series_member_overrides(tx_id, target_key NULL)` and `series_merges(key, target_key)` (a merge of
a merge target re-points its sources, so no chains). The detector never writes these tables.
An edited rhythm (`user_cadence`, `user_anchor`) reaches the detector as an option and replaces the
detected one there: a fixed series then ends two edited periods plus tolerance after its last
booking, and a group is summed per week or per month as chosen (the dialog offers only those two
for groups, the only periods a group has). As the detector already applies a stored rhythm, the
dialog shows it as the current value, and saving it unchanged keeps it instead of dropping it.
While `restored_at` is set and no occurrence arrived after it, the detector does not set `ended`;
the app clears it once a newer occurrence exists. "Restore" stores the date of the
series' latest booking, not today: the bank data lags behind today, so the next booking may be
dated before the day of the restore and must still end it. UI section: certain or confirmed →
"Detected with certainty" (tag "Confirmed" if confirmed, else "Certain, counts automatically");
rejected → "Rejected"; ended → "Ended"; else "To review". Name default = most frequent raw counterparty
name, trimmed of legal forms.

### D5 Groups
Window: last 26 weeks (weekly) or 6 months (monthly) before the data date. Period sums include
zero periods inside the window after the first purchase. Percentile = nearest-rank. Groups also
store their typical posting day. All three statistics are over the period sums (magnitudes, a
higher spend is cautious): average = mean, cautious = max(p80, mean), optimistic = min(p20, mean).
Skewed spending (many small months, one large, as with PayPal) puts p80 below the mean.

Revised after testing with real bank exports: "at least 4 debits in 90 days" let one random
purchase a month behind a payment processor become a group with confidence 97, while supermarket
girocard debits were missed (a new mandate per purchase made every booking its own key; a chain's
debits can move from the store's own name to a network operator with the chain as ultimate
creditor). Now: the habit rule
(2/3 of the last 6 months, ≥ 2 purchases per month with purchases, ≥ 1 for everyday chains),
purchases > 5 × the median purchase are one-offs outside the group, group confidence uses the
name key factor (a mandate proves a contract, not a habit), and creditors with single-use
mandates are keyed by creditor ID (plus merchant for payment processors).

### D5c Parts, gaps and user series

One merchant can carry several subscriptions (creators on one platform, app stores). Between
keying and fitting, each counterparty is split (`detect/parts.rs`): user series take the bookings
within 10 % of their amount first; then, unless the rest is one clean fixed series, the rest is
grouped by amount (5 %) and each group that is a fixed series on its own, at the same price to
the cent, becomes a candidate. A part's key is the counterparty key plus its first price: the most
frequent amount of its earliest amount group (`SeriesKey.part`, omitted from the JSON when empty,
so other keys keep their text). Same-price is the guard against random purchases that happen to
cost about the same. Groups one after the other that form one fixed series are joined (a price
change), and the joined part keeps the first price in its key: decisions are stored under the key,
so a price rise must not turn a confirmed part into a new, undecided one. A single group needs no
part key: it becomes the counterparty's series.

Monthly series with gaps: subscriptions paid now from the bank account, now from a wallet balance
skip months. When no cadence fits, a monthly fit accepts gaps up to 3 months if half the months
are covered and every booking is on the anchor day within tolerance; regularity is the coverage.

User series ("Make recurring") are stored in `series_rules` and confirmed at creation. The
user selects bookings of one counterparty in "Transactions" (checkboxes, header box for all visible);
the rule (`detect::SeriesRule`) is the amount range of the selection with 10 % margin, an optional
purpose text the remittance must contain, the rhythm ("Auto" refits it on every run, falling back
to the one found at creation) and the amount mode (mean or highest of the last 12 months, or
latest). Bills that differ every month (a phone contract) are no fixed series and no spending
group; a range plus a text is what keeps the next bill in and a device bought on the same
contract out. The key's part is the mean selected amount. Unselected bookings the rule would take
are taken out of every series for a selection of several (the user chose exactly), and taken
along for a single click (the Patreon case: one click makes all 6.85 € debits one series). User
series bypass acceptance rules, so one booking is enough (a yearly payment seen once). A rhythm
edited in "Detected" replaces the rule's, also "Auto", and drives the ended check. Not built:
splitting one amount group by day when two subscriptions cost the same; no test data needed it
yet.

### D5a Outliers and exclusions
Before the fixed-series fit, members whose magnitude deviates more than 50 % from the candidate's
median are set aside unless a level change explains them (all later members at the new level).
Set-aside transactions stay unassigned (so they feed the unassigned-spending estimate of the
forecast change, where a 6-month median dampens single spikes). Transactions matched to a planned
entry are filtered out in step 1.

### D5b Mockup deviations (spec wins)
The HTML mockup predates some decisions: the threshold there defaults to 50 (spec: 0), the toast
lasts 3.2 s (spec: 5 s), the fuel group says "every 2 weeks" (groups are per week or per month),
and a credit-card "Transfer" card appears under "Detected with certainty" (transfers are not shown
on "Detected").

### D6 UI
- Cards: one GPUI component; layout grid as mockup v2 (name block, sparkline 96 px, basis, confidence
  120 px, amount 120 px, actions). Buttons 50×50, radius 14.
- Fly-out: the coloured ring appears at once (green for ✓, red for ✗) while the card translates
  ±70 % of its width and fades to 0 over 170 ms (ease-in), then the gap collapses over 80 ms
  (ease-out): 250 ms in total. Reduced motion: remove instantly. (The HTML mockup used slightly
  longer timings; the spec budget wins.)
- Decisions are written immediately; the toast holds the previous state for undo.
- Badge count = undecided series (state detected), regardless of mode.

### D7 Performance
Detector is O(n log n) over transactions (sort + group). It runs synchronously together with the
forecast after every import and every decision (add-balance-forecast design D1, Recalculation:
10,000 transactions take about 7 ms in release builds), so no background task is needed.

## Risks / Trade-offs

- [Name normalisation over-merges (two different shops share a normalised name)] → user can
  split by rejecting and the IBAN key wins when present; a fixture suite of real-looking names
  guards regressions.
- [Weekly groups underestimate rare big shops] → cautious p80 default; the forecast also carries a
  separate baseline for unassigned spending (`add-balance-forecast`).
- [Certain rule too strict for income that varies slightly (overtime)] → such income shows with high
  confidence and one click confirms it; it counts meanwhile in Automatic mode.
- [Animation budget] → measured in a GPUI test with a fake clock.

## Migration Plan

Additive migration with the new tables. Detection runs once on existing transactions at first start
after the upgrade.

## Open Questions

- Confidence weights may need tuning after running on the user's real history (task 6.1); tuning
  changes constants and pinned test values only.
