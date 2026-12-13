# Design

## Context

Money is already `i64` in the smallest unit (`Money`, named "cents"), so the forecast, detection
and storage need no change of unit. Euro is fixed in four places: the CAMT parser (rejects other
currencies, at most two decimals), `format.rs` ("€", two decimals), the amount fields
(`parse_amount`, two decimals) and constants (default buffer 100,000 cents, "Free to spend"
floored to 1,000 cents). `accounts.currency` exists but is never written (default 'EUR');
`transactions.currency` is written from the file.

## Goals / Non-Goals

**Goals:**
- Every amount shown, typed and imported uses the currency's symbol and decimals.
- An account in another currency can never be added into a total.

**Non-Goals:**
- Conversion between currencies.
- Translated currency names, detecting the currency from the system or the files.

## Decisions

### D1 Currency table in `restgeld-core`
`currency.rs` holds a static table of `(code, decimals, symbol, native name)` and a `Copy`
handle `Currency` (an index into it), with `EUR` at index 0 and the rest sorted by code, which is
also the list order. About 150 entries: current ISO 4217 currencies of countries and currency
unions; fund, metal and test codes (BOV, XAU, XDR, XTS …) are left out, as are withdrawn ones.
Symbol: the sign in common use where there is one (€, $, £, ¥, ₹, zł, kr …); otherwise, and for
Arabic-script signs whose mixing with left-to-right numbers is unreliable, the code. Name: in
the currency's main official language and script ("Schweizer Franken", "日本円", "Złoty
polski"). A currency, once in the table, is never removed: stored accounts and settings keep
naming it. Serialised as its code; deserialising an unknown code fails, so the lenient settings
loader treats it as an invalid value.
- Alternative: a crate (`iso_currency`, `rusty-money`): a dependency for a table, without native
  names, and its symbols are English-centric. Rejected (few dependencies).

### D2 Parsing with the currency's decimals
`Money::parse_decimal(text, decimals)` replaces the two-decimal version: extra digits beyond
`decimals` are allowed only when they are zeros (`1500.00` for yen), so no value is ever
rounded. The CAMT parser determines a statement's currency first (`Acct/Ccy`, else the `Ccy` of
its first balance or entry), looks it up (unknown → `CamtError::UnknownCurrency`), and reads all
amounts with its decimals; an amount whose `Ccy` differs from the statement's is
`CamtError::MixedCurrency` (banks book foreign card payments in the account currency, so this
signals a broken file). Batch details must be in the statement's currency to be split. A
statement without any currency information and without amounts gets `currency: None`.
`parse_amount(text, currency)` in the app strips the currency's symbol and code and reads amounts
as in D9.

### D3 Where the currency check sits
The parser accepts every table currency; the app compares. `ImportSession::fill` rejects a
statement whose currency is not the setting's (message with both codes). For a known account
whose stored currency differs from the statement's, the run stores nothing from it. New accounts
get `NewAccount::currency` from the statement (the setting when the statement has none, which
only happens without amounts). `accounts.currency` loses its `DEFAULT 'EUR'` in
`001_schema.sql`, so a forgotten currency is an error, not a silent euro.

### D4 Accounts in another currency
`Ledger::load(store, currency)` splits the accounts: `accounts`, `balances`, `transactions`,
`last_imports` and `settlement_candidates` hold only accounts in the app's currency;
`foreign` holds the others with their balance, transaction and planned-entry counts. Everything
downstream (analysis, overview, detection, planned, transactions) reads only the filtered fields,
so no screen can add a foreign amount. `AnalysisInput::load` drops planned entries of accounts
not in `accounts`. "Accounts" renders `foreign` as extra cards: name, kind, masked identifier,
balance in the account's currency, a note, rename and delete.
- Alternative: hide foreign accounts completely. Rejected: their data would look lost.

### D5 Formatting
`format::money(m, currency, lang)` and `money_whole(m, currency, lang)`: German
`{sign}{number} {symbol}`, English `{sign}{symbol}{number}` with a space when the symbol ends in
a letter; thousands grouped by U+00A0 (D9), the decimal mark by language; decimals from the
currency (none for zero-decimal currencies). Every caller passes `app.currency()`, except foreign account cards, which pass the
account's currency. Helpers that build amount texts get the currency next to the language.

### D6 Fixed amounts
`ForecastSettings` gains `rounding: Money` (10 units); `ForecastPrefs::settings(currency)`
fills it. The default `buffer_cents` stays 100,000, which is 1,000 units of Euro, the default
currency. Changing the currency (welcome screen or settings) rescales `buffer_cents` by
10^(new decimals − old decimals), so the shown number stays (1,000 € → 1,000 ¥ → 1,000 KWD);
going to fewer decimals cuts the fraction.

### D7 Picker
One component for the welcome screen and the settings: a search `TextInput` and a scrolling list
(about 150 rows, plain `div`, no virtualisation needed) filtered on each change by case-folded
substring match on code, symbol and name. Rows show code, symbol and name; the chosen row is
marked. On the welcome screen the list is part of the card; in the settings a row shows the
current currency and opens the list below it; picking closes it, Escape closes it.

### D8 Transfers
`counterparts_by_amount` adds `t.currency = ?` (the booking's currency), so transfer and
settlement linking and the settlement candidates only pair bookings of one currency.

### D9 Separators
"1.500" is 1,500 for a German and 1.5 for an English reader, and in a currency with three
decimals both readings are valid amounts. So "." and "," never group thousands in what the app
shows: grouping is a no-break space, the decimal mark follows the language (`1 234,50 €`,
`€1 234.50`). Typing reads a single "." or "," as decimal mark, whatever the language; only
when both occur is the last one the mark and the others grouping (pasted from online banking),
and one repeated alone groups ("1.234.567"). Spaces and apostrophes are ignored. A typed
"1.500" meant as 1,500 € therefore has three decimals and is refused, never read 1000 times too
small. U+00A0 rather than the narrow U+202F: the UI font has no U+202F, so it would come from a
system fallback font or show a box.
- Alternative: keep the language's grouping and guess (the earlier rule: one separator followed
  by three digits groups, except in three-decimal currencies). Rejected: the same text meant
  different amounts per currency and language.

## Risks / Trade-offs

- [Native names in scripts the UI font lacks (CJK, Arabic, Devanagari …)] → GPUI falls back to
  system fonts; checked with a screenshot of the list. A missing system font shows boxes for
  that name only, the code and symbol stay readable.
- [Right-to-left names next to left-to-right codes] → names stand in their own text element;
  checked in the screenshot.
- [Withdrawn currencies stay in the table] → harmless: they are just list entries.
- [Database without the `accounts.currency` default] → `001_schema.sql` changes; nothing is
  released, the owner creates the database anew.

## Migration Plan

`001_schema.sql` is edited (pinned hash updated) because no release exists; an existing
development database must be deleted once. Settings files without `currency` read as Euro.
