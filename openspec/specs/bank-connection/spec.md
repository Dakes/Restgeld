# bank-connection Specification

## Purpose

Connects restgeld directly to the user's banks over FinTS: which banks are connected, how the
user logs in and approves, which of a bank's accounts are used, and the guarantees that the app
talks only to the bank, only reads, and keeps the login secret.

## Requirements

### Requirement: Product registration number
Banks answer only registered FinTS products. The app SHALL use only the registration number compiled into it; there SHALL be no way to enter or change a number at run time. It SHALL send the number only to the FinTS server of a bank the user connects, in the product field of the dialog initialisation, and SHALL never show it or write it to a log or file.

#### Scenario: Official release
- **WHEN** the user connects a bank with an official release
- **THEN** the built-in number goes to that bank's FinTS server and appears nowhere on screen or in the log

#### Scenario: No field for a number
- **WHEN** the user looks through every screen and the settings of any build
- **THEN** there is no field to enter a FinTS product registration number

### Requirement: Build without registration
In a build without a compiled-in number the bank connections area SHALL say that this build has no FinTS registration and cannot fetch from banks, that the official releases can, and that building from source with an own registration is described in the README. Connecting and fetching SHALL be unavailable; everything else, including file import, SHALL work.

#### Scenario: Self-built app
- **WHEN** a user starts a build made from source without a number and opens "Accounts"
- **THEN** the bank connections area explains the missing registration, offers no "Connect a bank", and file import works as before

### Requirement: Bank search
To connect, the user SHALL pick the bank from a built-in directory, listed by name, which typing part of a name or a bank code (BLZ) narrows. The directory SHALL be a copy of the Deutsche Kreditwirtschaft's list of FinTS banks, compiled into the app, and the only source of server addresses: there SHALL be no way to type an address. Every dialog SHALL go to the directory's current address for the connection's bank code.

#### Scenario: Before typing
- **WHEN** the user opens the bank search and types nothing
- **THEN** every bank of the directory is listed in alphabetical order of its name, and Enter picks none

#### Scenario: Search by name
- **WHEN** the user types "muster" into the bank search
- **THEN** the banks whose name contains "muster" are listed with their bank codes, ignoring upper and lower case

#### Scenario: Search by bank code
- **WHEN** the user types "12345678"
- **THEN** the bank with bank code 12345678 is listed

#### Scenario: Address changed in a new release
- **WHEN** a new release's directory has another server address for the bank code of an existing connection
- **THEN** the next fetch of that connection goes to the new address without any action by the user

#### Scenario: Bank left the directory
- **WHEN** a new release's directory no longer holds the bank code of an existing connection, for example after a merger
- **THEN** the connection card says that this bank is no longer listed and that the user should connect the bank it merged into, and nothing is sent anywhere

### Requirement: Bank search matching
The bank search SHALL list the banks whose name holds every typed word, in any order, ignoring case and umlauts, and the banks whose bank code holds typed digits anywhere, those starting with them first. Only when no bank fits as typed SHALL it list names that fit with typos, at most one in a word of 5 to 8 letters and two in a longer one, the fewest typos first. Digits SHALL never fit with typos.

#### Scenario: Several words
- **WHEN** the user types "tal beispiel"
- **THEN** "Volksbank Beispieltal" is listed

#### Scenario: Part of a bank code
- **WHEN** the user types "4321"
- **THEN** the bank with bank code 87654321 is listed

#### Scenario: Typo
- **WHEN** the user types "musterbnak" and no bank name holds it
- **THEN** the banks named "Musterbank eG" are listed

#### Scenario: Typed correctly
- **WHEN** the user types "beispieltal", which one name holds and another is two typos away from
- **THEN** only the name that holds it is listed

### Requirement: Login
Connecting SHALL ask for the online banking login name and the PIN and SHALL check them with the bank before anything is saved. When the check fails, nothing SHALL be saved and the dialog SHALL stay open with the typed login name and the reason.

#### Scenario: Successful connect
- **WHEN** the user enters a valid login name and PIN and the bank accepts them
- **THEN** the connection is saved and the dialog continues with the bank's accounts

#### Scenario: Bank unreachable
- **WHEN** the bank's server does not answer while connecting
- **THEN** no connection is saved, and the dialog says that the bank could not be reached and keeps the login name

### Requirement: Several banks
The user SHALL be able to connect several banks, and one bank several times with different login names. Each connection SHALL have its own card showing the bank's name, the masked login name, and the time and outcome of its last fetch. The same bank code with the same login name SHALL be refused as already connected.

#### Scenario: Two banks
- **WHEN** the user has connected a cooperative bank and a savings bank
- **THEN** "Accounts" shows two connection cards, each with its own "Fetch now"

#### Scenario: Connected twice
- **WHEN** the user connects a bank code and login name that are already connected
- **THEN** the dialog says that this access is already connected and saves nothing

### Requirement: Remember PIN
The connect dialog and each connection card SHALL offer "Remember PIN". It SHALL be usable only while the database is encrypted with a password. Otherwise it SHALL stay visible but disabled, with an info mark, and explain on hover and on clicking the mark that remembering the PIN needs an encrypted database and where to turn encryption on. A remembered PIN SHALL be stored only inside the encrypted database.

#### Scenario: Encrypted database
- **WHEN** the database is encrypted and the user ticks "Remember PIN" while connecting
- **THEN** later fetches of that connection do not ask for the PIN

#### Scenario: Unencrypted database
- **WHEN** the database is not encrypted and the user opens the connect dialog
- **THEN** "Remember PIN" is greyed out, cannot be ticked, and its info mark says that this needs a database encrypted with a password, set under Settings, Security

#### Scenario: Only the PIN is forgotten
- **WHEN** the user unticks "Remember PIN" on a connection card
- **THEN** the PIN is deleted from the database, and the connection, its accounts and its transactions stay

### Requirement: PIN for one fetch
For a connection without a remembered PIN every fetch SHALL ask for the PIN first and SHALL keep it in memory only until that fetch has ended. Cancelling the question SHALL cancel the fetch.

#### Scenario: Ask every time
- **WHEN** the user clicks "Fetch now" on a connection without a remembered PIN
- **THEN** a dialog asks for the PIN, and the next fetch asks again

### Requirement: PIN rejected
When the bank rejects the PIN, the app SHALL say that the bank did not accept the PIN, SHALL delete the remembered PIN of that connection, and SHALL not try again by itself, so that an outdated PIN cannot lock the access.

#### Scenario: PIN changed at the bank
- **WHEN** the user changed the PIN in online banking and a fetch runs with the remembered old PIN
- **THEN** the fetch stops after one attempt with "The bank did not accept the PIN", the remembered PIN is gone, and the next fetch asks for the PIN

### Requirement: Encryption turned off
Turning database encryption off SHALL delete every remembered PIN. The confirmation for turning it off SHALL say so and name the number of affected connections before the user confirms.

#### Scenario: Two remembered PINs
- **WHEN** two connections have a remembered PIN and the user turns encryption off
- **THEN** the confirmation says that the remembered PINs of 2 bank connections will be deleted, and after confirming both connections ask for the PIN at the next fetch

### Requirement: Approval in the banking app
When the bank asks for approval in its app, the app SHALL show the bank's message and wait, asking the bank for the outcome no sooner and no more often than the bank allows. It SHALL continue by itself once approved and SHALL stop with a clear message when the bank reports rejection or that the time ran out. Where the bank forbids asking automatically, the dialog SHALL offer "I have approved" instead.

#### Scenario: Approved
- **WHEN** the bank asks for approval and the user approves in the banking app
- **THEN** the dialog closes by itself and the fetch continues

#### Scenario: Not approved in time
- **WHEN** the user does not approve and the bank reports that the time ran out
- **THEN** the fetch stops and says that the approval was not given in time

### Requirement: Typed TAN
When the bank asks for a TAN, the app SHALL show the bank's message and a field for the TAN. When the bank rejects the TAN, the app SHALL say so, with the remaining attempts when the bank states them, and SHALL offer the field again only while the bank allows another attempt.

#### Scenario: Correct TAN
- **WHEN** the bank asks for a TAN and the user types the right one
- **THEN** the fetch continues

#### Scenario: Wrong TAN
- **WHEN** the user types a wrong TAN and the bank answers that two attempts remain
- **THEN** the dialog says that the TAN was wrong and that 2 attempts remain, and the field is empty again

### Requirement: Picture to scan
When the bank sends a picture with its TAN request (photoTAN, QR code), the app SHALL show the picture sharp and large enough to scan from the screen, together with the bank's message and the TAN field. A picture in a format the app cannot show SHALL be reported as such, with the advice to choose another approval method.

#### Scenario: photoTAN
- **WHEN** the bank sends a PNG picture with its TAN request
- **THEN** the dialog shows the picture unscaled or enlarged by whole factors, the bank's message and the TAN field

### Requirement: Flicker code
When the bank sends a flicker code, the app SHALL show the five blinking bars with controls for their width and speed, together with the bank's message and the TAN field. The chosen width and speed SHALL be remembered.

#### Scenario: chipTAN optical
- **WHEN** the bank sends a flicker code
- **THEN** the dialog shows five bars blinking in the code's pattern, and making the bars wider takes effect at once and is still set at the next TAN request

### Requirement: Approval method choice
When the bank allows the user several approval methods, connecting SHALL let the user pick one by the bank's names for them, preselecting approval in the app when offered. The choice SHALL be remembered per connection and SHALL be changeable on its card.

#### Scenario: Two methods
- **WHEN** the bank allows app approval and chipTAN for the user
- **THEN** the connect dialog lists both by the bank's names with app approval preselected

#### Scenario: One method
- **WHEN** the bank allows exactly one method
- **THEN** it is used without asking

### Requirement: Accounts of a connection
After connecting, the app SHALL list the accounts the bank reports, each with masked identifier and the bank's product name, and let the user tick which ones to fetch. Accounts for which the bank offers transactions neither as CAMT nor as MT940 SHALL be listed as unavailable. The selection SHALL be changeable on the connection's card; an account the bank reports for the first time later SHALL appear there unticked.

#### Scenario: Pick accounts
- **WHEN** the bank reports a checking account, a savings account and a securities account
- **THEN** the checking and savings accounts can be ticked and the securities account is shown as unavailable

#### Scenario: Unticked account
- **WHEN** the user leaves the savings account unticked
- **THEN** no fetch asks the bank for its transactions

### Requirement: Disconnect
Removing a connection SHALL ask for confirmation and SHALL then delete its login name, remembered PIN and stored bank session. It SHALL keep the accounts and all their transactions, balances and planned entries.

#### Scenario: Remove a connection
- **WHEN** the user removes the connection to a bank whose checking account has 214 transactions
- **THEN** the connection card is gone and the account still shows its 214 transactions

### Requirement: Stored bank session
The app SHALL keep what the bank assigned to this installation (its system ID, the bank's parameters, the chosen approval method) in the database and reuse it for later fetches. A stored session that cannot be read after an update SHALL be discarded without a message, while the connection, its account selection and its remembered PIN stay.

#### Scenario: Second fetch
- **WHEN** a connection fetches for the second time
- **THEN** the bank sees the same system ID as at the first fetch

#### Scenario: Unreadable session after an update
- **WHEN** a new version cannot read the stored session of a connection
- **THEN** the connection is still listed with its accounts, and the next fetch sets the session up again

### Requirement: Only the bank
The app SHALL open network connections only to the FinTS server of a bank the user connects or has connected, only while a connect or fetch runs, only over HTTPS with a verified certificate, and SHALL not follow redirects. Without a bank connection the app SHALL open no network connection at all.

#### Scenario: No connection, no network
- **WHEN** a user who never connected a bank uses every screen of the app
- **THEN** the app opens no network connection

#### Scenario: Redirect
- **WHEN** the bank's server answers with a redirect to another address
- **THEN** the app does not follow it and reports that the bank's server answered unexpectedly

#### Scenario: Untrusted certificate
- **WHEN** the server's certificate cannot be verified
- **THEN** nothing is sent, and the app says that the bank's certificate is not trusted

### Requirement: Read only
The app SHALL send the bank only requests that read: starting and ending a dialog, bank and user parameters, approval, accounts, balances and transactions. It SHALL never send a payment order or change anything at the bank, and SHALL refuse to send any other request even if a part of the program asked for it.

#### Scenario: Refused order
- **WHEN** a message containing a transfer order is handed to the app's connection to the bank
- **THEN** the message is not sent and an error is reported

### Requirement: Nothing sensitive in logs
Logs SHALL never contain a PIN, a TAN, the registration number, login names, account identifiers, names, amounts, remittance texts or the bank's free-text messages. They MAY contain bank codes, server host names, return code numbers and counts.

#### Scenario: Failed fetch in the log
- **WHEN** a fetch fails because the bank rejects the PIN and logging is at its most detailed level
- **THEN** the log names the bank code and the return code number, and holds neither the login name nor the PIN nor the bank's message text
