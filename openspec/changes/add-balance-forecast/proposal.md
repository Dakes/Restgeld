# Proposal

## Why

This is the point of restgeld: answer "how much can I spend or invest now without it getting
tight in the next 12 months" and show how the balance develops, past and future. It combines the
imported balances, the counted recurring series, and what the user knows is coming (a holiday, a
utility back-payment of unknown size in a known window).

## What Changes

- Manual planned entries: one-off, recurring, and range entries (amount from/to, date window) that
  appear as a spread in the forecast until the real transaction arrives; matching of arriving
  transactions to entries with a confirmation.
- A daily forecast per account and for all accounts together over 6/12/24 months (default 12),
  with an expected line and a band from a cautious to an optimistic scenario, including an
  estimate for spending that no series covers.
- "Free to spend": the lowest cautious total balance in the horizon minus a user buffer.
- "Overview" screen: the big free-to-spend number, key facts, the chart with past and future,
  account switch, next 30 days, review hint, warnings for stale data and tight months.
- "Planned" screen with the side panel for new entries, and forecast settings (buffer, horizon,
  unassigned-spending estimate).

## Capabilities

### New Capabilities

- `planned-entries`: entries the user adds by hand, their kinds, the "Planned" screen, and matching
  to real transactions.
- `balance-forecast`: how future balances, the band and the free-to-spend amount are computed.
- `overview-screen`: the "Overview" screen presenting the forecast.

### Modified Capabilities

None.

## Impact

- `restgeld-core`: forecast engine (pure, daily simulation), planned-entry model and matcher.
- `restgeld-store`: tables for planned entries and match decisions; settings for buffer, horizon,
  unassigned-spending estimate.
- `restgeld` app: "Overview" and "Planned" screens, chart component.
- Depends on `add-camt-import` and `add-recurrence-detection`.
