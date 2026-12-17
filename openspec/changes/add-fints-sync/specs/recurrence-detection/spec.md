# Spec Delta

## ADDED Requirements

### Requirement: Long histories
When all of a counterparty's occurrences are no series, its occurrences of the last 12 months before its data date SHALL be judged alone, by the same rules, and a series found there SHALL be its series; older occurrences SHALL stay unassigned. A fetch brings years of history, and an earlier pay level, payday or long gap must not hide what recurs now.

#### Scenario: Two raises with amounts that differ by cents
- **WHEN** a salary stood at one level for nine months and at a 13 % higher one for sixteen, with amounts that differ by a few euros within each level and one bonus in each, then 2.5 % more after one arrears month
- **THEN** one current monthly income series with the latest amount exists

#### Scenario: New payday after a gap
- **WHEN** an employer paid on the 25th for nine years and, after four months without pay, on the 10th for the last three
- **THEN** one current monthly income series of the recent payments exists

#### Scenario: Whole history is a series
- **WHEN** three years of the same pension each month are a series as a whole
- **THEN** that series holds all 36 occurrences
