# Tasks

## 1. Core: currency table and parsing

- [x] 1.1 Add `restgeld_core::currency` (table, `Currency` handle, lookup by code, list order, serde as code); verify unit tests: EUR first then sorted by code, no duplicate codes, decimals of JPY 0 / KWD 3 / EUR 2, unknown code fails to deserialise, search for "chf" and "złoty"
- [x] 1.2 Replace `Money::parse_decimal` with a version taking the decimals (extra digits only as zeros); verify tests for yen, dinar, euro and the overflow edge
- [x] 1.3 Add the rounding step to `ForecastSettings` and use it for "Free to spend"; verify the engine test for the yen rounding scenario

## 2. CAMT parser and store

- [x] 2.1 Determine the statement currency, read amounts with its decimals, add `UnknownCurrency` and `MixedCurrency`, split batches only in the statement's currency; verify parser tests for a CHF, a JPY and an XAU file, a mixed entry and the batch rule
- [x] 2.2 Write `accounts.currency` from `NewAccount`, drop its default in `001_schema.sql` (pinned hash), read it into `Account`; verify store tests that a new account keeps its currency
- [x] 2.3 Pair only bookings of one currency in transfer and settlement matching; verify the store test for −500.00 EUR / +500.00 CHF

## 3. App: setting, formatting, amount fields

- [x] 3.1 Add `currency` to the settings (lenient, default Euro) and to the app state; verify the settings tests for a missing and an unknown code
- [x] 3.2 Format amounts with the currency in `format.rs` and every caller, foreign cards with the account's currency; verify format tests for the yen, dinar and Swiss franc scenarios in both languages
- [x] 3.3 Read amount fields with the currency (`parse_amount`), label them with its symbol, show it next to the buffer; verify tests for "1 500" and "12,5" in yen and "1.234" in dinar, and the "Betrag in CHF" label
- [x] 3.4 Rescale the buffer on a currency change; verify the app test for 2,500 € → 2,500 CHF

## 4. App: import and accounts in another currency

- [x] 4.1 Reject statements in another currency than the setting and statements for a known account of another currency, create new accounts with the file's currency; verify GPUI tests for the CHF-file-under-Euro message and a CHF account created under CHF
- [x] 4.2 Split the ledger into counted and foreign accounts, drop planned entries of foreign accounts from the analysis, render foreign cards with note, rename and delete; verify the GPUI test for switching Euro → CHF → Euro

## 5. App: currency picker

- [x] 5.1 Build the searchable currency list and put it on the welcome screen below the language; verify the GPUI test that picking CHF on the welcome screen saves CHF
- [x] 5.2 Add the currency row with the list to the settings; verify the GPUI test that picking JPY there shows amounts in yen and Escape closes the list
- [x] 5.3 Add all new texts to both locale files and replace the euro wording; verify the locale completeness test and check the welcome screen and settings in both languages in the running app, including the rendering of non-Latin names

## 6. Specs and docs

- [x] 6.1 Update the EUR-only wording in the in-flight changes (app-shell Locale-aware formatting, statement-import Batch entries and Currency, balance-forecast Free to spend and Forecast settings, camt design non-goal); verify `openspec validate --all --strict`
- [x] 6.2 Mention the currency setting in both READMEs and the CHANGELOG; verify the text against the app

## 7. Separators

- [x] 7.1 Group thousands by a no-break space in `format.rs` and read "." and "," as decimal mark in `parse_amount` (D9); verify format tests in both languages and parse tests for the Euro, Yen and Copied amount scenarios
- [x] 7.2 Update the amount texts in the specs, tests, locale placeholder and README alt texts; retake the README screenshots from `--demo`; verify `openspec validate --all --strict` and the screens in both languages
