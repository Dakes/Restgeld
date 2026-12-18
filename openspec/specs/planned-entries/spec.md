# planned-entries Specification

## Purpose

Lets the user add what restgeld cannot know from the history: one-off and recurring income or
spending, and uncertain items with an amount range and a date window, and ties them to the real
transactions when they arrive.

## Requirements

### Requirement: Entry kinds
The user SHALL be able to create entries of three kinds, each as income or expense and on a chosen account (default: the first checking account): One-off (amount, date), Recurring (amount, cadence weekly/monthly/quarterly/yearly, first date, optional end date), Range (amount from/to, date from/to).

#### Scenario: Range entry
- **WHEN** the user creates "Electricity back-payment" as Range, expense 200 to 600 EUR, between 1 Mar and 31 May 2027
- **THEN** the entry is stored with those bounds and appears on "Planned"

#### Scenario: Recurring entry
- **WHEN** the user creates "Christmas presents" as Recurring, expense 300 EUR, yearly from 12 Dec 2026
- **THEN** the forecast contains −300 EUR on 12 Dec of every year in the horizon

### Requirement: Entry validation
Saving SHALL be refused with a message at the field when the name is empty, an amount is zero or missing, a range's lower amount exceeds its upper amount, or an end date lies before its start date.

#### Scenario: Swapped range
- **WHEN** the user enters a range from 600 to 200 EUR
- **THEN** saving is refused and the amount fields show that "from" must not exceed "to"

### Requirement: Entry panel
"New entry" SHALL open a side panel from the right within 200 ms with a segmented control One-off / Recurring / Range; switching kind SHALL change the visible fields at once. For Range the panel SHALL explain that the forecast assumes the worst case until the real transaction arrives, naming that amount and date.

#### Scenario: Range hint
- **WHEN** the user fills Range with −200 to −600 EUR between 1 Mar and 31 May
- **THEN** the panel states that "Free to spend" assumes −600 € on 1 March until the transaction arrives

### Requirement: Planned screen
"Planned" SHALL list active entries as wide cards: name, note, kind tag, amount or amount range, date or rhythm, a bar showing a range's window within the horizon, and a status tag (planned, waiting for transaction, overdue). Done entries SHALL be in a collapsed list "Done". Cards SHALL offer edit and delete.

#### Scenario: Range card
- **WHEN** the "Electricity back-payment" range entry exists
- **THEN** its card shows the tag "Range", "−€200 to −€600", a bar from March to May, and "waiting for transaction"

### Requirement: Match suggestion
When an imported transaction of the same sign and account fits an open One-off or Range entry, "Planned" SHALL show it at the top as "Does this transaction belong to <name>?" with the transaction's date, counterparty and amount and ✓/✗ buttons. Fit: One-off within ±20 % and ±14 days; Range within the amount range and from 7 days before to 14 days after the window.

#### Scenario: Back-payment arrives
- **WHEN** a debit of 412.50 EUR from "Stadtwerke" is imported on 18 Apr 2027 while "Electricity back-payment" (200–600 EUR, Mar–May) is open
- **THEN** "Planned" asks whether this transaction belongs to "Electricity back-payment"

### Requirement: Match decision
Confirming a suggestion SHALL mark the entry done and remove it from the forecast; the real transaction then counts in the history. Rejecting SHALL keep the entry open and SHALL never suggest that transaction for that entry again.

#### Scenario: Confirm
- **WHEN** the user confirms the suggested 412.50 EUR transaction for "Electricity back-payment"
- **THEN** the entry moves to "Done" and the band in the forecast no longer contains it

#### Scenario: Reject
- **WHEN** the user rejects it
- **THEN** the entry stays open and that transaction is not suggested for it again

### Requirement: Overdue entries
An open One-off or Range entry whose date or window end plus 14 days lies before the data date SHALL be tagged "overdue" and SHALL stay in the forecast on the day after the data date until the user edits, deletes or marks it done.

#### Scenario: Missed back-payment
- **WHEN** the window ended on 31 May, the data date is 20 June, and nothing matched
- **THEN** the entry shows "overdue" and the forecast still contains it on 21 June

### Requirement: Mark done manually
Every open entry SHALL offer "Mark as done", which removes it from the forecast without linking a transaction.

#### Scenario: Paid in cash
- **WHEN** the user marks "Summer holiday" as done
- **THEN** it moves to "Done" and disappears from the forecast
