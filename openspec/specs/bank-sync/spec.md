# bank-sync Specification

## Purpose

Fetches booked transactions and balances from the connected banks into the same import that
reads export files, so new bookings arrive without exporting anything, never twice, and the
user always sees what a fetch did or why it failed.

## Requirements

### Requirement: Fetch now
Each connection card SHALL have "Fetch now", which reads the booked transactions of every ticked account of that connection. With two or more connections the screen SHALL also offer "Fetch all", which runs the connections one after another. A connection SHALL run at most one fetch at a time; "Fetch now" SHALL be unavailable while one runs.

#### Scenario: One connection
- **WHEN** the user clicks "Fetch now" on a connection with two ticked accounts
- **THEN** the booked transactions of both accounts are fetched and stored

#### Scenario: Fetch all
- **WHEN** the user clicks "Fetch all" with two connections
- **THEN** the second connection starts after the first has ended, whatever the first one's outcome

#### Scenario: Another card while one runs
- **WHEN** a fetch runs and the user clicks "Fetch now" on another connection
- **THEN** that card says that it waits, and its fetch starts after the first one has ended

### Requirement: Statement format
An account SHALL be fetched as CAMT when the bank offers CAMT for it, and as MT940 otherwise. The format of an account's first fetch SHALL stay its format for every later fetch, also when the bank later offers the other one. When the bank no longer offers an account's format, the fetch of that account SHALL fail and say so.

#### Scenario: Bank offers both
- **WHEN** the bank offers CAMT and MT940 for an account
- **THEN** the account is fetched as CAMT

#### Scenario: Bank offers only MT940
- **WHEN** the bank offers only MT940 for an account
- **THEN** the account is fetched as MT940 and its card says that it is filled from the bank only

#### Scenario: Bank adds CAMT later
- **WHEN** an account was first fetched as MT940 and the bank later offers CAMT as well
- **THEN** the account is still fetched as MT940

### Requirement: MT940 bookings
For an account fetched as MT940 each booked entry SHALL be stored with booking date, value date, signed amount in cents, currency, and, where the statement gives them, counterparty name and IBAN, creditor ID, mandate reference, end-to-end ID, remittance text and the bank's transaction code. Entries marked as pending SHALL be skipped and counted. After storing, the same linking, detection and forecast refresh SHALL run as after a file import.

#### Scenario: Direct debit in MT940
- **WHEN** an MT940 statement holds a debit of 85.00 EUR from "Stadtwerke" with creditor ID DE98ZZZ09999999999 and mandate reference M-123
- **THEN** a transaction of −8500 cents is stored with that counterparty, creditor ID and mandate reference

#### Scenario: Entry without structured details
- **WHEN** an MT940 entry carries only an amount, a date and one line of text
- **THEN** it is stored with that text as remittance and the other fields empty

### Requirement: Either fetch or files for MT940 accounts
An account fetched as MT940 SHALL not accept export files, and an account that holds bookings from export files SHALL not be fetched as MT940, because the two formats describe the same booking differently and it would be stored twice. Both refusals SHALL say this reason and name the account. Accounts fetched as CAMT SHALL accept export files as before.

#### Scenario: File for an MT940 account
- **WHEN** the user imports an export file for an account that is fetched as MT940
- **THEN** the file is reported as skipped with the reason that this account is filled from the bank and cannot take files, and nothing from it is stored

#### Scenario: MT940 for an account with files
- **WHEN** a bank offers only MT940 for an account whose bookings came from export files
- **THEN** the account is listed as unavailable for fetching, with the reason that it already holds bookings from files

#### Scenario: Start over from the bank
- **WHEN** the user deletes that account and ticks it again in the connection
- **THEN** the next fetch creates the account from the bank's data and it is fetched as MT940 from then on

### Requirement: Same import as files
Statements fetched as CAMT SHALL pass through the statement import exactly like exported files of the same format: the same transaction fields, booked entries only, batch entries, currency rules, account recognition, new-account dialog, transfer linking, and the refresh of detection and forecast. Accounts fetched as MT940 SHALL use the same account recognition and new-account dialog.

#### Scenario: New account from the bank
- **WHEN** the first fetch delivers statements for an identifier restgeld does not know
- **THEN** the new-account dialog asks for name and kind as it does for a file

#### Scenario: Pending entry
- **WHEN** a fetched statement contains an entry with status PDNG
- **THEN** it is not stored and the account's result line counts one skipped pending entry

### Requirement: No duplicates across fetch and file
A booking fetched as CAMT and the same booking imported from an export file, in either order, SHALL be stored once. Fetching overlapping periods, in either format, SHALL not create duplicates. All parts of one account's answer in one fetch SHALL count as one statement: identical bookings of the same day SHALL all be kept when that answer holds them that many times, also when they sit in different parts of it.

#### Scenario: Overlapping MT940 fetches
- **WHEN** an account fetched as MT940 is fetched for 1 to 20 March and then for 10 to 31 March
- **THEN** the bookings of 10 to 20 March exist once

#### Scenario: File first, then fetch
- **WHEN** the user imported an export for March and then fetches a period that includes March
- **THEN** the March bookings exist once

#### Scenario: Fetch first, then file
- **WHEN** the user fetched March and then imports an export for March
- **THEN** the import reports 0 new transactions for March

#### Scenario: Two identical coffees in two parts
- **WHEN** the bank's answer for one account comes in two parts, each with a debit of 3.20 EUR at the same café on the same day with identical texts
- **THEN** both debits are stored, and fetching the same period again adds none

### Requirement: Fetch period
The first fetch of an account SHALL ask for everything the bank keeps for it, which the bank states itself and which ranges from about 90 days to several years. Later fetches SHALL ask from 14 days before that account's last successful fetch up to today.

#### Scenario: First fetch
- **WHEN** an account is fetched for the first time and the bank keeps 13 months
- **THEN** the fetch asks for the last 13 months

#### Scenario: Later fetch
- **WHEN** an account was last fetched successfully on 1 Dec 2026 and is fetched again on 15 Dec 2026
- **THEN** the fetch asks for 17 Nov 2026 to 15 Dec 2026

### Requirement: Balance after fetch
After a successful fetch each fetched account SHALL have the bank's booked balance and its date, taken from the fetched statements when they contain one and otherwise asked from the bank in the same dialog. Amounts SHALL be converted to cents exactly; a balance that is not a whole number of cents SHALL fail that account's fetch.

#### Scenario: Balance in the statements
- **WHEN** the fetched statements end with a closing booked balance of 1977.43 EUR on 14 Dec 2026
- **THEN** the account card shows "€1 977.43" with the date 14 Dec 2026

#### Scenario: No balance in the statements
- **WHEN** the fetched statements contain no balance and the bank reports a booked balance of 1977.43 EUR for 14 Dec 2026 on request
- **THEN** the account card shows "€1 977.43" with the date 14 Dec 2026

### Requirement: Fetch at start
The "Bank connection" settings SHALL offer "Fetch at start", off by default. When on, the app SHALL fetch once after start, after unlocking, for every connection with a remembered PIN, and skip the others. While no connection has a remembered PIN the switch SHALL be disabled and say that it needs a remembered PIN. A fetch at start SHALL never open a dialog by itself and never delay the window.

#### Scenario: Default
- **WHEN** a user who never touched the setting starts the app with a connected bank
- **THEN** no fetch runs until the user clicks "Fetch now"

#### Scenario: Approval needed at start
- **WHEN** "Fetch at start" is on and the bank asks for approval during the fetch at start
- **THEN** a notice above every screen names the bank and offers "Approve", and the approval dialog opens only when the user clicks it

#### Scenario: Failure at start
- **WHEN** the fetch at start fails because the bank is unreachable
- **THEN** the app is fully usable and the connection card shows the failure

#### Scenario: New accounts at start
- **WHEN** the fetch at start brings bookings of an account restgeld does not know yet
- **THEN** the known accounts are stored and the import ends; the card says "New accounts waiting" for the unknown one, a notice above every screen says "The fetch at start found new accounts at" the bank and offers "Add", file import and fetches stay possible, and the new-account dialog opens only when the user clicks "Add"; the next fetch of that connection replaces the waiting bookings

### Requirement: Progress and cancel
While a fetch runs, its connection card SHALL show the current step (connecting, waiting for approval, fetching account n of m, storing) and "Cancel". The window SHALL keep responding and every screen SHALL stay usable. Cancelling SHALL take effect at the latest when the bank's current answer has arrived, and SHALL end the dialog with the bank.

#### Scenario: Slow bank
- **WHEN** the bank takes 20 seconds to answer
- **THEN** the card shows the step, and the user can switch screens and scroll meanwhile

#### Scenario: Cancel while waiting for approval
- **WHEN** the user clicks "Cancel" while the bank waits for approval
- **THEN** the fetch ends without storing the account in progress, and the card says that the fetch was cancelled

### Requirement: Fetch result
After a fetch the import results SHALL list one line per fetched account with its name and the numbers of transactions read, new, already present and skipped pending, and of transfers linked, or the reason it failed. The connection card SHALL show the time of its last successful fetch, and the account cards SHALL show that their last import came from the bank.

#### Scenario: Result line
- **WHEN** a fetch reads 214 transactions for the checking account, 12 of them new
- **THEN** its result line reads like "214 transactions, 12 new, 202 already present" with the account name

### Requirement: Atomic per account
Each account's fetched statements and balance SHALL be stored completely or not at all. A failure for one account SHALL neither undo nor stop the other accounts of that fetch, unless it ends the bank dialog (the connection fails, an answer has no end, or the bank aborts the dialog): then the accounts not fetched yet SHALL fail with the same reason, and the next fetch SHALL take them. A fetch that fails or is cancelled SHALL leave everything stored before untouched.

#### Scenario: One account fails
- **WHEN** a fetch covers two accounts and the bank refuses the second
- **THEN** the first account's new transactions are stored and the second is reported with the reason

#### Scenario: The dialog ends
- **WHEN** a fetch covers three accounts, the first is stored, and the connection to the bank breaks during the second
- **THEN** the first account's transactions stay stored, the second and the third fail with the reason that the bank could not be reached, and the next fetch asks for both

### Requirement: Complete or failed
A fetch SHALL never report success with fewer bookings than the bank sent. When any part of the bank's answer for an account cannot be read, or the answer does not end within fixed limits of messages and size, that account's fetch SHALL fail, say that the bank's answer could not be read completely, and store nothing of it.

#### Scenario: One part unreadable
- **WHEN** the bank's answer for an account comes in three parts and the second cannot be read
- **THEN** the account's fetch fails with that reason and none of the three parts is stored

#### Scenario: Answer without end
- **WHEN** a bank keeps announcing further parts of an answer without end
- **THEN** the fetch of that account stops at the limit and fails, and the app keeps responding

### Requirement: Registration not yet known to the bank
When the bank answers that the product is not registered (return code 9078), the app SHALL say that this bank does not accept restgeld's registration yet, that banks take new registrations over at different times, which can take weeks, and that importing export files still works. It SHALL not retry by itself.

#### Scenario: Bank not ready
- **WHEN** the user connects a bank that answers 9078
- **THEN** no connection is saved and the dialog explains that the bank does not accept restgeld's registration yet and that file import works meanwhile

### Requirement: Failures in plain words
A failed connect or fetch SHALL name its cause in the UI language: bank not reachable, certificate not trusted, access locked by the bank, approval rejected or not given in time, the bank offers no transactions for this account in a format restgeld reads, or, for anything else, the bank's own message with its return code. It SHALL say whether trying again makes sense.

#### Scenario: Access locked
- **WHEN** the bank answers that the access is locked
- **THEN** the card says that the bank has locked this access and that it must be unlocked at the bank, and offers no retry

#### Scenario: Unknown refusal
- **WHEN** the bank refuses with a return code the app has no own text for
- **THEN** the card shows the bank's message and its return code

### Requirement: Error log
After a failed or partly failed connect or fetch, the connect dialog or the connection card SHALL offer "Copy error log", and the log SHALL go to the terminal as a warning. It SHALL hold, per step, what restgeld asked, the bank's messages as segment names and return code numbers, and how the step ended, plus the app version and the bank code. It SHALL hold no login name, PIN, TAN, name, IBAN, account number, amount or text of the bank.

#### Scenario: Copy after a failed fetch
- **WHEN** a fetch of two accounts fails for the second
- **THEN** the card offers "Copy error log", and the copied log names the steps of both accounts, the bank's return code of the refusal and the import counts of the first

#### Scenario: Copy after a failed connect
- **WHEN** connecting a bank fails
- **THEN** the dialog offers "Copy error log" below the reason

#### Scenario: Nothing personal in the log
- **WHEN** the bank's refusal names the account holder
- **THEN** the log holds the refusal's return code but neither that text nor the login name, PIN, IBANs or account names

### Requirement: Dialogs are ended
Every dialog the app opens with a bank SHALL be ended with the bank, also after a failure or a cancel, as far as the bank still answers. A failing end SHALL not turn a successful fetch into a failed one.

#### Scenario: Failure in the middle
- **WHEN** fetching the second account fails after the first succeeded
- **THEN** the app still sends the end of the dialog before it reports the result
