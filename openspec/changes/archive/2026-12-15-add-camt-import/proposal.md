# Proposal

## Why

Detection and forecasting need real transactions. Until the FinTS product registration arrives,
the only source is the export from GLS online banking: one ZIP per account containing several
CAMT.052 XML files. CAMT carries structured counterparty, IBAN, creditor ID and mandate reference,
which the recurrence detection relies on, and FinTS delivers the same format later, so the parser
is reused.

## What Changes

- Import of CAMT.052 (and CAMT.053) XML files, single or many at once, or ZIP archives containing
  them, by file dialog or drag and drop on the "Accounts" screen.
- Automatic account recognition from the file; unknown accounts are created after the user names
  them and picks a kind (Checking, Credit card, Other).
- Duplicate-free import of overlapping periods, including legitimately identical transactions.
- Account balances from the files, with a manual balance as fallback.
- Linking of transfers between own accounts, in particular the monthly credit-card settlement, so
  they can be excluded from spending and from the total-balance forecast.
- "Accounts" screen (account cards, import area, import results, FinTS placeholder) and
  "Transactions" screen (searchable list, account filter, transfer and series tags).
- A generator for synthetic CAMT files used by tests and by a demo data set.

## Capabilities

### New Capabilities

- `statement-import`: reading bank statement files into transactions and balances without
  duplicates, with per-file results and errors.
- `accounts`: the user's accounts, their kinds, balances, the credit-card settlement relation and
  transfer linking between own accounts.
- `transaction-list`: the "Transactions" screen for browsing and searching imported transactions.

### Modified Capabilities

None. (`app-shell` from `bootstrap-workspace` already provides the "Accounts" and "Transactions" slots.)

## Impact

- `restgeld-camt` gains the parser (quick-xml + serde) and ZIP handling (zip crate).
- `restgeld-store` gains tables for accounts, imports, transactions, balances and transfer links.
- `restgeld-core` gains Account, Transaction, Balance and transfer-link types.
- New dev tool `xtask gen-demo` producing synthetic CAMT ZIPs.
- Depends on `bootstrap-workspace`.
