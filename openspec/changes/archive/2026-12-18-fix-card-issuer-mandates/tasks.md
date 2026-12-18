# Tasks

## 1. Detection

- [x] 1.1 `single_use_mandates` (`detect/key.rs`): a creditor with single-use mandates collects for others when it is a payment processor or its ultimate creditors name two or more brands (first word of the normalised name); then the merchant (`via`) stays in the key. Tests `a_card_issuer_does_not_bundle_different_shops` (failed before: one group over four shops), `a_chain_with_one_creditor_for_its_branches_stays_one_group`; `girocard_debits_with_a_mandate_per_purchase_form_one_group` unchanged
  - 2026-12-17: all 569 workspace tests pass on HEAD plus this change. `check_import` on the export files gives the same output before and after; the supermarket group of girocard debits (one creditor, 51 bookings) stays one group.

## 2. Check tool

- [x] 2.1 `check_import`: report the key shape of every group and of every series whose bookings name two or more counterparties (key kind, whether the mandate was dropped and the merchant kept, how many names, merchants, IBANs, creditor IDs, mandates and ultimate creditors), no names or texts
- [x] 2.2 `check_import` reads the app's database read-only and without migration (`Store::open_read_only`, test `read_only_open_neither_migrates_nor_writes`); without files it takes the app's data directory, and it prints a usage line instead of analysing nothing; `revert_db [<data-dir>] <version>` defaults to the app's data directory too

## 3. Live check

- [x] 3.1 The maintainer runs `check_import` on the fetched data: the card group of 9 purchases at 9 shops is gone, the supermarket group stays, and the shops of the card are series of their own only where they recur
  - 2026-12-18: no group or series spans shops of the card any more; the supermarket group of girocard debits and the discounter's group each stay one group (one brand among their ultimate creditors).
