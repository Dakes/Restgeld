# Proposal

## Why

A spending group needs purchases in two thirds of the last six months, and two purchases per
month with purchases outside everyday chains. Real habits are often thinner: a supermarket that
is visited only every few weeks, or a second shop that takes over for a while, misses the two
thirds and is not in the forecast at all, although it costs money every other month. The
maintainer found such a supermarket on their fetched data (2026-12-17); with looser rules for a
test it showed as a group with a plausible estimate, and they decided to keep them.

When a habit may skip half its months, ending a group after two empty months ends it during a
pause the habit rule allows.

## What Changes

- Habit: purchases in at least half of the last six months (instead of two thirds), and on
  average at least one and a half purchases per month with purchases (instead of two); everyday
  chains keep one.
- A spending group ends three periods plus tolerance after its last purchase (instead of two);
  fixed series keep two.
- One random purchase a month stays no habit.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `recurrence-detection`: "Spending groups" (habit thresholds) and "Ended series" (three periods
  for groups).

## Impact

- `crates/restgeld-core/src/detect/group.rs` (`is_habit`, the ended date of a group), tests in
  `crates/restgeld-core/src/detect/tests.rs`.
- More groups are found and count in the forecast, so "free to spend" can drop. The demo now has
  an ARAL group (fuel every other month): `demo_yields_the_expected_series` and
  `mixed_state_sections` expect it, and the "Detected" screenshots show one more card.
