# Design

## Context

Builds on `bootstrap-workspace` (crate layout D1, store D6). Source files: GLS online banking
exports one ZIP per account with several CAMT.052 XML files (user confirmed; the credit-card
account is exported separately). No real export file is in the repository yet; the user will
provide an anonymised sample under `testdata/private/` (git-ignored) for a manual check, while
automated tests use synthetic files from the generator (D7).

## Goals / Non-Goals

**Goals:**
- Robust, namespace-version-agnostic CAMT reading.
- Idempotent imports of overlapping exports.
- Transfer links that make the credit-card settlement neutral.

**Non-Goals:**
- MT940 and bank CSV (rejected in the brainstorm; a configurable CSV import may come later).
- FinTS (own change once the product registration arrives; it will emit the same core types).
- Pending (not yet booked) transactions.

## Decisions

### D0 What the real GLS export looks like (aggregate inspection, 10 Dec 2026)
Inspected with a script that printed only element paths, counts and closed-list codes, never
values. Both the checking account ZIP (3 XML pages of one report, `RptPgntn`) and the credit-card XML are
camt.052.001.08 `BkToCstmrAcctRpt/Rpt`; every entry has `Sts/Cd = BOOK`; the card account also has
an IBAN; each page carries `OPBD` and `CLBD` balances (some with `Tp/SubTp/Cd`, i.e. intermediate
page balances); creditor IDs sit in `Cdtr/Pty/Id/PrvtId/Othr/Id` without a scheme name;
`Ntry/AddtlNtryInf` holds the booking type text; `RltdPties/UltmtCdtr/Pty/Nm` names the actual
merchant behind payment processors; `Purp/Cd` (e.g. SALA) is present on many entries. Card
entries carry no `Refs`. These fields are stored too (`entry_info`, `ultimate_counterparty`,
`purpose_code`) because detection benefits from them.

### D1 Parsing
`roxmltree` (read-only DOM; decided during implementation, simpler and more tolerant than a serde
model), matching on local element names and ignoring the namespace version, so
camt.052.001.02 through .001.13 and camt.053 share one model. Root `BkToCstmrAcctRpt/Rpt` (052) and
`BkToCstmrStmt/Stmt` (053) map to one `Statement { account_id, currency, balances, entries }`.
Field mapping (path relative to `Ntry`, `TxDtls` = `NtryDtls/TxDtls`):

| Field | Source |
|---|---|
| sign | `CdtDbtInd` (CRDT +, DBIT −) |
| amount | `Amt` (decimal string → cents, exact) |
| booking / value date | `BookgDt/Dt` (or `DtTm` date part), `ValDt/Dt` |
| status | `Sts` or `Sts/Cd`: only `BOOK` imported |
| counterparty | debit: `RltdPties/Cdtr` (`Nm` or `Pty/Nm`), `CdtrAcct/Id/IBAN`; credit: `Dbtr`, `DbtrAcct` |
| creditor ID | `RltdPties/Cdtr/Id/PrvtId/Othr/Id` (or `Pty/Id/...`); GLS omits the scheme name |
| mandate ref | `Refs/MndtId` |
| end-to-end ID | `Refs/EndToEndId` (ignore value `NOTPROVIDED`) |
| bank ref | `AcctSvcrRef` on `Ntry`, else `TxDtls/Refs/AcctSvcrRef` |
| remittance | `RmtInf/Ustrd` lines joined with a space |
| bank tx code | `BkTxCd/Prtry/Cd` (German GVC), else `BkTxCd/Domn` codes |
| account id | `Acct/Id/IBAN`, else `Acct/Id/Othr/Id` |
| balances | `Bal` with type `CLBD`, `ITBD`, `OPBD`, `PRCD` and date |

Amounts are parsed from the decimal string into the currency's smallest unit without floats
(`add-currency-setting` D2); more decimals than the currency has (unless zeros), or an amount
above 10^14 smallest units (no bank booking, and it keeps sums of many bookings far from
overflowing), is a file error. A batch entry (several `TxDtls`) is split into its details only
when every detail has its own amount in the account's currency (`Amt` or `AmtDtls/TxAmt`) and
the details add up to the entry amount; otherwise the details cannot be trusted to replace the entry, and it stays one
booking. Several `Rpt`/`Stmt` elements of the same account in one document (report pages) are
merged into one statement; a missing `CreDtTm` on a page is taken from the group header.

### D2 Deduplication
Fingerprint = SHA-256 over account, booking date, value date, amount, counterparty IBAN,
counterparty name, end-to-end ID, mandate ref and normalised remittance (whitespace collapsed).
The bank reference is deliberately left out because some banks change it between exports.
Within one statement, identical fingerprints get an ordinal (0, 1, 2…); as report pages of one
account in one document are one statement (D1), equal bookings on two pages get ordinals 0 and 1
and are both kept. Stored key =
`(fingerprint, ordinal)` with a unique index. Re-import inserts only keys not present, so a file
that contains two identical coffees adds both once and never more. Known limit: two genuinely
identical transactions that never appear together in one file would collapse; acceptable because
exports cover whole days.

### D3 Storage schema (new migration)
- `accounts(id, identifier UNIQUE, name, kind CHECK IN ('checking','credit_card','other'),
  settlement_account_id NULL REFERENCES accounts, settlement_counterparty NULL, currency)`
- `imports(id, account_id, file_name, archive_name NULL, file_sha256, imported_at, read, new,
  duplicate, pending_skipped)`
- `transactions(id, account_id, booking_date, value_date, amount_cents, currency,
  counterparty_name, counterparty_iban, creditor_id, mandate_ref, end_to_end_id, bank_ref,
  remittance, bank_tx_code, fingerprint, ordinal, import_id, UNIQUE(account_id, fingerprint,
  ordinal))`
- `balances(account_id, date, amount_cents, kind, source CHECK IN ('file','manual'),
  UNIQUE(account_id, date, kind))`
- `transfer_links(tx_a, tx_b, origin CHECK IN ('auto','manual'))` and
  `transfer_overrides(tx_id, state CHECK IN ('not_transfer'))` so manual unlinks survive.
Dates stored as ISO text, amounts as INTEGER cents. `balances.created_at` holds the export's
creation time (D4), and a trigger refuses a second link for a transaction, so every transaction
belongs to at most one link.

### D4 Current balance
Page balances with a `SubTp` (intermediate page totals) are ignored for the current balance.
Current balance = newest of: file balance `CLBD`/`ITBD` (newest date wins, CLBD over ITBD on the
same date) or manual balance. A file balance replaces a stored one of the same date and kind only
when its export is not older (`CreDtTm`, cut to seconds and compared as text; when either has no
creation time, as for a manual balance, the later import wins), so
importing an older export last does not bring back an outdated intraday balance. Daily history is reconstructed backwards from that anchor by
subtracting booked transactions; the forecast (`add-balance-forecast`) starts from the anchor
date. If both a file balance and the transactions disagree (gap in imported history), the file
balance wins and the forecast change shows the data date.

### D5 Import flow and threading
GPUI drives the dialog/drag-drop; parsing and database writes run on GPUI's background executor.
Per file: parse → resolve account (may await the new-account dialog on the foreground) → one SQLite
transaction inserting balances and new transactions → record `imports` row. After all files:
transfer linking, then the hooks for detection and forecast (no-ops until those changes exist),
then a single UI refresh. Storing the statements of known accounts, transfer linking and reading
the new data run on a background thread with a second database connection (opened with the same
key), so a large export does not freeze the window; the new-account questions stay on the UI
thread, and the run stops before a statement of an unknown account until it is answered.

### D6 Transfer linking
Runs over all transactions after every import (cheap: candidates restricted to ±5 days and exact
opposite amounts via an index on `(amount_cents, booking_date)`). Own-IBAN rule first, then
settlement pairs. An own-IBAN peer must have no counterparty IBAN or the IBAN of the first
booking's account (one that names it is preferred): a credit from another party that happens to
have the same amount is no transfer. Links made earlier in the same run are checked in the
database, not in the snapshot read at the start, and the whole run is one savepoint. The
settlement counterparty is stored on the card account as the debit's
counterparty IBAN when present, else its normalised name (lowercased, whitespace collapsed).
Manual unlinks (`transfer_overrides`) are never relinked. Stale marks are cleared: deleting an
account clears the transfer mark of peers linked to it and of bookings whose counterparty IBAN was
its IBAN; a manual link replaces both bookings' earlier links, and a former peer stops being a
transfer unless its counterparty IBAN still names an own account.

### D7 Synthetic data and demo
`xtask gen-demo --out <dir>` writes CAMT.052 ZIPs for a checking account and a credit card account over
18 months using the same story as the mockup (salary with a raise, rent, utilities, weekly
supermarket, card spending, monthly settlement, yearly insurance). Tests use smaller generated
fixtures plus a handful of hand-written XML edge cases (version 02 and 08 namespaces, batch entry,
pending entry, missing fields, USD account). `restgeld --demo` imports the generated data into a
temporary data dir for screenshots and trying the app.

### D8 UI
"Accounts": account cards from the mockup; the import area accepts drops of multiple files (GPUI
external file drop) and opens a multi-select file dialog (GPUI `prompt_for_paths`); result rows
appear per file with a progress bar driven by real progress (files done / files total), no
cosmetic fill animation. "Transactions": virtualised table on GPUI's `uniform_list`, account filter as the
segmented control, search with 150 ms debounce over an in-memory index of the filtered rows.

## Risks / Trade-offs

- [GLS export deviates from the standard (namespaces, missing `Sts`, odd party structure)] →
  tolerant parser (missing status on a booking report treated as booked), plus a manual check with
  the user's real export before archiving; any deviation gets a fixture.
- [Fingerprint collapses true duplicates across files] → documented limit (D2).
- [Settlement detection needs one confirmation] → by design; a single click per card account.
- [Large ZIPs] → files are small (KB to a few MB); in-memory unpacking is fine. Files above
  256 MiB and XML documents above 64 MiB (also unpacked from a ZIP, read with a limit) are
  refused, so a broken or hostile archive cannot exhaust memory.

## Migration Plan

New tables via an additive migration. No existing data.

## Open Questions

- Exact element layout of the GLS credit-card export (party structure, balance types): confirmed
  against the user's sample in task 6.1; only fixtures change, not the specs.
