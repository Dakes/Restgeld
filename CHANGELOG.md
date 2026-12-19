# Changelog

All notable changes to restgeld. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.1] - 2026-12-19

### Added

- A failed import offers "Report the problem on GitHub": it opens a new issue with a short
  report filled in, which holds only the kind of each error, never file names, accounts or
  amounts.
- The settings end with the version of Restgeld and a link to report a problem or an idea on
  GitHub, with the version filled in.

### Changed

- The import area and the hints say that restgeld takes CAMT exports, which some banks just call
  "XML".
- The app is called "Restgeld" in the window title, the start menu and every text of the app,
  the two own themes included. Data, settings and the launcher entry stay where they were.

### Fixed

- A ZIP without statements (for example only MT940 files) gave no result at all; now it gets a
  line that says what it held. MT940 and PDF files are recognised and named, with the advice to
  export CAMT instead.
- With long account names, the choice of the account that settles a credit card ran out of its
  card; its options now continue on the next line. Account cards fill their rows evenly, so four
  stand 2 × 2 instead of three and one stretched across the screen.

## [0.2.0] - 2026-12-18

### Added

- Bank connections over FinTS for banks in Germany: pick the bank from the list or search by
  name or bank code (any part of either, small typos forgiven), log in, pick the accounts, then
  "Fetch now" (or "Fetch all") fetches new bookings without any export. Approval in the banking
  app, typed TAN, photoTAN/QR pictures and the chipTAN flicker code; several banks and several
  logins per bank. The first fetch takes everything the bank
  keeps, later ones overlap by two weeks; nothing is stored twice, also not together with export
  files. Accounts the bank offers only as MT940 are filled from the bank only.
- The PIN can be remembered in an encrypted database; otherwise every fetch asks for it. A PIN
  the bank rejects is forgotten and never retried. Optional fetch at start; it never opens a
  dialog by itself: an approval or accounts restgeld does not know yet wait behind a notice.
  While a fetch or import runs, encryption cannot be changed.
- restgeld talks only to the bank's server from the official bank directory, only over HTTPS
  with Mozilla's root certificates compiled in, and only reads. Builds from source without a
  FinTS registration say so and keep file import.
- `--demo` has an invented "Musterbank" to try every step without a bank.
- When connecting or fetching fails, "Copy error log" puts the steps and the bank's return codes
  on the clipboard, to pass on with a bug report; the same log goes to the terminal. It holds no
  names, account numbers, amounts, texts of the bank or login data.

### Changed

- Detection over long histories, as a first fetch brings them: a salary or other series whose
  older bookings no longer fit (an earlier pay level, payday or a long gap) is found from its last
  12 months.
- Spending groups: a shop with purchases in half of the last six months is a habit now (before:
  two thirds), outside supermarkets, drugstores and fuel with one and a half purchases per such
  month on average (before: two). A group ends three of its periods (weeks or months) after its
  last purchase (before: two).
- Nix: the flake's package is the official release binary for x86_64 Linux, made to run on
  NixOS, so nothing is compiled and bank sync works. The flake no longer builds restgeld from
  source; its dev shell stays.

## [0.1.0] - 2026-12-13

The first release.

### Added

- Import of CAMT.052 and CAMT.053 bank statement exports (ZIP or XML, also by drag and drop),
  with deduplication of overlapping exports, transfer linking between own accounts and credit
  card settlements.
- Detection of recurring income and spending: fixed series and spending groups with rhythm,
  confidence, average and cautious estimates, price changes, ended series and payment processors
  such as PayPal split by merchant.
- Review screen: confirm, reject with undo, edit, merge, restore; modes "Automatic" and "Only
  after confirmation" with an optional confidence threshold.
- User series from one or several bookings ("Make recurring"): amount range, optional purpose
  text, rhythm "Auto" or chosen, amount from average, latest or highest booking.
- Planned entries: one-off, recurring and range entries, matched to the real booking when it
  arrives.
- Balance forecast for 6, 12 or 24 months with an expected line and a cautious-to-good band;
  "Free to spend" above a chosen buffer; overview with chart, facts and the next 30 days.
- Optional encryption of the database with a password (SQLCipher).
- German and English interface; six themes (restgeld Light and Dark, Catppuccin Latte, Frappé,
  Macchiato, Mocha).
- Any currency: chosen on first start or in the settings from every ISO 4217 currency
  (searchable); amounts use its symbol and decimals, nothing is converted. Thousands are grouped
  by a space, and "." and "," both mark decimals when typing, so a typed amount means the same in
  every language and currency.
- `restgeld --demo` with an invented household; `--data-dir`, `--version`.
- AppImage and Nix flake packaging, and a zip with `restgeld.exe` for Windows 10 and 11 (new and
  less tested than Linux).
