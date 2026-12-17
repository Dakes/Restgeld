# Design

## Context

See proposal.md for the motivation. What shapes the approach:

- The registration e-mail (kept in the git-ignored `data/fints/README.md`) forbids the number in
  public source code and allows it in official builds when it is not openly visible there.
- The maintainer's decisions of 2026-12-15: the number exists only at compile time, never as a
  runtime setting; whoever does not use an official binary builds with an own number or lives
  without bank sync. NixOS users must get bank sync in a simple, general way; a prebuilt binary
  from the GitHub release is fine. MT940 is supported; for an account fetched as MT940, fetching
  and export files exclude each other. Server addresses come from the bank directory only.
- FinTS 3.0 PIN/TAN is a dialog of base64 messages over HTTPS POST. A bank checks the product
  number in the first message and answers `9078` when it does not know it. Measured on
  2026-12-14 with an anonymous dialog and an invented control number: Atruvia (GLS) and DKB check
  it even anonymously and still answered 9078 for our number; savings banks, Deutsche Bank,
  Postbank, comdirect and Bank-Verlag accept any number anonymously.
- `check_bank 43060967` on 2026-12-15 (task 2.6, through our own transport): "not registered
  (9078)" for our number and for the invented one, so GLS does not know our number yet. On
  2026-12-17 GLS accepts it: return codes 3060 0100 3050 0020 and a dialog for our number, 9050
  9800 9078 and none for the invented one. Its anonymous bank parameters offer CAMT, kept 740
  days, and name no MT940.
- Measured on 2026-12-15 from the bank parameters of nine servers that answer anonymously: seven
  offer CAMT, Bank-Verlag and Consorsbank only MT940; banks keep between 90 and 805 days of
  bookings, one states no limit.
- The maintainer can test live only against GLS (Atruvia, approval in the banking app).
- The app has no network code and no HTTP or TLS client so far. GPUI brings no async runtime we
  could hand to a library; heavy work runs through `cx.background_spawn`.
- The file import (`restgeld-camt`, `ImportSession::import_inputs`, the fingerprint in
  `restgeld-store`) is the one place where bookings are parsed, deduplicated and stored.
- `fints-client` 0.3.0 was read for this design (source of the facts in D2, D3, D5, D11) and
  reviewed for security (D2).

## Goals / Non-Goals

**Goals:**

- One parser and one import for export files and CAMT fetched from the bank, so a booking is the
  same row whichever way it arrives.
- Read-only and bank-only as properties that are enforced at one choke point and tested, not as
  promises about which functions we happen to call.
- As many banks and approval methods as the protocol allows, also the ones we cannot test live.
- Any number of bank connections from the first version.
- The PIN can only ever go to an address from the Deutsche Kreditwirtschaft's list.
- A way to tell "the bank does not know our number yet" from "our code is wrong" without the app.

**Non-Goals:**

- Matching an MT940 booking with the same booking from a CAMT file (hence the exclusion rule).
- Payments, standing orders, securities accounts, chip cards and key files.
- Periodic fetching while the app runs, and fetching in the background without the window.
- A system keyring for the PIN.
- Proxy support, and trusting certificate authorities added to the operating system.
- A product number entered at run time, and a server address typed by hand.

## Decisions

### D1 A new crate `restgeld-fints`, free of GPUI

`crates/restgeld-fints` holds everything that speaks FinTS: the product number, the bank
directory, the HTTPS transport, the adapter around the library, the wire reader (D3, D4), the
flicker frames (D10) and the check tool (D13). It returns raw CAMT documents, mapped MT940
bookings and plain result types; it depends neither on GPUI nor on the store. The app crate
orchestrates (D5) and feeds the results into the import. This is the `restgeld-fints` crate the
bootstrap design announced.

The app talks to it through a small trait (`Bank`: connect, list accounts, fetch one account,
answer an approval, end). The real implementation wraps the library; a scripted one serves the
tests and `--demo` (D12). The trait is also the seam at which the library could be replaced by
an own implementation without touching the app. Alternative "call the library from the app
crate" rejected: the UI tests could then only run against a real bank.

### D2 `fints-client` 0.3.0, pinned exactly, default features off

`fints-client = { version = "=0.3.0", default-features = false }` (MIT). Reason: FinTS dialogs,
bank and user parameters, approval methods 5 to 7 including app approval, paging, MT940 with its
`:86:` variants and return codes are details that must be right at many banks; the library has
them with about 15,000 lines of tests and a typed return-code API (`Kind::ProductNotRegistered`
for 9078, `Credentials::PinWrong`, `Credentials::Locked`), and fixes found at real banks.

Size: about 22,600 lines of code without tests and comments. Roughly half serves what we never
call (transfers, payee check, standing orders, securities, pain formats, tracing and masking of
recordings); it is compiled in but unreachable through the functions we use, and D4 blocks it at
the wire in any case. An own read-only client would be about 4,000 to 5,000 lines plus tests.

Without its `http` feature the library needs no tokio and no reqwest; we supply the `Transport`.
It adds `fints-client-derive`, `hmac-sha256`, `rust_decimal` and `rand` to the lock; `jiff`,
`quick-xml`, `encoding_rs`, `serde_json`, `thiserror` and `tracing` are there already through
GPUI.

What was checked on 2026-12-15: the published crate equals the public repository at the commit
it names (`src/`, `build.rs`, manifest; the bank list differs only in line endings); its bank
list has the same server address as the Deutsche Kreditwirtschaft's list of 2026-10-12 for all
1,714 bank codes they share, and no host the official list lacks; a review of its source found
no way for data to leave except to the caller's bank address, and six weaknesses that this
design works around or accepts (listed under Risks).

Its weak points, and what we do about them: one month old, one maintainer, twelve commits,
tested live only with DKB, comdirect and Consorsbank, not with Atruvia. So the version is pinned
exactly; every bump is its own commit and needs a review of the code changes first (the diff of
`fints-client` and `fints-client-derive` between the two versions, plus the checks above), which
AGENTS.md makes a rule (maintainer's decision of 2026-12-15); and
task 2.10 is a live check against GLS as soon as the bank knows our number. The other work does
not wait for it (maintainer's decision of 2026-12-15); if the library cannot get through at GLS
in a way we cannot fix around it, the adapter behind the `Bank` trait is replaced by an own
read-only implementation and the rest stays.

Alternatives: an own implementation now (rejected for the first version: the bank details the
library already learned would be ours to rediscover through users' failed fetches, and only GLS
is testable; kept open through D1); `fints-rs` (rejected: needs tokio with all features, no
CAMT).

### D3 CAMT is read from the wire and parsed by us; MT940 comes from the library

The library parses CAMT into its own `Transaction` and does not hand out the XML. Using its
structs for CAMT would mean a second parser with different choices (one transaction per batch
entry, its own text joining), so a booking fetched from the bank and the same booking from an
export file would get different fingerprints and be stored twice.

Our `Transport` sees every answer's bytes before the library does. A small wire reader in
`restgeld-fints` splits a message into segments (honouring `?` escapes and `@len@` binary blocks),
unwraps the `HNVSD` container and takes from each `HICAZ` segment the booked documents (data
element 3, one or more binaries) and the pending document (data element 4). The adapter collects
them for the account it is fetching; the library's parsed result is used only to learn that the
job is complete and which notices it carries. Booked and pending documents both go to the
import; a pending document is passed on marked as such and the import counts all its entries as
pending, whatever status they carry.

The library reads the documents itself once the last page is in, and its reader is stricter
than ours. At GLS on 2026-12-17 it refused the documents (`FinTSError::Camt`) after all five
pages had arrived, the dialog still open. Since the documents go to our parser anyway, the
adapter then takes them from the wire as on success. Our parser still refuses a bad one, so
nothing is stored that it cannot read. The error log notes the step, and the next account
runs in the same dialog.

For an account without CAMT the adapter requests `Format::Mt940` and maps the library's booked
`Transaction`s to `restgeld_core::TransactionData` (amount through an exact conversion to cents,
`applicant_*` to counterparty, creditor ID, mandate, end-to-end ID, `purpose` to remittance, GVC
to the bank transaction code). There is no export file in MT940, so no second parser competes;
the fingerprint is computed from the mapped fields and is stable across fetches.

The library skips a statement segment its codec cannot read with only a log line, and reports a
balance segment it cannot read like "no balance", so a short result can look like success. Its
MT940 parser is not public, so we cannot parse the raw data ourselves. The adapter therefore
cross-checks every job against the wire: the number of `:61:` booking lines in the booked part
of all `HIKAZ` segments must equal the number of booked transactions the library returned, every
`HICAZ` document must parse in `restgeld-camt`, and a `HISAL` segment on the wire with no balance
from the library is an error. Any mismatch fails the account (bank-sync: Complete or failed).

An account's format is fixed at its first fetch (`accounts.fetched_as`, D7). The exclusion rule
of bank-sync is checked in two places: the file import refuses a file for an account with
`fetched_as = 'mt940'`, and the account list marks an account as unavailable when MT940 would be
its format and it holds bookings from files.

Alternative "fork the library to expose the CAMT pages" rejected: a fork to maintain. Asking
upstream for a public accessor is worth doing and would replace the wire reader's `HICAZ` part.

### D4 One choke point: our transport enforces HTTPS, the host and read-only

`BankTransport` is the only code that opens a socket. For every message it checks, before
sending:

- the URL is `https://` and is exactly the directory's address for the connection's bank code;
- every segment in the message (after unwrapping `HNVSD`) is on the allow-list `HNHBK`, `HNHBS`,
  `HNVSK`, `HNVSD`, `HNSHK`, `HNSHA`, `HKIDN`, `HKVVB`, `HKSYN`, `HKTAN`, `HKSAL`, `HKCAZ`,
  `HKKAZ`, `HKEND`, which is exactly what the functions we call can build. Anything else is
  refused with an error and never sent;
- the job's budget is not used up: at most 500 messages and 64 MiB of answers per job. The
  library's paging loop has no upper bound of its own.

This makes "Read only" and "Only the bank" testable with crafted messages, independent of what
the library or a future caller does. It also matters because the library accepts answers
leniently (a wrong message number only warns, missing references are filled in): the TLS
connection to the directory's address is what makes an answer trustworthy.

HTTPS client: `ureq` 3 (blocking, MIT/Apache) with rustls, the `ring` crypto provider and
`webpki-roots`, default features off. `webpki-roots` is Mozilla's list of trusted root CAs
compiled into the app; the app has no certificate of its own, the list only decides which bank
server certificates it accepts. Reasons for compiling the list in instead of using the operating
system's trust store: the same behaviour in the AppImage, under Nix and on Windows, and a CA
that someone installed on the machine (a company's TLS inspection, malware) cannot read the PIN.
The price: such networks cannot fetch, and a CA that is distrusted is only removed with an
update. `ring` instead of `aws-lc-rs` because the latter needs NASM and cmake on the Windows
runner. rustls 0.23.49 marks its ring provider as deprecated for lacking post-quantum key
exchange; the code allows that one warning in one place. Moving to `aws-lc-rs` is a one-line
change once a manual release run has shown that it builds on the Windows runner. Redirects are off, there is no proxy, the timeout is 60 seconds per message.

### D5 Driving the library without an async runtime

The library never sleeps and never spawns; its futures only wait on the transport. With a
blocking transport every future is ready at its first poll, so `restgeld-fints` offers plain
blocking functions (one tiny `block_on`). The app runs each step (open, poll, submit TAN, fetch
one account, end) in `cx.background_spawn`, as the import does, and keeps the session between
steps in the fetch state. Waiting between two approval polls uses GPUI's executor timer in the
app, so no thread sleeps.

The library's dialog futures are not cancel-safe. A step therefore always runs to its end (at
most the 60 second timeout); "Cancel" takes effect between steps, then the adapter cancels the
pending job and ends the dialog (bank-sync: Progress and cancel, Dialogs are ended).

### D6 The product number: compile time only, obfuscated, never committed

`crates/restgeld-fints/build.rs` looks for the number in `RESTGELD_FINTS_PRODUCT_ID`, then in
`<workspace>/data/fints/product-registration.txt`; an empty variable counts as unset (GitHub
expands a missing secret to an empty string). It validates 1 to 25 ASCII letters and digits,
fails the build on a malformed value without printing it, and writes the bytes XORed with a fixed
pad into `$OUT_DIR`. Where the variable is set (the release workflow), it prints one `cargo::warning`
saying only "embedded" or "not embedded"; local builds stay quiet. It declares
`rerun-if-env-changed`, and `rerun-if-changed` for the file or, while the file is missing, for
the deepest of its folders that exists: Cargo reruns a script on every build when a watched path
is missing.

The XOR is obfuscation, not protection: the program must be able to decode the number and sends
it to the bank in every dialog, so anyone can read it on their own machine. It meets the rule
"not openly visible" and keeps scrapers and `strings` away. A second secret as key was considered
and rejected: the key would sit in the same binary.

At run time a `ProductNumber` type with a redacting `Debug` wraps the value; it is turned into
the library's `ProductId` (whose `Debug` prints it) only at the call that needs it. There is no
other source: no setting, no database key, no command-line option, no runtime variable.

`release.yml`: the two build steps get `RESTGELD_FINTS_PRODUCT_ID: ${{ secrets.FINTS_PRODUCT_ID }}`
as step-level `env`, so other actions in the job do not see it. The `version` job fails on a tag
when the secret is empty. `ci.yml` stays without it, which tests the build without a number on
every push.

### D7 Storage: migration 002, nothing in 001 changes

```sql
CREATE TABLE bank_connections (
    id INTEGER PRIMARY KEY,
    blz TEXT NOT NULL,
    bank_name TEXT NOT NULL,   -- as connected, for a bank that later leaves the directory
    login_name TEXT NOT NULL,
    pin TEXT,                  -- only ever set in an encrypted database
    session TEXT,              -- the library's session state as JSON, NULL when none
    last_fetch_at TEXT,
    last_fetch_outcome TEXT,
    UNIQUE (blz, login_name)
) STRICT;

CREATE TABLE bank_connection_accounts (
    connection_id INTEGER NOT NULL REFERENCES bank_connections(id) ON DELETE CASCADE,
    identifier TEXT NOT NULL,
    product_name TEXT,
    selected INTEGER NOT NULL DEFAULT 0,
    last_fetch_at TEXT,
    UNIQUE (connection_id, identifier)
) STRICT;

ALTER TABLE accounts ADD COLUMN fetched_as TEXT CHECK (fetched_as IN ('camt', 'mt940'));
```

`fetched_as` sits on the account, not on the connection, so the exclusion rule survives removing
the connection. Bank accounts are tied to restgeld accounts only through the identifier (IBAN),
as files are. There is no address column: the address always comes from the directory.

The PIN rule lives in the store: setting a PIN on an unencrypted database is an error, and
turning encryption off deletes all PINs in the same step as the re-encryption. The session JSON
has no migration in the library; a session that fails to parse is set to NULL and built again at
the next fetch. The session holds the login name, the system ID and the bank's account list with
holder names, so it is bank data like the rest of the database and is never logged or printed.
A bank can assign a new login name in an answer (return code 3072); the adapter then updates
`login_name` to the one in the session, and the card shows the new one.

`bank_connection_accounts.format` (`camt`, `mt940` or NULL for neither) holds the format the
bank offered in its last dialog. The connection's card needs it to grey out an account that
cannot be fetched without asking the bank. It came as a migration `003` of its own and was folded
into `002` on 2026-12-17 (one migration per branch, AGENTS.md); development databases that ran
both are recreated.

`002_bank_connections.down.sql` undoes `002`: it drops both tables and `accounts.fetched_as`, so
bookings stay and bank connections, PINs and sessions go. `Store::revert` runs downs on a
database without upgrading it first, after copying it to `restgeld.sqlite.v<from>`, and refuses a
target at or above the current version and a database newer than the build. The developer tool
`revert_db` (restgeld-store example) calls it: before a branch changes its migration, and to
open a database with an older release (0.1.0 after `revert_db <dir> 1`).

Settings file: `fetch_at_start` (bool, default false) and the table `[flicker]` with `width`
(logical pixels of the five bars, default 300) and `speed` (frames a second, default 16), each
read leniently with its default. No key is renamed.

### D8 Fetch pipeline

Per connection: open the dialog (D5), then per ticked account: request the account's format for
the period (first fetch: from the bank's storage period, which the library clamps to; later: 14
days before `last_fetch_at`), collect the result (D3), hand it to the import as one statement,
then the balance (D9). Then end the dialog.

"One statement" needs a change in the store: today several report pages inside one document
count together for duplicate counting, while several documents count separately. The import gets
a path that stores one account's fetch (a list of CAMT documents, or a list of mapped MT940
bookings) in a single database transaction with one ordinal count across it (bank-sync: No
duplicates across fetch and file, Atomic per account). Each CAMT document's account is checked
against the requested one. The `imports` row of a fetch has `file_name` `fints` and the SHA-256
over what was fetched; the account card shows "fetched from the bank" for it. "Holds bookings
from export files" means: has an `imports` row with another `file_name`.

An unknown identifier opens the existing new-account dialog; the fetch of that account waits for
it like a file does. For MT940 the dialog's name is prefilled from the bank's product name.

As built (2026-12-15):

- The dialog with the bank ends before anything is stored: all ticked accounts are fetched
  first, then the session is kept, then the accounts go through the import queue one statement
  each. A new-account question therefore never keeps a bank dialog open.
- One fetch runs at a time across all connections. "Fetch now" on another card while one runs
  queues it; "Fetch all" queues every listed connection. A queued connection without a
  remembered PIN asks for it when its turn comes, a "Fetch now" click asks at once.
- Connecting ends with the account list while the bank's dialog stays open; "Fetch now" there
  goes on in the same dialog, so the bank does not ask for a second approval right after the
  first. "Later" or closing the dialog ends it.
- The result lines follow the order of the connection's accounts; a failed account gets a line
  with its reason.

### D9 Balance

When CAMT documents carry a booked balance, the existing balance rules apply unchanged.
Otherwise, and always for MT940, the adapter asks `HKSAL` in the same dialog and stores the
booked balance as kind `interim` with the bank's date and the fetch time as `created_at`.
`rust_decimal` amounts become cents through an exact conversion; a remainder fails the account.

### D10 Approval methods

The library reports what the bank wants per request (`Typed` with optional picture or flicker
data, or `Decoupled` with wait times, poll limit and whether automatic polling is allowed). The
adapter maps this to our own `Approval` type; the UI has one dialog with four bodies.

- App approval: wait until the bank's `not_before`, poll once, repeat; stop at the bank's poll
  limit. Where the bank forbids automatic polling, a button triggers each poll.
- Picture: shown through GPUI's image element for PNG, JPEG and GIF at integer scale.
- Flicker: `restgeld-fints` turns the bank's code into the sequence of half-byte frames (HHD 1.4:
  start sequence, low half-byte first, clock bit); the UI draws five bars and steps through the
  frames with the executor timer. This is functional motion and not bound to the motion
  constants. Implemented from the specification with its published examples as tests.
  As built: the parsing and rendering rules (length fields, BCD or ASCII, Luhn and XOR digits)
  follow hbci4java's `FlickerCode`, and its tests are ours, among them the specification's
  example and the 64 frames its renderer paints for it. HHD 1.3 codes and the three-digit
  lengths of some cooperative banks are read too.
- Every exchange (open, poll, TAN, fetch, balance) is one background step; an app approval is
  polled first after the bank's wait, then again after each wait it names, until the library
  reports its poll limit as "not in time".

The method is chosen once per connection (bank-connection: Approval method choice) with
`synchronise`, which needs no approval, then stored in the session.

### D11 Logs

The library logs through `tracing`. In the app's build GPUI's dependencies switch on tracing's
`log` feature, so without a tracing subscriber the library's records reach `env_logger`. At info
level they include return-code texts from the bank, which the library does not scrub (a test
captures such a record). The app's logger is therefore wrapped (`restgeld::logging`): it drops
every record whose target starts with `fints_client`, whatever `RUST_LOG` asks for.
`restgeld-fints` itself logs nothing so far; what it may log later is bank code, host, return
code numbers and counts. The bank's texts go to the UI, never to the log.

Every connect and fetch keeps an error log (`banking::error_log`, bank-sync: Error log). It was
added on 2026-12-17, after the first live fetch at GLS failed with only "internal error" on
screen and nothing in the terminal. It is built from kinds, counts and codes, never from a text:
- the transport notes per message only what has the shape of a segment name or a 4-digit return
  code;
- a library error becomes `BankError::Library` with the name of its kind, because its text can
  quote an amount from the bank's answer;
- accounts appear by their place in the fetch, never by IBAN or name.
After a failure the log goes to the terminal as a warning, and the card or the connect dialog
offers "Copy error log". It lives for the session only.

For development the cargo feature `debug-log` (off by default, never in a release) adds three
things to the log:
- every segment of every message, each value replaced by its shape ("Erika 1234,56" becomes
  "a+ 9+,9+"), so neither names, amounts nor lengths remain; `HKIDN`, `HNSHK`, `HNVSK`, `HNSHA`
  and `HKVVB` (login name, PIN, TAN, product number) are hidden whole;
- the outline of every CAMT document: element paths with counts and shapes, the namespace,
  currency codes and status codes;
- the library's and restgeld's parser error texts, with quoted values, capitalised words and
  long numbers shaped.

The bank's refusal texts stay out in this mode too. CI runs clippy and these privacy tests with
the feature.

The PIN the adapter hands on is held in restgeld's `Pin`, which overwrites it when dropped, and
so are the PINs taken out of the database while it is decrypted. Other copies are freed without
being overwritten: the library's `fints_client::Pin` (a plain cloned `String`, for the lifetime
of a dialog), the `String` that `Store::pin` returns, the PIN and TAN text fields, and the message
buffers of the transport. They live for seconds to minutes in the process's own memory, which
nothing else reads; overwriting all of them would need a zeroizing type in the library
(review of 2026-12-17).

### D12 Tests and the demo bank

- `restgeld-fints`: unit tests for the wire reader (escapes, binaries, `HNVSD`, booked and pending
  documents), the allow-list, the address check, the product number (validation, obfuscation
  round-trip, redacted `Debug`), the MT940 mapping, the directory and the flicker frames, all
  with invented data.
- Store: migration from a 0.1.0 database, the PIN rule, one fetch as one statement, the
  exclusion rule in both directions.
- App: the scripted `Bank` drives connect, every approval method, both formats, cancel, failures
  and results in the existing headless GPUI tests.
- `--demo` gets a "Musterbank" connection backed by the scripted bank with generated data, so
  every dialog can be seen and screenshots can be taken without a bank.
  As built: the app reaches banks only through a `BankService` in `AppEnv`: `Fints` (the
  directory and the network) in normal use, `ScriptedService` in tests and `--demo`. Tests
  without their own service get a scripted one without banks, so no test can reach a bank. The
  Musterbank answers the last 30 days of the demo checking account as CAMT generated from the
  stored bookings plus three new ones (so a fetch shows "already present" as well), a savings
  account as MT940, the card as not offered, and offers app approval, chipTAN optical and
  photoTAN; a second invented bank answers 9078. The demo opens no network connection.
- Live: only through the check tool (D13) and the maintainer's own use.

### D13 The check tool

`cargo run -p restgeld-fints --example check_bank -- <BLZ> [--login] [--days N] [--format camt|mt940]`

- Without `--login`: an anonymous dialog built by hand (four segments, no library), once with our
  number and once with an invented one. It reports "accepted", "not registered (9078)" or "this
  bank does not tell without a login", and the formats and storage period the bank states. This
  answers whether the number is active without any credentials and without the library.
- With `--login`: asks login name and PIN with hidden input (`rpassword`, dev-dependency), then
  drives the library directly through our transport: synchronise, open, approval, the account
  list, a fetch of the last N days per account in the bank's format or the forced one, the
  balance, end. It prints one line per message with segment names and return code numbers, and
  per account only counts: documents or bookings, booked and pending, whether a balance was
  present, which formats the bank offers. No names, identifiers, amounts or texts, as for
  `check_import`. Forcing `mt940` at GLS is how the MT940 path gets a live test.

The Python probe in `data/fints/` stays as it is until the tool replaces it.

### D14 The bank directory is the library's

The directory is the one compiled into `fints-client` (`all_banks`, `bank_by_blz`): a copy of the
Deutsche Kreditwirtschaft's list with bank code, BIC, name and PIN/TAN address. The app lists
it by name and narrows it by name or bank code, and D4 accepts no other address. With no address typed by hand there
is no way to talk a user into sending a PIN to a foreign server.

Compared on 2026-12-15 with the official list of 2026-10-12: the library's copy is of
2026-05-20; all 1,714 bank codes they share have the same address; it lacks 2 banks that are
new since then and still lists 22 that merged away. The maintainer decided against an own copy
generated from the official list (2026-12-15): a few months of lag touch very few users, and it
saves a step at every release. If a bank is missing or its address is outdated, the fix is a
library bump or, should upstream stop updating, an own directory as a later change.

Because the list decides where a PIN goes, the review of a library bump (D2, AGENTS.md) includes
it: every address that changed or is new is compared with the official list in `data/fints/`.

### D15 Nix: the release binary by default

`packaging/nix/release.json` holds `version`, `url` and `hash` of the newest release's AppImage.
On x86_64 Linux `packages.default` fetches it with `fetchurl`, unpacks it
(`appimageTools.extract`) and patches the `restgeld` binary's interpreter and library paths with
`autoPatchelfHook`. The binary links only `libxcb`, `libxkbcommon` (with its X11 part),
`libgcc_s` and glibc; everything else GPUI loads with `dlopen`, so a wrapper puts Wayland,
Vulkan, the X11 libraries, fontconfig and freetype on `LD_LIBRARY_PATH`. Desktop file, icon,
NOTICES, LICENSE and the font licence come from the AppImage, so they always match the version.
`meta.sourceProvenance` says binary.

A flake can fetch only what it knows the hash of: a link to the latest release would either keep
a stale copy from the store or fail with a hash mismatch after the next release. A pinned file
also makes an update visible: when it names a new release, `nix flake update` gives the user a
new package. The hash of a release cannot be known in the commit that is tagged, so the flake at
a tag names the previous release. After publishing, the release workflow runs
`packaging/nix/pin.sh <x.y.z>`, which downloads the published AppImage, writes `release.json`,
and refuses a missing release and a version older than the pinned one. The workflow commits that
file alone to `main` (`contents: write`; `main` has no branch protection) and pushes, rebasing
onto `main` if it moved since the tag. Until the first release with bank sync, the pin names
0.1.0.

The flake builds nothing from source any more (decided by the maintainer on 2026-12-17: no
leftovers of the old package). A build from source has no number anyway and so no bank sync;
the dev shell stays for development, and someone with an own registration builds with cargo and
`RESTGELD_FINTS_PRODUCT_ID`, as the README describes. `crane` leaves the inputs, and so does the
source filter that every embedded file had to pass. Packages exist for x86_64 Linux only, as
the AppImage; the dev shell stays on both systems.

Verified in the sandbox on 2026-12-17: `nix flake check` evaluates; a dry run of the default
package builds four small derivations (download, extract script, extraction, package) and no
Rust; the 0.1.0 binary, patched against the nixpkgs libraries of the flake's lock, runs with no
library from outside the store; `nix store prefetch-file` gives the same hash as `pin.sh`.

Alternative `appimageTools.wrapType2` (run the AppImage in a container-like environment)
rejected: it needs user namespaces and hides the host's Vulkan drivers behind its own file
system; patching the binary reuses the wrapper that already worked for the build from source.
Alternative "a binary cache" rejected: a service to run and pay for, and users evaluating the
flake without the number would get a different derivation than the cached one.
Alternative "the hash as a flake input in `flake.lock`" rejected: still a commit after each
release, with the version only in a URL.

### D16 Detection over long histories

A first fetch brings everything the bank keeps, two years and more, where file imports often
held one. The maintainer's first live fetch showed what that does. A salary with two raises,
amounts that differ by a few euros within each level, and bonuses was no series over 24
months, but one over 18 or 12. The rule for occasional deviations wants 3/4 of all
occurrences near today's level, and the earlier level fails that.

When the whole history of a counterparty is no series, its last 12 months are judged alone by
the same rules (recurrence-detection: Long histories). The whole history still wins wherever it
is a series, so no series loses members it has today.

Alternatives rejected:
- Two complete detections, over everything and over the last year, merged. Each would give a
  series per counterparty, and the merge would have to pick one of two keys, member lists and
  decisions.
- Judging the occasional-deviations share on the last 12 occurrences only. It fixed this case,
  but in a probe with 20 random histories of an hourly wage it changed which ones happen to pass:
  it moves the boundary instead of addressing it.

Fifteen invented histories cover the rule (`detect/tests_income.rs`): ten years with yearly
raises, 13th salary and holiday pay, a pension, biweekly pay, part time, refunds, a new
employer, gaps and payday moves, a salary that stopped, and freelance invoices. A salary whose
amount varies every month (hourly wage, small job) has no rule yet: it is found only by chance.

An old level paid to the cent is an amount group of its own, and `parts::split` made such a group
the counterparty's series before the last 12 months were judged; it had ended, so the current
salary or rent was missing (review, 2026-12-17). An ended single group now gives way when the
last 12 months are a current series; with nothing current after it, it stays the counterparty's
ended series, so an ended subscription is still shown. Taking a group only while it runs was
rejected: ended subscriptions among purchases would vanish.

## Risks / Trade-offs

Findings of the source review of `fints-client` 0.3.0 (2026-12-15; all non-test code on the
read-only call path was read, dependencies were not):

- No path that sends data anywhere but the caller's bank address, no file or environment access
  outside tests, no process spawning, no `unsafe`, no obfuscated data; `build.rs` and the derive
  macro only generate code from files of the crate.
- [It logs bank texts, amounts and masked messages at info and warn level] → D11.
- [It drops unreadable statement and balance segments silently] → wire cross-check in D3.
- [Its paging loop is unbounded] → job budget in D4.
- [It accepts answers leniently] → only TLS to the directory's address vouches for an answer, D4.
- [Its session state and some `Debug` output hold personal data] → stored only in the database,
  never formatted, D7.
- [It never zeroizes the PIN] → accepted for the seconds to minutes a dialog lasts, D11.

Other risks:

- [The library fails at Atruvia] → live check 2.10; only the adapter behind the `Bank` trait
  would be rewritten, the store, the import path and the UI stay.
- [A young library with one maintainer handles the PIN] → pinned exactly, compared with its
  repository, bank list verified, source reviewed; all traffic passes D4; replaceable through D1.
- [The wire reader depends on the FinTS message layout] → FinTS 3.0 is frozen; the reader is small,
  tested, and replaced by a library accessor once upstream offers one.
- [GLS's CAMT over FinTS differs from its export, so fingerprints differ] → the first live fetch
  into a copy of a database with file imports must report 0 new for the overlapping period (task
  6.9). A difference stops the change; the exclusion rule would then apply to CAMT accounts too.
- [MT940 texts differ per bank and detection was tuned on CAMT] → the mapping keeps the
  structured fields detection relies on; `check_import` output on an MT940 fetch of GLS is
  compared with the CAMT one in aggregate before release.
- [A user with file history at an MT940-only bank must choose] → the refusal says so; deleting the
  account and fetching loses bookings older than the bank keeps.
- [Approval methods other than app approval are never tested live] → they are tested against the
  scripted bank and the HHD examples; README says which banks and methods were tried.
- [The credit card account may not be offered over FinTS] → it is then listed as unavailable and
  keeps working by file import.
- [The bank locks an access after wrong PINs] → one attempt, the remembered PIN is deleted, no
  automatic retry.
- [The number is extractable from a release] → accepted; it is not a secret towards users. The
  Deutsche Kreditwirtschaft can replace a misused number.
- [A bank changes its address between two releases] → that bank cannot be fetched until the next
  release; file import still works. Accepted in exchange for never typing an address.
- [The Nix package lags one commit behind a release] → the release workflow pins right after
  publishing; until that job ran, users get the previous release. Should `main` ever get branch
  protection, the workflow's token needs a bypass for the pin commit, or the job fails.
- [Nix users only on x86_64 Linux] → there is no AppImage for other systems; they build with
  cargo in the dev shell, without bank sync unless they have an own registration.
- [The session format changes with a library update] → sessions are rebuilt; a new approval may
  be needed once.
- [More dependencies in a privacy app] → TLS and FinTS cannot be a few lines of our own; versions
  are pinned and listed in NOTICES.

## Migration Plan

Migration `002` adds two tables and one nullable column; its hash is in `RELEASED` for 0.2.0. Settings gain keys with defaults. Nothing connects to a bank until the user connects
one, so an update changes no behaviour by itself. The flake's package changes from a build from
source to the release binary, for x86_64 Linux only; the flake builds nothing from source any
more.
Rollback: a release without the feature ignores the new settings keys; the database of a newer
version is refused by an older one as today.

## Open Questions

- Whether GLS offers the credit card account over FinTS, and whether its fetched statements carry
  balances. Both outcomes are covered (unavailable account, D9). Answered on 2026-12-17: the
  maintainer's fetch got the credit card account from GLS as CAMT, and the accounts showed their
  balances after the fetch.
