# Design

## Context

Builds on `add-camt-import` (balances, transactions, transfer links, settlement relation) and
`add-recurrence-detection` (counting series with expected/average/cautious/optimistic amounts,
anchors, pending occurrences). The brainstorm fixed the meaning of the main number: free to spend
always uses the cautious edge of the band; the group estimate choice (average vs cautious) only
moves the expected line.

## Goals / Non-Goals

**Goals:**
- One pure, deterministic engine in `restgeld-core` that produces every number on the overview.
- Fast enough to recompute on every change without caching tricks.

**Non-Goals:**
- Interest, inflation, investment returns, taxes.
- Probabilistic (Monte Carlo) bands; three explicit scenarios are easier to explain.
- Budgets or spending limits per category.

## Decisions

### D1 Engine shape
`forecast(input, settings, today) -> Forecast` where input holds accounts (anchor balance and data
date), counting series with their upcoming occurrences, open planned entries, the unassigned
baseline, and settlement relations. The engine simulates day by day per account and scenario
(3 × accounts × ≤ 760 days ≈ trivial), producing `Vec<DayPoint { date, per_account[3], total[3] }>`
plus derived values: free to spend, lowest cautious point, end values, first tight date and
shortfall, next-30-days events. History (past balances) is computed by the store from the anchor
backwards (camt D4) and passed through for the chart.

Recalculation: detection, the unassigned estimate and the forecast (`Analysis::compute`, a pure
function of the loaded data) run synchronously after every import, series decision, entry change
and settings change, not on the background executor. Real data takes about 1 ms; the benchmark
test (10,000 synthetic transactions on four accounts over three years, 24-month horizon) takes
about 7 ms in release builds against its 300 ms limit. A background task would add cancellation
and stale results for no visible gain; should the data ever outgrow this, the pure function can
move to the background executor unchanged.

### D2 Event generation per scenario
- Fixed series: same amount in all scenarios (user override wins), dates from the series'
  upcoming occurrences; pending (late) occurrences book on the day after the data date. A series
  books on the account of its latest occurrence.
- Groups: one booking per period on the typical day; expected = chosen estimate (default
  cautious, so expected = cautious unless the user picks average), cautious = p80, optimistic = p20.
- Planned One-off/Recurring: same in all scenarios.
- Planned Range: least/most favourable as in the spec; "favourable" means later and smaller for
  expenses, earlier and larger for income. Mid date = window midpoint rounded down.
- Unassigned baseline: monthly amount per scenario ÷ days of that month, booked daily, split over
  accounts by their share of unassigned debits (spec). "Unassigned" = not a member of a series
  that currently counts, not a transfer, not matched to a planned entry; so debits of rejected,
  ended or not-yet-counting series flow back in, and the baseline is recomputed whenever mode or
  threshold changes. Window: last 6 full months before the oldest data date; months that ended
  before the first booking are left out, as a month without data is no evidence of spending
  nothing (with two months of history the estimate is the median of those two).
- Card settlement: on the settlement day, move the card's simulated balance (per scenario) to the
  settlement account. Settlement day = most common day of month among the last 3 linked
  settlements, default 2. When the card's data is newer than the settlement account's, the card's
  start balance already contains settlements the settlement account does not show yet: credits
  on the card after the settlement account's data date that are marked as transfers or fall on
  the settlement day are debited on the settlement account on their date, so the total does not
  count that money twice.

### D3 Free to spend and warnings
`min_cautious = min(total.cautious[d] for d in today..=end)`; free = max(0, floor10(min −
buffer)). If the data date is after today (cannot happen) or before today, days between data date
and today are simulated but excluded from the minimum (they are already history in reality).
Tight warning uses the first day with cautious total < buffer in the same range.

### D4 Planned entries storage and matching
Table `planned_entries(id, kind, name, note, direction, account_id, amount_cents, amount_min_cents,
amount_max_cents, date, date_from, date_to, cadence, end_date, status open|done, matched_tx_id,
created_at)` and `planned_match_rejections(entry_id, tx_id)`. The matcher runs after import and
on entry creation over transactions after the entry's creation date minus 30 days. One transaction
can be suggested for at most one entry (best fit by amount distance, then date distance).

### D5 Chart component
Custom GPUI element drawing with paths: polyline for past and expected (one point per day,
simplified to pixel resolution), a filled polygon for the band, dashed buffer line, tinted zone,
markers. Hover maps x to the nearest day; tooltip is a small overlay positioned within bounds.
Draw-in animation: animate a clip rectangle's width from 0 to full over 450 ms (cheaper and
smoother than dash offsets) and band opacity over the last 200 ms. Y axis: nice round ticks
(1/2/2.5/5 × 10^n), labels via the format module; X axis: month labels every other month, year
suffix in January.

### D6 Screens
- "Overview" layout as mockup v2: hero left, three fact cards right, chart card, then next 30
  days and review hint side by side. Warnings sit under the hero sentence.
- "Planned": suggestion strip on top (same square ✓/✗ buttons and fly-out as "Detected"), entry
  cards, collapsed "Done". The side panel slides in over 200 ms with a dimmed backdrop; Escape
  and backdrop click close it.
- Hero count-up: interpolate over 450 ms (motion CHART) with ease-out; it is a data display, so
  the shell's 500 ms data-display budget applies. Reduced motion shows the value at once.

### D7 Settings
Buffer (default 100000 cents), horizon (6/12/24, default 12), unassigned estimate on/off (default
off, user decision 2026-12-11: restgeld is about avoiding non-routine spending, so an average of
it must not fill the forecast unasked), past range for the chart (3/6/12, default 6; stored, but
set from the chart's own control).

## Risks / Trade-offs

- [Unassigned baseline double-counts spending that a new group will later cover] → the baseline is
  recomputed after every detection run from what is still unassigned.
- [Recurring planned entries can duplicate a detected series] → accepted for now; the Planned card
  shows a hint when a counting series has the same account, direction and rhythm, an amount
  within 10 %, and an expected booking within the rhythm's tolerance of the entry's next date
  (no automatic de-duplication). Amount alone gave false hints: unrelated payments often cost
  about the same.
- [Cautious scenario too pessimistic for users with very variable spending] → the band is visible,
  and the buffer is under the user's control.
- [Stale data shifts everything] → stale-data note and data-date-based start (spec).

## Migration Plan

Additive migration for planned entries and rejections. No data changes.

## Open Questions

None.
