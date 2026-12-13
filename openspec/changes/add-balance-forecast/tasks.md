# Tasks

## 1. Planned entries core

- [x] 1.1 Add `PlannedEntry` (one-off, recurring, range) with validation to `restgeld-core`; verify unit tests for each validation rule in the spec
- [x] 1.2 Implement the matcher (fit windows, one entry per transaction, rejections respected) and overdue status; verify tests for the back-payment, rejection and missed-window scenarios
- [x] 1.3 Add the migration and store functions for entries and match rejections; verify migration and round-trip tests

## 2. Forecast engine

- [x] 2.1 Implement horizon calculation and per-account daily simulation from the data date; verify tests for the default-horizon scenario, a stale data date and the file-without-balance scenario
- [x] 2.2 Implement event generation for series, groups, planned entries, ranges and pending occurrences in three scenarios; verify tests for the expense and income range scenarios and the booked-salary-not-twice scenario
- [x] 2.3 Implement the unassigned-spending baseline with per-account split and recomputation on mode/threshold change; verify the median test with the spec's six monthly sums, the rejected-series test and the 70/30 split test
- [x] 2.4 Implement card settlement moves and the totals; verify tests for the card sawtooth and that settlements leave the total unchanged
- [x] 2.5 Implement free to spend, lowest point, end values, tight warning and next-30-days events; verify tests for the 2,350 € example, the already-tight case and the shortfall scenario
- [x] 2.6 Add a benchmark test: 10,000 transactions, 24-month horizon, full recompute under 300 ms in release mode (measured about 7 ms)

## 3. Wiring

- [x] 3.1 Recompute on import, series decision, entry change and settings change, synchronously (design D1, Recalculation); verify an integration test with the demo data that changing the buffer changes free to spend by the same amount
- [x] 3.2 Add forecast settings (buffer, horizon, unassigned estimate, past range) to settings and the settings screen; verify GPUI tests for persistence and the horizon-24 scenario

## 4. "Overview" screen

- [x] 4.1 Build the hero with count-up, sentence, warnings and the three facts; verify GPUI tests for texts in German and English with fixed forecast input
- [x] 4.2 Build the chart element (lines, band, buffer zone, lowest point, legend, axes) with draw-in animation; verify a GPUI test of the computed geometry for a fixed dataset and a screenshot check against the mockup
- [x] 4.3 Add hover guide and tooltip, account switch, past-range control; verify GPUI tests for tooltip contents (past and future day) and the checking account view
- [x] 4.4 Build next-30-days list and review hint card; verify GPUI tests for the rent row, settlement row as "Transfer ±€0", and the hint hiding at zero

## 5. "Planned" screen

- [x] 5.1 Build entry cards (kind tag, range bar, status tags), "Done" list, edit, delete, mark done; verify GPUI tests for the range card scenario
- [x] 5.2 Build the side panel with kind switch, validation messages and the worst-case hint; verify GPUI tests for creating each kind and the swapped-range error
- [x] 5.3 Build the match suggestion strip with ✓/✗ and fly-out; verify GPUI tests for confirm and reject
- [x] 5.4 Show the unassigned-spending estimate as an automatic entry with on/off; verify GPUI test that switching it off changes the forecast
- [x] 5.5 Add German and English texts for all new strings; verify the catalogue parity test

## 6. End-to-end check

- [x] 6.1 Run `restgeld --demo` and compare the overview with mockups/ui-v2.html in light and Mocha themes; capture screenshots and hand them to the user for acceptance
- [x] 6.2 Run with the user's real data and walk through the overview with them; record any forecast surprises as tests
  - Both accepted by the owner, who uses the overview with real data daily; the README screenshots come from `--demo` (2026-12-13).

## Workflow follow-up

- Archive after the user accepts the overview with real data.
