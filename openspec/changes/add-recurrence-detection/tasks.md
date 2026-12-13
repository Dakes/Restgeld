# Tasks

## 1. Core model

- [x] 1.1 Add `Series`, `SeriesKind`, `Cadence`, `Anchor`, `DetectorStatus`, `UserDecision` and the counting rule to `restgeld-core`; verify unit tests for the counting rule in both modes with threshold, including rejection winning over certainty
- [x] 1.2 Implement name normalisation and series keys; verify a table test with at least 20 real-looking counterparty strings (branches, legal forms, "//" suffixes, umlauts)

## 2. Detector

- [x] 2.1 Implement cadence fitting with the tolerance table and end-of-month anchors; verify tests for each cadence, weekend shifts, 31/28/31 month ends and one missed period
- [x] 2.2 Implement fixed series with amount-change handling; verify tests for subscription, 5 % variation, and the salary raise example from the spec
- [x] 2.3 Implement spending groups (period sums, mean, p80, p20, typical day); verify tests with a generated weekly supermarket and a monthly-rate group
- [x] 2.4 Implement confidence scoring and the certain rule; verify tests pinning example scores and the rent/gap scenarios
- [x] 2.5 Implement ended detection relative to the data date, reactivation and restored-from-ended handling; verify tests for a cancelled subscription, a reactivated one and the restored-ended scenario
- [x] 2.6 Implement upcoming occurrences including pending and missed occurrences and the series account; verify tests for the salary-not-yet-booked, missed-occurrence and subscription-moved-to-card scenarios
- [x] 2.7 Implement outlier set-aside and planned-entry exclusion; verify the annual back-payment test

## 3. Persistence

- [x] 3.1 Add the schema for decisions, member overrides and merges (series themselves are recomputed, design D4); verify migration and round-trip tests
- [x] 3.2 Implement re-detection merge that keeps user decisions, edits, estimate choices and merges; verify tests: confirm then import adds member without re-asking, rejected key not suggested again, edit survives re-run, restore works
- [x] 3.3 Hook detection into the post-import refresh and run it synchronously there (design D7); verify an integration test importing the demo data yields the expected series set (salary, rent, savings plan, utilities, o2, quarterly club fee, subscription, supermarket groups, fuel on the card, ended gym)

## 4. "Detected" screen

- [x] 4.1 Build the series card component per mockup v2 (one column, wide row, sparkline, confidence, amount and period); verify GPUI tests for the Stadtwerke card texts
- [x] 4.2 Build sections (To review sorted by confidence, Detected with certainty, collapsed Rejected and Ended) and the empty review state; verify GPUI tests for the mixed-state scenario
- [x] 4.3 Implement ✓/✗ with fly-out and collapse within 250 ms, toast with 5-second undo returning from the same side; verify GPUI tests with a fake clock for timing, state changes and undo
- [x] 4.4 Implement the group estimate choice with visible amounts updating the card; verify GPUI test of the average/cautious switch
- [x] 4.5 Implement edit dialog with reset, merge dialog, restore, and click-through to filtered "Transactions"; verify GPUI tests for each
- [x] 4.6 Wire the rail badge to the undecided count; verify GPUI test that confirming the last card hides the badge

## 5. Settings

- [x] 5.1 Add "Detected transactions" mode and the "Advanced" threshold slider to the settings screen, persisted, updating tags live; verify GPUI tests for mode switch and threshold scenarios
- [x] 5.2 Add German and English texts for all new strings including rhythm phrases ("monthly, around the 15th", "every 2 weeks"); verify catalogue parity test and formatting tests for rhythm phrases

## 6. Real-data check

- [x] 6.1 Run detection on the user's real history, review false positives/negatives with the user, tune weights or normalisation, and add anonymised regression fixtures; verify the regression tests pass
  - Done with the owner from 2026-12-11 on: `check_import` on the real exports, general rules for each miss, a test with invented data per case; the owner uses the detection daily (2026-12-13).

## Workflow follow-up

- Archive after the real-data review.
