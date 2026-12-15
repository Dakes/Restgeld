# balance-forecast Specification

## Purpose

Computes how the balance of each account and of all accounts together develops day by day over
the next months, as an expected line with a cautious-to-optimistic band, and derives how much
money is free to spend now without falling below the user's buffer.

## Requirements

### Requirement: Forecast start
An account's data date SHALL be the later of its balance date and its newest booking date; its start balance SHALL be the current balance plus transactions booked after the balance date. The forecast SHALL simulate every day from the data date to the horizon end. The horizon end SHALL be the last day of the month that lies the horizon length (6, 12 or 24 months, default 12) after today.

#### Scenario: File without balance
- **WHEN** the balance is 1,000 EUR dated 30 Nov and a later file without balance adds −200 EUR booked on 5 Dec
- **THEN** the data date is 5 Dec and the forecast starts at 800 EUR

#### Scenario: Default horizon
- **WHEN** today is 10 Dec 2026 and the horizon is 12 months
- **THEN** the forecast runs to 31 Dec 2027

### Requirement: Forecast inputs
The forecast SHALL include exactly: upcoming occurrences of counting series, open planned entries, the unassigned-spending estimate when enabled, and credit-card settlements. Rejected or ended series, done entries and transactions already booked SHALL not be included.

#### Scenario: Booked salary is not counted twice
- **WHEN** the December salary is already imported and the series expects the next one on 28 Jan
- **THEN** the forecast contains no further December salary and one on 28 Jan

### Requirement: Scenarios
The forecast SHALL compute three daily scenarios. Expected: fixed series at their amount, groups at the chosen estimate, ranges at mid amount on mid date. Cautious: groups at their 80th percentile, ranges at the least favourable amount on the least favourable date. Optimistic: groups at their 20th percentile, ranges at the most favourable amount and date.

#### Scenario: Range in the scenarios
- **WHEN** an expense range of 200–600 EUR between 1 Mar and 31 May exists
- **THEN** cautious books −600 on 1 Mar, expected −400 on 15 Apr, and optimistic −200 on 31 May

#### Scenario: Income range
- **WHEN** an income range of 0–900 EUR between 1 Jun and 30 Sep exists
- **THEN** cautious books 0 on 30 Sep and optimistic +900 on 1 Jun

### Requirement: Unassigned spending estimate
When enabled (default off), the forecast SHALL add daily spending for debits that belong to no counting series, no transfer and no matched planned entry: per month of the last 6 full months, the sum of such debits; expected uses the median, cautious the 80th, optimistic the 20th percentile, spread evenly over each month's days. Months that ended before the first booking SHALL be left out.

#### Scenario: Bookshop and train tickets
- **WHEN** unassigned debits summed 180, 240, 200, 310, 190 and 220 EUR in the last six months
- **THEN** the expected scenario spends 210 EUR per month spread over the days

#### Scenario: Short history
- **WHEN** the first booking is from 3 Oct, every account's data date is in December, and unassigned debits summed 200 EUR in October and 260 EUR in November
- **THEN** the expected scenario spends 230 EUR per month, the median of those two months, not of four empty months before them

#### Scenario: Rejected series still costs money
- **WHEN** the user rejected the series "Fuel" as a wrong detection
- **THEN** its debits are part of the unassigned spending estimate again

### Requirement: Unassigned spending per account
The unassigned spending estimate SHALL be booked on the accounts where those debits occurred, split by each account's share of them over the same 6 months.

#### Scenario: Most spending on the card
- **WHEN** 70 % of unassigned debits in the last 6 months were on the credit card account
- **THEN** 70 % of the estimate is booked on the card forecast and 30 % on the checking account

### Requirement: Total over accounts
The total forecast SHALL be the sum of all accounts. Transfers between own accounts, including credit-card settlements, SHALL not change the total.

#### Scenario: Settlement day
- **WHEN** the card balance of −742 EUR is settled from the checking account on 2 Jan
- **THEN** the total forecast has no step on 2 Jan from the settlement

### Requirement: Per-account forecast
Each account SHALL have its own forecast. Series and entries SHALL book on their account. For a credit card account the settlement SHALL move its whole balance to its settlement account on the card's settlement day each month (the day seen in past settlements, default the 2nd).

#### Scenario: Card sawtooth
- **WHEN** card spending accumulates to −700 EUR by 1 Feb and the settlement day is the 2nd
- **THEN** on 2 Feb the card forecast returns to 0 and the checking account forecast drops by 700 EUR

### Requirement: Settlements the card already shows
When a credit card's data is newer than its settlement account's, every credit the card received after the settlement account's data date that is marked as transfer or booked on the card's settlement day SHALL be debited on the settlement account on its date, as that account's next export will show it.

#### Scenario: Card exported later
- **WHEN** the checking account's data ends on 30 Nov, the card's on 5 Dec, and the card received its settlement of +742.18 EUR on 2 Dec
- **THEN** the checking account forecast is debited 742.18 EUR on 2 Dec, so the settled money is not counted on both accounts

### Requirement: Free to spend
"Free to spend" SHALL be the lowest cautious total balance from today to the horizon end minus the buffer, rounded down to whole 10 units of the app's currency, and 0 when that is negative. The buffer SHALL be a setting in that currency, default 1,000 (currency: Fixed amounts in currency units).

#### Scenario: Example
- **WHEN** the lowest cautious total balance is 3,359 EUR on 27 Jan and the buffer is 1,000 EUR
- **THEN** "Free to spend" is 2,350 €

#### Scenario: Already tight
- **WHEN** the cautious total falls to 600 EUR in March with a buffer of 1,000 EUR
- **THEN** "Free to spend" is 0 €

### Requirement: Tight warning
When the cautious total falls below the buffer within the horizon, the forecast SHALL report the first such date and the shortfall.

#### Scenario: Shortfall
- **WHEN** the cautious total is 600 EUR on 2 Mar 2027 with a buffer of 1,000 EUR
- **THEN** the warning names 2 Mar 2027 and a shortfall of 400 €

### Requirement: Stale data
The forecast SHALL report the oldest data date of all accounts. When it is more than 7 days before today, the app SHALL show that the forecast is based on data from that date and suggest importing.

#### Scenario: Old import
- **WHEN** the last import is from 20 Nov and today is 10 Dec
- **THEN** a note says the forecast uses data up to 20 Nov and offers to go to "Accounts"

### Requirement: Recalculation
The forecast SHALL recalculate after every import, series decision, planned-entry change and forecast setting change, and the new result SHALL be shown within 300 ms of the change for 10,000 transactions and a 24-month horizon.

#### Scenario: Change buffer
- **WHEN** the user changes the buffer from 1,000 to 1,500 EUR
- **THEN** "Free to spend" decreases by 500 € within 300 ms

### Requirement: Forecast settings
The settings section "Forecast" SHALL offer: Buffer (in the app's currency), Horizon (6 / 12 / 24 months) and "Include unassigned spending" (on/off), each with a one-line explanation, persisted immediately.

#### Scenario: Horizon 24
- **WHEN** the user picks 24 months
- **THEN** the forecast and chart extend to the end of the month 24 months ahead
