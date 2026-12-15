# currency Specification

## Purpose

Lets restgeld work with any currency: one currency for the whole app, chosen by the user, which
decides how amounts are shown, typed and imported, and which accounts count.

## Requirements

### Requirement: Currency setting
The app SHALL have one currency, an ISO 4217 code kept in the settings file, default Euro. It SHALL be changeable at any time, also when accounts exist, and the change SHALL apply without restart. A code that is not in the currency list SHALL be an invalid value (Settings persistence). Amounts SHALL never be converted between currencies.

#### Scenario: Settings file without a currency
- **WHEN** the app starts with a settings file that has no currency
- **THEN** the currency is Euro and amounts read "1 234,50 €" in German

#### Scenario: Demo
- **WHEN** the app starts with `--demo`
- **THEN** the currency is Euro, whatever the user's own settings say

### Requirement: Currency on the welcome screen
The welcome screen SHALL ask for the currency below the language, with the currency list and Euro preselected. "Continue" SHALL save both choices.

#### Scenario: Swiss user
- **WHEN** the user picks "CHF" on the welcome screen and continues
- **THEN** the settings file holds CHF and every amount in the app is shown in CHF

### Requirement: Currency in the settings
The settings SHALL show the current currency (code, symbol, name) and open the currency list to pick another one.

#### Scenario: Change the currency
- **WHEN** the user opens the currency in the settings and picks "JPY"
- **THEN** the list closes, the setting shows JPY and all amounts are shown in yen

### Requirement: Currency list
The list SHALL hold every current ISO 4217 currency of a country or currency union (no fund, metal or test codes), each with code, symbol and its name in its own language, not translated. Euro SHALL come first, the others sorted by code. A search field SHALL filter by code, symbol or name, ignoring case.

#### Scenario: Order
- **WHEN** the list opens with an empty search
- **THEN** its first rows are EUR, AED, AFN

#### Scenario: Search by code
- **WHEN** the user types "chf"
- **THEN** only "CHF · Schweizer Franken" remains

#### Scenario: Search by native name
- **WHEN** the user types "złoty"
- **THEN** only PLN remains

#### Scenario: Mouse wheel
- **WHEN** the list is open in the settings and the user turns the mouse wheel over it
- **THEN** the list scrolls while the settings stay in place (app-shell: Nested scrolling), and a new search starts again at the top

### Requirement: Amounts in the currency
Amounts SHALL show the currency's symbol (its own sign if one is common, else its code) and its number of decimals. German SHALL put the symbol after the number, English before it, with a space when the symbol ends in a letter or a period. Thousands SHALL be grouped by a no-break space in both languages, never by "." or ","; the decimal mark follows the language. Texts that name the currency, such as "Amount in €", SHALL use the symbol.

#### Scenario: Yen in German
- **WHEN** the currency is JPY, the language German and an amount of −1234 yen is shown
- **THEN** it reads "−1 234 ¥"

#### Scenario: Kuwaiti dinar in English
- **WHEN** the currency is KWD, the language English and an amount of 1234.5 dinars is shown
- **THEN** it reads "KWD 1 234.500"

#### Scenario: Form label
- **WHEN** the currency is CHF and the user opens a planned entry in German
- **THEN** the amount field is labelled "Betrag in CHF"

### Requirement: Typing amounts
Amount fields SHALL read "." and "," as decimal mark in both languages, so a single one is always the decimal mark. Only when both occur SHALL the last one be the decimal mark and the others group thousands; one repeated without the other SHALL group thousands. Spaces and apostrophes SHALL be ignored. More decimals than the currency has SHALL be refused, zeros too. The currency's symbol and code MAY be typed along, in any case.

#### Scenario: Euro
- **WHEN** the currency is Euro and the user types "1500,5", "1 500.50" or "1.500,50" as a balance
- **THEN** 1500.50 EUR is saved each time, while "1.500" is refused

#### Scenario: Yen
- **WHEN** the currency is JPY and the user types "1 500" as a balance
- **THEN** 1500 yen is saved, while "1.500", "12,5" and "1500.00" are refused

#### Scenario: Three decimals
- **WHEN** the currency is KWD and the user types "1.234"
- **THEN** it means 1.234 dinars

#### Scenario: Copied amount
- **WHEN** the currency is Euro and the user pastes "1.234.567,89", "1,234,567.89" or "1'234'567.89"
- **THEN** 1234567.89 EUR is saved each time

### Requirement: Import in the app's currency
A statement SHALL be imported only when its currency (the account currency in the file, else that of its amounts) is the app's currency; its amounts SHALL be read with that currency's decimals, extra decimals only as zeros. Otherwise the file SHALL be rejected with a message naming the file's and the app's currency and the setting to change. A currency not in the list SHALL be rejected naming its code.

#### Scenario: Wrong currency
- **WHEN** the currency is Euro and the user imports a file for an account in CHF
- **THEN** nothing from it is stored and its result says that the file is in CHF, restgeld is set to EUR, and the currency can be changed in the settings

#### Scenario: Yen file
- **WHEN** the currency is JPY and a file holds a debit of "1500" JPY
- **THEN** a debit of 1,500 yen is stored and shown as "−1 500 ¥"

#### Scenario: Unknown code
- **WHEN** a file's account currency is "XAU"
- **THEN** the file is rejected with a message naming XAU

### Requirement: Account currency
A new account SHALL take the currency of its file. A file for a known account in another currency than that account SHALL be rejected with a message naming both.

#### Scenario: New account
- **WHEN** the currency is CHF and the first file of an account in CHF is imported
- **THEN** the account is created in CHF

### Requirement: Accounts in another currency
An account in another currency than the app's SHALL count nowhere: not in balances, forecast, detection, planned entries or "Transactions". Its card on "Accounts" SHALL show its balance in its own currency and a note naming both currencies, and SHALL offer rename and delete. No data SHALL change; switching back SHALL count it again.

#### Scenario: Switch away and back
- **WHEN** all accounts are in Euro and the user switches the currency to CHF
- **THEN** "Overview" shows no forecast but "No accounts in CHF", each account card says the account is in EUR while restgeld is set to CHF, and after switching back to Euro everything shows as before

### Requirement: Fixed amounts in currency units
The default buffer SHALL be 1,000 units of the currency and "Free to spend" SHALL be rounded down to whole 10 units. When the currency changes, the buffer SHALL keep the number the user sees.

#### Scenario: Rounding in yen
- **WHEN** the currency is JPY, the lowest cautious total 123,456 yen and the buffer 1,000 yen
- **THEN** "Free to spend" is 122,450 yen

#### Scenario: Buffer after a change
- **WHEN** the buffer is 2,500 € and the user switches the currency to CHF
- **THEN** the buffer is 2,500 CHF

### Requirement: Transfers within one currency
Transfer and credit-card settlement linking SHALL only pair bookings of the same currency. A payment to an own account in another currency SHALL not be marked as transfer: the money leaves the counted accounts.

#### Scenario: Same number, other currency
- **WHEN** a Euro account pays −500.00 EUR to the IBAN of a CHF account, which shows +500.00 CHF the next day
- **THEN** the two bookings are not linked and the −500.00 EUR count as spending
