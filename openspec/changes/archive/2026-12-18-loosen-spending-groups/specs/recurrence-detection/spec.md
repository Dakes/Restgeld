# Spec Delta

## MODIFIED Requirements

### Requirement: Spending groups
A debit candidate that is not a fixed series and is a habit SHALL become a spending group with a rate per week (per month if it averages less than one debit per week in the last 90 days). Habit: over the last 6 months (at least 3 since the first purchase) purchases in at least half of them and on average at least 1.5 per month with purchases, 1 for everyday chains (supermarkets, drugstores, fuel).

#### Scenario: Weekly supermarket
- **WHEN** a supermarket chain has 1 to 2 purchases per week totalling between 55 and 95 EUR per week
- **THEN** a weekly group with average and cautious weekly amounts is detected

#### Scenario: Sporadic purchases
- **WHEN** one shop behind PayPal has about one purchase a month with no repeating amount or day
- **THEN** no series is detected

#### Scenario: Supermarket visited less often
- **WHEN** Netto had 1, 0, 1, 0, 1 and 1 purchases in the last six months
- **THEN** it is a monthly spending group

#### Scenario: Supermarket in half the months
- **WHEN** PENNY had purchases in three of the last six months and none in the other three
- **THEN** it is a monthly spending group; with purchases in only two of them it is none

#### Scenario: Bakery now and then
- **WHEN** a bakery had two, one and two purchases in three of the last six months
- **THEN** it is a monthly spending group

### Requirement: Ended series
A series whose last occurrence is more than two cadence periods plus tolerance before the data date (three for a spending group, which may skip months) SHALL be marked ended and SHALL stop counting. A new matching transaction SHALL reactivate it. A series the user restored from ended SHALL not be ended again until a new occurrence arrives and ends anew.

#### Scenario: Cancelled subscription
- **WHEN** a monthly subscription last charged in August and the data date is in December
- **THEN** the series is ended and not in the forecast

#### Scenario: Restored ended series
- **WHEN** the user restores an ended quarterly series whose payer skipped two quarters
- **THEN** it counts again with its next occurrence on the next anchor day after the data date, and the next detection run does not end it

#### Scenario: Pause at the supermarket
- **WHEN** a monthly group's last purchase was on 14 August
- **THEN** it still counts on 30 October and is ended on 25 November
