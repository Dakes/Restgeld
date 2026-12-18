# Spec Delta

## MODIFIED Requirements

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
