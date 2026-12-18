# Tasks

## 1. Domain types and fixtures

- [x] 1.1 Add `Account`, `AccountKind`, `Transaction`, `Balance`, `TransferLink` to `restgeld-core`; verify unit tests for constructors and invariants (non-zero amount, EUR only)
- [x] 1.2 Implement `xtask gen-demo` (CAMT.052 writer for the mockup story, ZIP output) and hand-written edge-case fixtures under `crates/restgeld-camt/tests/fixtures/`; verify the generated XML validates against the camt.052.001.08 XSD in a test
  - Replaced (owner decision 2026-12-13): `restgeld --demo` fills a database with the mockup story directly (`crates/restgeld/src/demo.rs`), so no CAMT writer or XSD check exists; the edge-case fixtures are hand-written as planned.

## 2. CAMT parser

- [x] 2.1 Parse statements, entries and balances namespace-agnostically (052 and 053, versions 02 and 08 fixtures); verify parser tests for every field in the design mapping table
- [x] 2.2 Handle status (book only, missing status = booked, pending counted), batch entries, `NOTPROVIDED`, exact decimal amounts; verify tests for each case including a three-detail batch
- [x] 2.3 Unpack ZIPs in memory, skip non-XML and nested ZIPs, report unsupported XML and non-EUR currency per file; verify tests with a ZIP holding XML + PDF and with a pain.001 file

## 3. Storage

- [x] 3.1 Add the migration for accounts, imports, transactions, balances, transfer links and overrides; verify migration test on a fresh database
- [x] 3.2 Implement fingerprint + ordinal deduplication and per-file atomic insert; verify tests: same file twice adds 0, overlapping files add only new days, two identical coffees stay two, a failing file rolls back fully
- [x] 3.3 Implement current balance and backward daily history; verify tests with file balances (CLBD over ITBD), manual balance replaced by newer file balance, and history matching a hand-computed series

## 4. Transfer linking

- [x] 4.1 Implement own-IBAN linking and settlement-pair candidates with remembered counterparty; verify tests: own transfer linked, first settlement offered not linked, confirmed counterparty links later months, unrelated equal amounts not linked
- [x] 4.2 Implement manual link/unlink with overrides that survive re-import; verify a test that an unlinked pair stays unlinked after importing the same files again

## 5. UI

- [x] 5.1 Build the "Accounts" screen: account cards, import area (file dialog multi-select and drag-and-drop), result rows, settlement confirmation prompt, FinTS placeholder, manual balance entry, delete with confirmation; verify GPUI tests driving an import of generated fixtures and checking cards and result rows
- [x] 5.2 Build the new-account dialog (name prefilled, kind, settlement account preselected); verify GPUI tests for create and cancel paths
- [x] 5.3 Build the "Transactions" screen (virtualised table, account filter, debounced search, muted transfer rows with "Transfer"); verify GPUI tests for ordering, filter, search, and a benchmark test scrolling 10,000 rows within frame budget in release mode
- [x] 5.4 Add empty states for all screens before the first import and `restgeld --demo`; verify GPUI test of the empty overview and a manual run of `--demo`
- [x] 5.5 Add German and English texts for all new strings; verify the catalogue key-parity test passes

## 6. Real-data check

- [x] 6.1 Import the user's real GLS checking account and credit card exports from `testdata/private/` (git-ignored) and compare counts and balances with online banking; turn every deviation into an anonymised fixture with a test

## Workflow follow-up

- Archive after the real-data check passes.
