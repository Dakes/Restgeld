# Tasks

## 1. Detection

- [x] 1.1 `is_habit` (`detect/group.rs`): purchases in at least half of the window's months and on average at least 1.5 per month with purchases (1 for everyday chains). Tests `an_everyday_chain_in_half_the_months_is_a_group`, `one_and_a_half_purchases_per_month_with_purchases_make_a_habit`; `rare_spending_is_no_group` now has about one purchase a month (four in three months), which stays no habit
- [x] 1.2 A spending group ends three periods plus tolerance after its last purchase (`ENDED_AFTER_PERIODS`). Test `a_spending_group_ends_after_three_empty_months`
  - 2026-12-18: the three new tests fail on the old rules and pass on the new ones.

## 2. Demo and checks

- [x] 2.1 The demo's ARAL fill-ups (every other month) are a group: `demo_yields_the_expected_series` and `mixed_state_sections` expect it
- [x] 2.2 `check_import` on the export files before and after: no new group; one payment-processor group that the old rule had ended counts again. All workspace tests pass.
