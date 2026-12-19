# Spec Delta

## MODIFIED Requirements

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

### Requirement: Import result
After an import action the app SHALL list each file (archive name and inner file count for ZIPs) with: account, number of transactions read, new, already present, skipped pending, transfers linked, or the error. Every selected file SHALL get a line, also one from which nothing was read. The list SHALL stay visible until the next import or until the user leaves the screen.

#### Scenario: Result line
- **WHEN** a ZIP with 3 files and 214 transactions, 12 of them new, is imported
- **THEN** its result line reads like "214 transactions, 12 new, 202 already present" with the account name

#### Scenario: Nothing read
- **WHEN** an import action holds one file from which no statement could be read
- **THEN** the result list shows a line for that file with the reason

## ADDED Requirements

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
