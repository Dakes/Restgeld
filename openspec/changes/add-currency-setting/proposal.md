# Proposal

## Why

restgeld only works with euro accounts: the import rejects every other currency and amounts are
always shown with "€" and two decimals. Users anywhere in the world should be able to use it
with their own currency.

## What Changes

- One currency for the whole app, chosen on the welcome screen after the language and changeable
  at any time in the settings, also when accounts exist. Default and demo: Euro.
- The choice offers every current ISO 4217 currency, searchable by code, symbol and name; each
  shows its symbol and its name in the currency's own language, not translated. Euro comes first,
  the rest is sorted by code.
- Amounts are shown with the currency's symbol and number of decimals (none for the yen, three
  for the Kuwaiti dinar); the decimal mark follows the interface language, thousands are grouped
  by a space in both. Nothing is converted.
- Amount fields read amounts with the currency's decimals; "." and "," both mark the decimals,
  so a typed amount means the same in every language and currency.
- The import accepts files in the chosen currency (with its decimals) and rejects files in
  another one with a message that names both currencies. A new account takes the currency of its
  file.
- Accounts whose currency differs from the chosen one (after a change) count nowhere: not in
  balances, forecast, detection, planned entries or the transaction list. Their card on
  "Accounts" says so and still offers rename and delete.
- Fixed amounts follow the currency: the default buffer is 1,000 of its units and "Free to spend"
  is rounded down to whole 10 units. Changing the currency keeps the number the user typed as
  buffer.
- Texts that named the euro ("Amount in €", "only euro accounts") name the chosen currency.

## Capabilities

### New Capabilities

- `currency`: the app's currency setting, the currency table, how amounts in that currency are
  shown, typed and imported, and what happens to accounts in another currency.

### Modified Capabilities

None in `openspec/specs/` (nothing is archived yet). The in-flight changes `bootstrap-workspace`
(app-shell: Locale-aware formatting), `add-camt-import` (statement-import: Batch entries,
Currency) and `add-balance-forecast` (balance-forecast: Free to spend, Forecast settings) say
"EUR" in rules that now depend on the setting; their texts are updated in place to refer to the
app's currency, so no requirement contradicts this change.

## Impact

- `restgeld-core`: currency table and type; decimal parsing with the currency's decimals;
  forecast rounding step from the currency.
- `restgeld-camt`: statement currency from the file, amounts read with its decimals, any table
  currency accepted.
- `restgeld-store`: `accounts.currency` is written from the file and has no default any more
  (folded into `001_schema.sql`, nothing is released yet: existing databases must be created
  anew); transfer and settlement matching only pair bookings of the same currency.
- `restgeld` (app): setting, welcome step, currency picker, formatting and amount fields with the
  currency, import check, accounts in another currency, both locale files.
- No new dependency.
