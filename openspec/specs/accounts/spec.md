# accounts Specification

## Purpose

Keeps the user's accounts, their kinds and balances, and knows which money movements are only
transfers between them (such as the monthly credit-card settlement), so those never count as
income or spending.

## Requirements

### Requirement: Account recognition
The import SHALL identify the account of a file by the account identifier in it (IBAN, otherwise the bank's other account ID). A known identifier SHALL map to the existing account without asking.

#### Scenario: Known account
- **WHEN** a file for an IBAN that already exists in restgeld is imported
- **THEN** its transactions go to that account and no dialog appears

### Requirement: New account dialog
For an unknown identifier the app SHALL ask for a name (prefilled with the account owner's or bank's name from the file) and a kind: Checking, Credit card or Other. That file's import SHALL wait for the answer; cancelling SHALL skip that file and report it as skipped.

#### Scenario: First credit-card import
- **WHEN** the user imports the first file of the GLS credit-card account
- **THEN** a dialog asks for name and kind, and after choosing Credit card the account is created and the file imported

#### Scenario: Cancel
- **WHEN** the user cancels the new-account dialog
- **THEN** that file is reported as skipped and nothing from it is stored

### Requirement: Settlement account
A credit card account SHALL have a settlement account, chosen in the new-account dialog from the checking accounts (preselected when there is exactly one) and changeable later on the account card.

#### Scenario: Single checking account
- **WHEN** the user creates a credit card account and exactly one checking account exists
- **THEN** that checking account is preselected as settlement account

### Requirement: Account balance
Each account SHALL have a current balance and its date: the latest closing or interim booked balance found in any imported file for that account. Balances for earlier dates SHALL be derivable from that balance and the stored transactions. A balance of the same date and kind from an export created earlier (its creation time, CreDtTm) SHALL not replace one from a later export.

#### Scenario: Balance from file
- **WHEN** the newest imported file ends with a closing booked balance of 1977.43 EUR on 9 Dec 2026
- **THEN** the account card shows "€1 977.43" with the date 9 Dec 2026

#### Scenario: Older export imported last
- **WHEN** an export created at 18:00 on 9 Dec holds an interim balance of 1,977.43 EUR for 9 Dec, and an export created at 10:00 that day, imported afterwards, holds an interim balance of 2,050.00 EUR for 9 Dec
- **THEN** the account card still shows "€1 977.43"

### Requirement: Manual balance fallback
When no balance is known for an account the account card SHALL show "Balance unknown" and offer to enter the balance for a chosen date. A balance from a later import SHALL replace a manual one with an older date. The date field SHALL be prefilled with today in the UI language's format and SHALL accept two-digit years as 20xx ("9.12.26"); the amount SHALL be read as in currency: Typing amounts, so "1.234,56", "1,234.56" and "1234,56" all work.

#### Scenario: No balance in file
- **WHEN** an account was created from files without balance elements
- **THEN** its card shows "Balance unknown" with an action to enter it

#### Scenario: Short year and English amount
- **WHEN** the UI is German, the user opens "Enter balance" on 12 Dec 2026, types "1,234.56" and replaces the prefilled "12.12.2026" with "9.12.26"
- **THEN** a manual balance of 1234.56 EUR dated 9 Dec 2026 is stored

### Requirement: Transfer linking by IBAN
A transaction whose counterparty IBAN is that of another own account in its currency SHALL be marked as transfer and linked to one of exactly opposite amount on that account within 5 days whose counterparty IBAN is missing or names the first one's account, preferring one that names it; a booking with another party's IBAN SHALL be no peer. Without a counterpart it SHALL still be marked as transfer. A transaction SHALL belong to at most one link, enforced by the database.

#### Scenario: Move to own savings account
- **WHEN** the checking account pays −500.00 EUR to the IBAN of an own account of kind Other, which shows +500.00 EUR one day later
- **THEN** both are marked as transfer and linked to each other

#### Scenario: Equal credit from someone else
- **WHEN** the checking account pays −200.00 EUR to the savings account's IBAN, and the savings account shows two credits of +200.00 EUR within 5 days, one from a friend's IBAN and one from the checking account's IBAN
- **THEN** the payment is linked to the credit from the checking account, and the friend's credit stays income

#### Scenario: One link per transaction
- **WHEN** the checking account pays −200.00 EUR twice in one week to the savings account, which shows one credit of +200.00 EUR
- **THEN** that credit is linked to one of the payments only, and the other payment is marked as transfer without a peer

### Requirement: Credit-card settlement linking
A settlement pair is a debit on the settlement account and a credit of exactly opposite amount on its credit card account within 5 days. A pair whose debit counterparty matches the card's remembered settlement counterparty SHALL be linked as transfer. While no counterparty is remembered, pairs SHALL be offered on "Accounts" for confirmation; confirming SHALL link them and remember the counterparty.

#### Scenario: First settlement
- **WHEN** the checking account has −742.18 EUR to "GLS Kreditkarte" on 2 Dec, the card account +742.18 EUR on 3 Dec, and no settlement counterparty is remembered yet
- **THEN** the "Accounts" screen asks whether this is the credit-card settlement, and after confirmation both are linked and "GLS Kreditkarte" is remembered

#### Scenario: Later settlements
- **WHEN** the next month's pair has the same debit counterparty
- **THEN** it is linked automatically without asking

#### Scenario: Same amount, unrelated
- **WHEN** the checking account pays −50.00 EUR to a friend and the card account shows an unrelated +50.00 EUR refund the same day, with a settlement counterparty already remembered
- **THEN** the pair is neither linked nor offered because the friend does not match the remembered counterparty

### Requirement: Transfers are neutral
Linked transfers SHALL be excluded from spending statistics and recurrence detection and SHALL not change the combined balance of all accounts.

#### Scenario: Combined balance
- **WHEN** the settlement pair of 742.18 EUR is booked
- **THEN** the sum of all account balances is the same before and after the pair

### Requirement: Manual link and unlink
The user SHALL be able to remove a transfer link from a transaction, and to link two opposite transactions of own accounts by hand. Manual decisions SHALL survive later imports. Linking by hand SHALL replace earlier links of both transactions; a former peer SHALL then stop being a transfer unless its counterparty IBAN names an own account.

#### Scenario: Unlink wrong pair
- **WHEN** the user removes the link of a wrongly linked pair
- **THEN** both transactions count as normal income/spending again and re-importing does not link them again

#### Scenario: Relink by hand
- **WHEN** a card credit of +742.18 EUR was linked to a checking debit of −742.18 EUR to a shop, and the user links it by hand to the real settlement debit
- **THEN** the card credit is linked to the settlement debit, and the shop debit is no longer a transfer and counts as spending again

### Requirement: Accounts screen
The "Accounts" screen SHALL show one card per account (name, masked identifier, kind, balance with date, last import date and format, settlement note for cards), the import area with a "Choose files" button and drop target, the latest import results, and the bank connections: one card per connection and "Connect a bank".

#### Scenario: Two accounts
- **WHEN** a checking account and a credit card account exist
- **THEN** two account cards are shown, the card one stating that it is settled from the checking account

#### Scenario: No bank connected
- **WHEN** no bank is connected and the app has a FinTS registration
- **THEN** below the import results a card explains that restgeld can fetch bookings from the bank itself and offers "Connect a bank"

### Requirement: Empty state
Before the first import the "Accounts" screen SHALL explain in one sentence where to get the export in online banking and show only the import area and the bank connections. Other screens SHALL point to "Accounts" instead of showing empty charts or lists.

#### Scenario: Fresh install
- **WHEN** the user opens "Overview" before any import
- **THEN** it shows a short message and a button leading to "Accounts"

#### Scenario: Connect before any import
- **WHEN** the user opens "Accounts" before any import
- **THEN** "Connect a bank" is offered next to the import area

### Requirement: Delete account
The user SHALL be able to delete an account after a confirmation that names the number of transactions and, when there are any, of planned entries that will be removed. Deleting SHALL remove its transactions, balances, planned entries and transfer links, and SHALL clear the transfer mark of bookings on other accounts that were linked to it or whose counterparty IBAN was its IBAN.

#### Scenario: Remove test account
- **WHEN** the user deletes an account with 214 transactions and confirms
- **THEN** the account and its 214 transactions are gone and linked counterparts are no longer marked as transfers

#### Scenario: Account with planned entries
- **WHEN** the user deletes an account with 214 transactions and 2 planned entries
- **THEN** the question reads "This deletes the account, its 214 transactions and 2 planned entries. Really delete?"

#### Scenario: Unlinked transfer to the deleted account
- **WHEN** the checking account paid −500.00 EUR to the savings account's IBAN without a counterpart there, and the user deletes the savings account
- **THEN** that payment is no longer marked as transfer and counts as spending
