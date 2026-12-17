# Proposal

## Why

Until now bookings reach restgeld only through files the user exports by hand from online banking.
The FinTS product registration for "Restgeld" arrived on 2026-12-14, so the app may now fetch
bookings from German banks itself, directly from the bank and without any service in between.

## What Changes

- Bank connections: the user connects one or more banks, found by name or bank code in a
  built-in directory (a copy of the Deutsche Kreditwirtschaft's list), with the online banking
  login name and PIN. Server addresses come from that directory only.
- Fetching: "Fetch now" on a connection, "Fetch all" for several, and an optional fetch at start
  (setting, off by default). Bookings are fetched as CAMT where the bank offers it and go through
  the existing statement import, so a booking that also arrives by export file is stored once.
  Banks without CAMT are fetched as MT940; such an account is filled either from the bank or from
  export files, never both.
- Approval (TAN) as the bank demands it: approval in the banking app, a typed TAN, a picture to
  scan (photoTAN, QR) and the flicker code.
- The PIN can be remembered only in a password-encrypted database; otherwise the tick box is
  visible but disabled and says why.
- The FinTS product registration number is compiled into release builds from a GitHub secret and
  never committed. It exists at compile time only: a build without it compiles and runs, says so
  in the UI and has no bank sync; there is no way to enter a number at run time. The maintainer's
  local builds read it from a git-ignored file.
- **BREAKING** for Nix users: the flake's default package becomes the official release binary
  (with bank sync, nothing to compile), for x86_64 Linux only; the flake no longer builds the app
  from source. The release workflow pins each new release for the flake with a commit on `main`.
- A developer tool that checks, outside the app, whether a bank accepts the registration number
  and whether the FinTS library gets through a login and a fetch at that bank. It prints counts
  and return codes only.
- The "soon" FinTS card on the "Accounts" screen is replaced by the bank connections.
- New dependencies: `fints-client` (FinTS protocol), `ureq` with rustls (HTTPS), `rpassword` (dev
  only, hidden PIN prompt of the check tool).

## Capabilities

### New Capabilities

- `bank-connection`: the FinTS product registration, connecting and disconnecting banks, login
  name and PIN, approval (TAN) methods, which accounts of a bank are used, and that the app talks
  only to the bank.
- `bank-sync`: fetching booked transactions and balances from connected banks into the existing
  import, when a fetch runs, how far back it reaches, what the user sees while and after it runs,
  and what happens when it fails.

### Modified Capabilities

- `accounts`: the "Accounts" screen shows the bank connections instead of a disabled FinTS card
  marked "soon".
- `build-and-release`: release builds carry the FinTS product registration number and a tagged
  release without it fails; other builds work without it; the flake's default package is the
  release binary, pinned after each release.
- `app-shell`: the security changes wait while a fetch or import runs.
- `recurrence-detection`: long histories, as a first fetch brings them, are judged by their last
  12 months when the whole history is no series.

## Impact

- New crate `crates/restgeld-fints` (GPUI-free): product number, bank search, HTTPS transport, the adapter around `fints-client`, extraction of the CAMT
  documents, the MT940 mapping, the check tool as an example.
- `crates/restgeld-store`: migration `002` (bank connections, their accounts, the fetch format
  of an account), stored session data and optional PIN; no change to migration `001`.
- `crates/restgeld`: connection cards, connect and approval dialogs, flicker and picture display,
  the setting "Fetch at start", both locale files, fetch orchestration next to the file import.
- `.github/workflows/release.yml`: the secret `FINTS_PRODUCT_ID` reaches both build steps; a tag
  without it fails.
- `flake.nix` (without `crane`), `packaging/nix/release.json`, `packaging/nix/pin.sh`,
  `.github/workflows/release.yml` (job `pin-nix`).
- README, README.de, CHANGELOG, NOTICES (new MIT notices, Mozilla's root CA list, the bank
  directory inside the library), AGENTS.md (privacy principle: FinTS is no longer "planned"; where the
  number lives; the release routine).
- The app opens network connections for the first time: only to the FinTS server of a connected
  bank, only over HTTPS.
