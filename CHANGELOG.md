# Changelog

All notable changes to restgeld. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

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
