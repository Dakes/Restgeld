# Spec Delta

## MODIFIED Requirements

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
