# statement-import Specification

## Purpose

Turns bank statement files exported from online banking (CAMT.052 and CAMT.053, plain or zipped)
into stored transactions and balances, without duplicates, so detection and forecasting have data.

## Requirements

### Requirement: Accepted inputs
The import SHALL accept any mix of XML files and ZIP archives in one action, chosen in a file dialog (multi-select) or dropped onto the import area. ZIP archives SHALL be unpacked in memory; while an archive holds at least one XML entry, its entries that are not XML SHALL be skipped silently. Nested ZIPs SHALL not be opened. An archive without any XML entry SHALL be reported with an error that counts its skipped entries by file extension, and stores nothing.

#### Scenario: One ZIP with several XML files
- **WHEN** the user imports a ZIP containing three CAMT.052 XML files and a PDF
- **THEN** the three XML files are imported and the PDF is ignored without an error

#### Scenario: Several loose XML files
- **WHEN** the user selects five XML files at once in the file dialog
- **THEN** all five are imported in one action

#### Scenario: Two ZIPs for two accounts
- **WHEN** the user drops the checking account ZIP and the credit card ZIP together
- **THEN** each file's transactions are assigned to its own account

#### Scenario: ZIP without XML
- **WHEN** the user imports a ZIP holding twelve `.mt940` files and nothing else
- **THEN** the ZIP gets a result line saying that it holds no statement restgeld can read, that 12 `.mt940` entries were skipped and that they are MT940, and nothing is stored

#### Scenario: Empty ZIP
- **WHEN** the user imports a ZIP without any entry
- **THEN** the ZIP gets a result line saying that it is empty

### Requirement: Size limits
The import SHALL refuse a file larger than 256 MiB, an XML document larger than 64 MiB (also one inside a ZIP) and a document with an amount above 10^14 cents. Each refused file or document SHALL be listed with an error in the import result and store nothing, while the other files of the action still import.

#### Scenario: Oversized entry in a ZIP
- **WHEN** a ZIP holds one XML file that unpacks to 80 MiB and one normal XML file
- **THEN** the large one is reported with an error naming the 64 MiB limit and the normal one is imported

#### Scenario: Absurd amount
- **WHEN** an entry's amount is 2,000,000,000,000.00 EUR
- **THEN** that file is reported with an error and nothing from it is stored

### Requirement: Supported formats
The import SHALL read ISO 20022 camt.052 (reports) and camt.053 (statements) in any message version (001.02 and later), identified by the document namespace. Other XML SHALL be reported as "not a supported statement format" for that file. A file whose content is MT940 or a PDF, also among the skipped entries of an archive without statements, SHALL be reported by that format, with the advice to choose CAMT when exporting, which some banks just call "XML".

#### Scenario: camt.052 version 08
- **WHEN** a file with namespace urn:iso:std:iso:20022:tech:xsd:camt.052.001.08 is imported
- **THEN** its entries are read

#### Scenario: Unrelated XML
- **WHEN** a pain.001 file is imported
- **THEN** that file is reported as not a supported statement format and the other files of the action still import

#### Scenario: Loose MT940 file
- **WHEN** the user imports a file `umsaetze.txt` whose content is an MT940 statement
- **THEN** that file's line says that restgeld can't read MT940, to choose CAMT when exporting, and that some banks just call it "XML"

#### Scenario: PDF statement
- **WHEN** the user imports a PDF statement
- **THEN** that file's line says that restgeld can't read PDF statements, with the same advice

#### Scenario: ZIP of MT940 files
- **WHEN** the user imports a ZIP holding only MT940 files
- **THEN** the ZIP's line also gives the MT940 advice

### Requirement: Transaction fields
For each booked entry the import SHALL store: account, booking date, value date, signed amount in cents, currency, counterparty name and IBAN (creditor for debits, debtor for credits), creditor ID, mandate reference, end-to-end ID, bank reference, remittance text and bank transaction code, leaving absent fields empty.

#### Scenario: SEPA direct debit
- **WHEN** an entry is a debit of 85.00 EUR from creditor "Stadtwerke" with creditor ID DE98ZZZ09999999999 and mandate reference M-123
- **THEN** a transaction of −8500 cents is stored with that counterparty, creditor ID and mandate reference

### Requirement: Booked entries only
Entries with status booked SHALL be imported. Pending or informational entries SHALL be skipped and counted in the file result as "pending, skipped".

#### Scenario: Pending card payment
- **WHEN** a report contains an entry with status PDNG
- **THEN** it is not stored and the result for that file mentions one skipped pending entry

### Requirement: Batch entries
An entry that contains several transaction details SHALL be stored as one transaction per detail only when every detail has its own amount in the account's currency and the details add up to the entry amount. Otherwise, for example when a detail lacks its amount, is in another currency or the sum differs, the entry SHALL be stored as one transaction.

#### Scenario: Collective booking
- **WHEN** one entry of −300.00 EUR holds three details of −100.00 EUR each
- **THEN** three transactions of −10000 cents are stored

#### Scenario: Details that do not add up
- **WHEN** one entry of −300.00 EUR holds three details of −100.00, −100.00 and −50.00 EUR
- **THEN** one transaction of −30000 cents is stored

### Requirement: Currency
Only files in the app's currency SHALL be imported (currency: Import in the app's currency). A file in another currency SHALL be rejected with a message naming its currency and the app's currency.

#### Scenario: USD account
- **WHEN** the app's currency is Euro and a file for an account in USD is imported
- **THEN** the file is rejected with a message naming USD and EUR and no transaction from it is stored

### Requirement: No duplicates
Importing the same file again, or files with overlapping periods, SHALL not create duplicate transactions. Identical transactions that occur several times on the same day SHALL all be kept as long as one imported file contains them that many times. Several report pages (Rpt or Stmt) of the same account in one document SHALL count as one statement for this.

#### Scenario: Re-import
- **WHEN** the user imports the same ZIP twice
- **THEN** the second import reports 0 new transactions

#### Scenario: Overlapping exports
- **WHEN** the user imports an export for January to March and then one for March to May
- **THEN** March transactions exist once and April and May are added

#### Scenario: Two identical coffees
- **WHEN** a file contains two debits of 3.20 EUR at the same café on the same day with identical texts and is imported twice
- **THEN** exactly two such transactions are stored

#### Scenario: Same coffee on two pages
- **WHEN** a document holds two report pages of the checking account, each with a debit of 3.20 EUR at the same café on the same day with identical texts
- **THEN** both debits are stored, and importing the document again adds none

### Requirement: Atomic per file
Each file SHALL be imported in a single transaction: either all of its entries and balances are stored or none. A failing file SHALL not stop the other files of the same action.

#### Scenario: Broken file among good ones
- **WHEN** an action contains two valid files and one truncated XML file
- **THEN** the two valid files are imported and the truncated one is reported with its file name and stores nothing

### Requirement: Import result
After an import action the app SHALL list each file (archive name and inner file count for ZIPs) with: account, number of transactions read, new, already present, skipped pending, transfers linked, or the error. Every selected file SHALL get a line, also one from which nothing was read. The list SHALL stay visible until the next import or until the user leaves the screen.

#### Scenario: Result line
- **WHEN** a ZIP with 3 files and 214 transactions, 12 of them new, is imported
- **THEN** its result line reads like "214 transactions, 12 new, 202 already present" with the account name

#### Scenario: Nothing read
- **WHEN** an import action holds one file from which no statement could be read
- **THEN** the result list shows a line for that file with the reason

### Requirement: Post-import refresh
A successful import SHALL trigger transfer linking, recurrence detection and forecast recalculation where those capabilities exist, and every screen SHALL show the new data without restart.

#### Scenario: Overview after import
- **WHEN** an import adds transactions
- **THEN** the transactions screen lists them without restarting the app

### Requirement: What the import area takes
The import area SHALL say that it takes XML or ZIP files with a CAMT export.

#### Scenario: Accounts screen
- **WHEN** the user opens "Accounts" in English
- **THEN** the import area reads "Drop an XML or ZIP file with a CAMT export here"

### Requirement: Problem report
When at least one selected file of an import ends with an error, the result list SHALL end with a link that opens the project's new-issue form on GitHub in the browser, filled in with a report: the restgeld version, the operating system and, for each failed file, only the kind of its error. The report SHALL hold no file names, account names, IBANs, amounts or texts from the files. Nothing SHALL leave the computer before the user clicks the link.

#### Scenario: Link after a failed file
- **WHEN** the user imports a ZIP holding twelve `.mt940` files and nothing else
- **THEN** the result list ends with the link "Report the problem on GitHub", and the report it fills in reads like "ZIP archive: no statement, 12 entries skipped (12 × .mt940, MT940)"

#### Scenario: No personal data in the report
- **WHEN** a file named after an IBAN fails because an amount in it cannot be read
- **THEN** the report says that a statement was malformed and holds neither the file name nor the amount

#### Scenario: Successful import
- **WHEN** every file of an import is stored
- **THEN** the result list shows no link

#### Scenario: Failed fetch
- **WHEN** a fetch from the bank fails and no file was imported
- **THEN** the result list shows no link
