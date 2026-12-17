# Spec Delta

## ADDED Requirements

### Requirement: Long histories
When all of a counterparty's occurrences are no series, its occurrences of the last 12 months before its data date SHALL be judged alone, by the same rules, and a series found there SHALL be its series; older occurrences SHALL stay unassigned. An amount group that recurs on its own to the cent and has ended SHALL not hide such a current series. A fetch brings years of history, and an earlier pay level, payday or long gap must not hide what recurs now.

#### Scenario: Two raises with amounts that differ by cents
- **WHEN** a salary stood at one level for nine months and at a 13 % higher one for sixteen, with amounts that differ by a few euros within each level and one bonus in each, then 2.5 % more after one arrears month
- **THEN** one current monthly income series with the latest amount exists

#### Scenario: New payday after a gap
- **WHEN** an employer paid on the 25th for nine years and, after four months without pay, on the 10th for the last three
- **THEN** one current monthly income series of the recent payments exists

#### Scenario: Whole history is a series
- **WHEN** three years of the same pension each month are a series as a whole
- **THEN** that series holds all 36 occurrences

#### Scenario: Old level to the cent
- **WHEN** a salary was exactly 2 650.00 EUR every month for nine months, then rose by 13 % and later by 2.5 %, with amounts that differ by a few euros within each later level
- **THEN** one current monthly income series with the latest amount exists, and the old level is no ended series of its own

#### Scenario: Rent to the cent, then varying
- **WHEN** rent was exactly 750.00 EUR for a year and a half, then about 812 EUR differing by a few euros each month, a year later 5 % more, with one back payment of utilities
- **THEN** one current monthly rent series with the latest amount exists, so the forecast counts the current rent

## MODIFIED Requirements

### Requirement: Price change and single recurring amount
Two amount groups that recur on their own, one after the other, SHALL be joined when together they are a fixed series without outliers. A part's first price SHALL be the most frequent amount of its earliest group; a join SHALL keep it in the key, so the user's decisions stay. A single group that recurs on its own SHALL be the counterparty's series, without a part, unless the counterparty is a fixed series (outliers set aside) or a spending group, or Long histories replaces the ended group.

#### Scenario: Price change with a stray purchase
- **WHEN** a streaming service charged 9.99 EUR for three months, then 12.99 EUR for three months, with one other purchase between
- **THEN** one monthly series with the latest amount 12.99 EUR exists and the purchase is not part of it

#### Scenario: Confirmed part after a price rise
- **WHEN** the user confirmed the 2.38 EUR Patreon part, and that creator then charges 2.75 EUR for three months while the 6.85 EUR part goes on
- **THEN** the 2.38 EUR and 2.75 EUR debits form one part that keeps the key of 2.38 EUR, is still confirmed and expects 2.75 EUR

#### Scenario: Ended subscription among purchases
- **WHEN** an e-book flat rate of 7.99 EUR was charged monthly for two years and cancelled eight months ago, among single e-book purchases of different prices at the same shop, and nothing of the shop recurs now
- **THEN** the flat rate is one ended monthly series with all 24 occurrences, and the purchases stay unassigned
