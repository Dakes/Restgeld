# Proposal

## Why

The forecast is only as good as what restgeld knows will happen again. The user does not want to
type in rent, salary or the weekly supermarket by hand: restgeld should find recurring income and
spending in the imported history, say how sure it is, count the obvious ones (same salary, same
rent) automatically, and let the user accept or reject the rest quickly.

## What Changes

- Detection of recurring series per counterparty: fixed series (rent, salary, subscriptions, also
  with a changed amount such as a salary raise) and spending groups with varying amounts (a
  supermarket chain), each with a cadence, an expected amount and a confidence of 0–100.
- A strict "certain" rule (confidence 100) for series that count automatically in every mode.
- Two modes for everything below 100: "Automatic" (counts at once, shown as not yet confirmed)
  and "Only after confirmation" (counts only after confirmation); an optional confidence threshold
  under "Advanced".
- Groups estimate by average or cautiously (80th percentile), chosen per group, default cautious.
- Series that stopped are recognised as ended and drop out of the forecast.
- "Detected" screen: one column of wide cards with square ✗/✓ buttons, fly-out animation, undo,
  edit, merge of groups, and lists of rejected and ended series.

## Capabilities

### New Capabilities

- `recurrence-detection`: finding recurring series in transactions, their cadence, amounts,
  confidence, the certain rule, ended series, and how user decisions persist across re-detection.
- `detection-review`: the "Detected" screen and settings through which the user confirms, rejects,
  edits and merges detections and chooses the counting mode.

### Modified Capabilities

None. (The review badge slot and the transaction list's series tags were already specified in
`bootstrap-workspace` and `add-camt-import`.)

## Impact

- `restgeld-core`: `Series`, cadence model, normaliser, detector, confidence scoring.
- `restgeld-store`: tables for series, series membership and user decisions.
- `restgeld` app: "Detected" screen, detection settings, badge count wired to pending detections.
- Depends on `add-camt-import`. `add-balance-forecast` consumes counted series.
