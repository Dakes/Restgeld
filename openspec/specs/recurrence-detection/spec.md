# recurrence-detection Specification

## Purpose

Finds recurring income and spending in the imported transactions, estimates when and how much
comes next, and states how sure that estimate is, so the forecast can use it.

## Requirements

### Requirement: Series identity
Transactions SHALL be grouped into candidate series by counterparty key and sign. The key SHALL be, in order of preference: creditor ID with mandate reference, counterparty IBAN, normalised counterparty name. Transfers and transactions the user removed from a series SHALL be ignored.

#### Scenario: Direct debit
- **WHEN** twelve monthly debits share creditor ID DE98ZZZ09999999999 and mandate M-123
- **THEN** they form one candidate series even if the counterparty name was spelled differently twice

#### Scenario: Income and refund separate
- **WHEN** a shop has five purchases and one refund
- **THEN** the refund is not part of the purchase series

### Requirement: Payment processors
Debits of payment processors (PayPal, Klarna, Adyen, Stripe and similar, recognised by the counterparty name) SHALL be keyed by the merchant: the ultimate creditor, else the merchant named in the remittance text ("Ihr Einkauf bei …", "Bestellung bei …"). With a known merchant the mandate reference SHALL not be part of the key. Such bookings SHALL show the merchant as name.

#### Scenario: Subscription behind PayPal
- **WHEN** PayPal debits Spotify monthly and many other shops at random under one mandate
- **THEN** Spotify forms its own monthly series and the other purchases are not lumped into one group

#### Scenario: New mandate per purchase
- **WHEN** Adyen collects a monthly Netflix fee with a new mandate each time and Netflix as ultimate creditor
- **THEN** the debits form one monthly series named Netflix

### Requirement: Name normalisation
Normalised names SHALL be lowercase, without legal forms (GmbH, AG, KG, SE, e.K., OHG, Co), branch or store numbers, location suffixes after "//" and punctuation, so that card payments at different branches of one chain share a key.

#### Scenario: Supermarket branches
- **WHEN** card payments read "REWE Markt GmbH Filiale 1234//Berlin/DE" and "REWE MARKT GMBH 0815"
- **THEN** both normalise to the same key

### Requirement: Fixed series
A candidate SHALL be a fixed series when it has at least 3 occurrences (2 for yearly; 2 for quarterly and half-yearly with a mandate or IBAN key and amounts within 5 %) whose intervals fit one cadence (weekly, every 2 weeks, monthly, quarterly, half-yearly, yearly) within tolerance, and amounts that are equal or vary by at most 5 %. Its expected amount SHALL be the latest amount.

#### Scenario: Subscription
- **WHEN** a counterparty has charged 10.99 EUR on about the 5th of each of the last 12 months
- **THEN** a monthly fixed series of −10.99 EUR around day 5 is detected

#### Scenario: Broadcasting fee
- **WHEN** the Beitragsservice debited 91.80 EUR in February (arrears) and 55.08 EUR in May and August under one mandate
- **THEN** a quarterly fixed series of −55.08 EUR is detected and the February debit is an outlier

### Requirement: Cadence tolerance
Dates SHALL fit a cadence when each interval deviates from it by at most: 1 day weekly, 2 days every 2 weeks, 4 days monthly, 7 days quarterly and half-yearly, 10 days yearly. Monthly cadences SHALL compare day of month, treating end-of-month days as one anchor.

#### Scenario: Weekend shift
- **WHEN** rent is booked on the 1st, but on the 3rd when the 1st is a Saturday
- **THEN** the series is still monthly around day 1

#### Scenario: End of month
- **WHEN** a payment is booked on 31 Jan, 28 Feb and 31 Mar
- **THEN** it is a monthly series anchored at the end of the month

### Requirement: Amount change
A fixed series whose amount changed once, with at least 2 equal occurrences after the change, SHALL remain one series and SHALL use the new amount.

#### Scenario: Salary raise
- **WHEN** salary was 3,450.00 EUR from June to August and 3,620.00 EUR from September to November
- **THEN** one monthly income series exists with expected amount 3,620.00 EUR

### Requirement: Occasional deviations
A fixed series SHALL tolerate occasional deviating amounts: when its last 2 occurrences lie within 5 % of each other and at least 3/4 of its occurrences lie within 10 % of the median of its last 3, it SHALL remain a fixed series with the latest amount. Such a series SHALL not be certain.

#### Scenario: Salary with bonus and travel refunds
- **WHEN** salary arrives between the 25th and 30th, one month 41 % higher, later 3 % higher, and the employer twice refunds small travel costs
- **THEN** one monthly income series with the latest salary exists, and the refunds are not part of it

### Requirement: Monthly series with gaps
A candidate that fits no cadence SHALL still be a monthly fixed series when it has at least 4 occurrences, each within 4 days of one day of month, at most one per month, no gap longer than 3 months, and occurrences in at least half of the months from its first to its last. Its regularity SHALL be that share of months; it SHALL not be certain, and it SHALL end only after its longest gap plus one month without an occurrence.

#### Scenario: Subscription paid partly from a wallet balance
- **WHEN** 2.38 EUR is debited around the 3rd in 7 of 12 months, gaps up to 3 months
- **THEN** a monthly fixed series of −2.38 EUR around day 3 is detected with a confidence below that of a gapless series

#### Scenario: Too sparse
- **WHEN** equal debits on the 10th fall in 5 of 11 months
- **THEN** no series is detected

### Requirement: Parts by amount
When the bookings of one counterparty are no fixed series as a whole, they SHALL be grouped by amount (within 5 %). A group SHALL recur on its own when it is a fixed series without outliers with at least 3 bookings, at least 3 and 3/4 of them at exactly the same amount. With several such groups each SHALL be a part: a series keyed by the counterparty key plus its first price in cents. The other bookings SHALL stay with the counterparty.

#### Scenario: Two creators on one platform
- **WHEN** PayPal debits Patreon 2.38 EUR around the 3rd and 6.85 EUR around the 22nd in most months
- **THEN** two monthly series exist, one per amount, each named Patreon

#### Scenario: Random purchases of about the same amount
- **WHEN** a shop is paid on the 12th of several months, three times within 5 % but never the same amount twice
- **THEN** no series is detected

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

### Requirement: User series
The user SHALL be able to make bookings of one counterparty that are not transfers recurring. That SHALL store a user series keyed by the counterparty key plus the mean selected amount in cents, confirmed at once, with its rule: amount range (smallest to largest selected amount, 10 % margin each side), optional purpose text, rhythm (chosen or "Auto") and amount mode. It SHALL need no minimum count. Deleting it SHALL remove what was decided about it.

#### Scenario: Yearly payment seen once
- **WHEN** the user makes a 120.00 EUR insurance debit of 15 March recurring yearly
- **THEN** a confirmed yearly series counts with the next occurrence on 15 March of the next year

### Requirement: User series membership
Every booking of the counterparty whose magnitude lies in a user series' amount range and whose remittance contains its purpose text (case and spacing ignored; any remittance when unset) SHALL belong to it, whatever its dates, also when imported later. A booking several user series take SHALL go to one with a purpose text, then to the one whose range middle is nearest. Other amounts of the counterparty that recur on their own SHALL stay parts.

#### Scenario: Deviating amount joins
- **WHEN** the user made the 6.85 EUR Patreon debit recurring monthly with amount "Latest" and a 6.43 EUR debit of Patreon arrives
- **THEN** it joins the user series, which then expects 6.43 EUR, and the 2.38 EUR creator stays a part

#### Scenario: Next bill joins
- **WHEN** a user series was made from phone bills between 44.10 and 56.00 EUR and a 51.20 EUR bill of the same contract arrives
- **THEN** it joins the series, while a 4.02 EUR remainder and a 199.99 EUR device of the same contract do not

### Requirement: User series rhythm and amount
A user series SHALL use the anchor of its bookings. With "Auto" its rhythm SHALL be the cadence at least 3/4 of its intervals fit (one missed occurrence allowed, ties to the longer), else a monthly series with gaps, else the rhythm found at creation. Its amount SHALL be the mean (rounded half away from zero to the cent) or the largest magnitude of its bookings of the 12 months up to the latest one, or the latest booking.

#### Scenario: Mean of the last year
- **WHEN** a user series with "Average" has bookings of 90.00 EUR in January 2025 and 50.00 and 50.01 EUR in February and March 2026
- **THEN** it expects 50.01 EUR (the 2025 booking is older than 12 months)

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

### Requirement: Group estimates
A spending group's average and cautious amount SHALL be the mean and the 80th percentile of its period sums over the last 26 weeks or 6 months; the cautious amount SHALL never be below the mean, the optimistic (20th percentile) never above it. A group's confidence SHALL weigh its key like a name key.

#### Scenario: Skewed months
- **WHEN** a group's monthly sums are 12, 18, 25, 251, 23 and 15 EUR
- **THEN** the cautious estimate equals the mean of 57.33 EUR, not the 80th percentile of 25 EUR

### Requirement: Single-use mandates
When a creditor uses a new mandate reference for at least 4/5 of its bookings (at least 3), the mandate SHALL not be part of the key: the creditor ID alone SHALL be the key, or creditor ID and merchant when the creditor collects for others. A creditor collects for others when it is a payment processor, or when its bookings name ultimate creditors of at least two different brands (the first word of the normalised name), as a card issuer does.

#### Scenario: Girocard at EDEKA
- **WHEN** EDEKA girocard debits carry one creditor ID, a new mandate each time, and the export switches from "EDEKA Markt" to a network operator with EDEKA as ultimate creditor
- **THEN** all of them form one spending group

#### Scenario: Debit card of the bank
- **WHEN** a card issuer debits each card purchase with its own creditor ID, a new mandate and the shop as ultimate creditor, at NETTO, REWE, Aral and a bookshop over six months
- **THEN** no series holds purchases of two different shops

#### Scenario: One chain, several branches
- **WHEN** a drugstore chain debits with one creditor ID and new mandates, and the ultimate creditor names the branch ("dm-drogerie markt Musterstadt", "dm-drogerie markt Nordstadt")
- **THEN** the purchases of all branches form one spending group

### Requirement: Confidence
Every series SHALL have a confidence from 0 to 100 reflecting key strength, regularity of dates, stability of amounts and number of occurrences. Only series meeting the certain rule SHALL have 100.

#### Scenario: Name-only key
- **WHEN** a series is keyed only by normalised name with 3 slightly irregular occurrences
- **THEN** its confidence is below 100 and below that of a mandate-keyed series with 12 regular occurrences

### Requirement: Certain rule
A fixed series SHALL be certain (confidence 100) when its key is a mandate or IBAN, it has at least 3 consecutive occurrences with no missed period, every interval is within tolerance, and its amounts are identical or changed once with at least 2 identical after the change.

#### Scenario: Rent
- **WHEN** rent of 1,150.00 EUR to the same IBAN arrived on the 1st (±2 days) for 6 consecutive months
- **THEN** the series is certain

#### Scenario: Gap
- **WHEN** a monthly debit is missing in one month of the last 6
- **THEN** the series is not certain

### Requirement: Counting state
The user decision (none, confirmed, rejected) SHALL be kept apart from the detector status (detected, certain, ended). A series SHALL count when not rejected and not ended, and when it is certain or confirmed, or the mode is "Automatic" and its confidence reaches the threshold. Rejection SHALL win over certainty.

#### Scenario: Strict mode
- **WHEN** the mode is "Only after confirmation" and a series has confidence 92 and is not confirmed
- **THEN** it does not count

#### Scenario: Certain in strict mode
- **WHEN** the mode is "Only after confirmation" and the rent series is certain
- **THEN** it counts

#### Scenario: Rejecting a certain series
- **WHEN** the user rejects a series that the detector marks as certain
- **THEN** it does not count

### Requirement: Next occurrence
Each counting series SHALL provide its upcoming occurrences: fixed series on the cadence's anchor day after the last occurrence, groups once per period on their most common weekday (weekly) or median day of month (monthly). An occurrence not seen by the data date SHALL stay pending while the data date is within its tolerance, and SHALL be dropped as missed afterwards.

#### Scenario: Salary not yet booked
- **WHEN** salary is expected on the 28th, the data date is the 29th, and it has not arrived yet
- **THEN** the occurrence is still expected (pending), not dropped

#### Scenario: Missed occurrence
- **WHEN** a monthly debit expected on the 15th has not arrived and the data date is the 20th
- **THEN** that occurrence is dropped and the next one on the 15th of the following month still counts

### Requirement: Series account
A series SHALL book its future occurrences on the account of its latest occurrence. The account SHALL not be part of the series identity. A series SHALL be judged as of the data date of that account (the newest booking of that account), not the newest booking over all accounts: for the ended rule, the window of a group and which occurrences are still expected.

#### Scenario: Subscription moved to the card
- **WHEN** a subscription was paid from the checking account until October and from the credit card since November
- **THEN** it stays one series and its future occurrences book on the credit card

#### Scenario: Card exported later than the checking account
- **WHEN** the checking account's newest booking is from 30 Nov, the credit card's from 10 Dec, and rent from the checking account is expected on 1 Dec
- **THEN** the rent of 1 Dec is still expected, not dropped as missed against the card's 10 Dec

### Requirement: Outliers
A transaction whose amount deviates by more than 50 % from the median of its fixed series and that does not change the series' level afterwards SHALL be left out of that series as an outlier. Transactions matched to a planned entry SHALL not take part in detection.

#### Scenario: Annual back-payment
- **WHEN** Stadtwerke debits 85 EUR monthly under one mandate and once 412.50 EUR
- **THEN** the monthly series stays fixed at 85 EUR and the 412.50 EUR debit is not part of it

### Requirement: One-off purchases in groups
A purchase of a spending group above 5 times the group's median purchase SHALL be a one-off: it SHALL be left out of the group and its estimates and stay unassigned.

#### Scenario: Laptop at the marketplace
- **WHEN** small purchases at a marketplace come with one purchase 80 times the usual size
- **THEN** that purchase is not part of the group and the monthly estimate stays at the usual level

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

### Requirement: Re-detection keeps decisions
Detection SHALL run after every import. Confirmations, rejections, edits, estimate choices and merges SHALL be kept; new transactions SHALL join their existing series; a rejected key SHALL not be suggested again unless the user restores it.

#### Scenario: Import after confirming
- **WHEN** the user confirmed "Stadtwerke" and imports a new month
- **THEN** the new debit joins the confirmed series and nothing is asked again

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
