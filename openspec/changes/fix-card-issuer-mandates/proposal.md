# Proposal

## Why

A debit card that takes every purchase straight from the checking account (girocard and credit
card in one) is debited as a SEPA direct debit of the card issuer: the issuer's creditor ID, a new
mandate per purchase, and the shop as the ultimate creditor. Detection treats a creditor with
single-use mandates as the merchant itself (right for girocard debits at a supermarket), drops the
ultimate creditor from the key, and so builds one spending group out of purchases at different
shops. Found on the maintainer's fetched data on 2026-12-17: one group of 9 purchases naming 9
different shops.

## What Changes

- A creditor with single-use mandates whose bookings name ultimate creditors of at least two
  different brands (the first word of the normalised name) collects for others, like a payment
  processor: its bookings are keyed by creditor and shop, so no series spans different shops.
- A merchant's own creditor stays one key: girocard debits at EDEKA, or a chain with one creditor
  ID for all branches ("dm-drogerie markt" in different towns), name one brand.
- `check_import` reports the key shape of every group and of every series whose bookings name
  different counterparties (counts and kinds only), which is how the cause was found.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `recurrence-detection`: "Single-use mandates" keeps the shop apart for a creditor that collects
  for different brands, not only for payment processors by name.

## Impact

- `crates/restgeld-core/src/detect/key.rs` (`single_use_mandates`), tests in
  `crates/restgeld-core/src/detect/tests.rs`.
- `crates/restgeld/examples/check_import.rs` (the report).
- Series keys of such cards change from one key to one key per shop; a user decision stored for
  the old mixed group no longer applies to anything, which is what it should do.
