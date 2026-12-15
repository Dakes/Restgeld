# transaction-list Specification

## Purpose

The "Transactions" screen: every imported booking, searchable and filterable, showing which series
or transfer each one belongs to.

## Requirements

### Requirement: Transaction table
The "Transactions" screen SHALL list all transactions newest first with columns: date, counterparty with remittance text below, account, assignment, amount. Incoming amounts SHALL use the positive colour. The list SHALL scroll smoothly with 10,000 transactions.

#### Scenario: Order
- **WHEN** transactions from 28 Nov and 9 Dec exist
- **THEN** the 9 Dec transaction is listed above the 28 Nov one

#### Scenario: Large history
- **WHEN** 10,000 transactions are stored
- **THEN** scrolling the list keeps the window responsive without visible stutter

### Requirement: Account filter
A segmented control SHALL filter the list: "All accounts" plus one entry per account.

#### Scenario: Only credit card
- **WHEN** the user selects the credit card account in the filter
- **THEN** only that account's transactions are listed

### Requirement: Search
A search field SHALL filter the list, case-insensitively, to transactions whose counterparty name, remittance text or IBAN contains the typed text. Search and account filter SHALL combine.

#### Scenario: Search by name
- **WHEN** the user types "stadtwerke"
- **THEN** only transactions whose counterparty or text contains "Stadtwerke" remain

### Requirement: Transfer rows
Transactions marked as transfer SHALL be shown in muted colour with the tag "Transfer" in the assignment column.

#### Scenario: Settlement row
- **WHEN** the credit-card settlement is listed
- **THEN** it appears muted with the tag "Transfer" on both the checking account and the credit card row

### Requirement: Series tags
When recurrence detection exists, a transaction that belongs to a series SHALL show the series name as tag in the assignment column.

#### Scenario: Rent
- **WHEN** a transaction belongs to the series "Rent"
- **THEN** its assignment column shows the tag "Rent"
