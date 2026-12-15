# Proposal

## Why

restgeld starts from an empty folder. Before any feature can land we need a Rust workspace whose
domain code is testable without a GUI, a GPUI application shell that already looks and moves like
the approved mockup (`mockups/ui-v2.html`), and a build that works on NixOS and ships an AppImage.
GPUI is in transition (the last crates.io release is frozen since October 2025, Zed is moving it to
its own repository), so the shell also has to prove early that GPUI delivers the snappy feel the
project is built around.

## What Changes

- Cargo workspace with GUI-free domain crates and one GPUI application crate.
- A short, throwaway GPUI feel spike (rail, card fly-out, band chart) as a go/no-go gate before the
  shell is built for real.
- Application shell: left rail with large icon tabs, six screens (placeholders until later changes
  fill them), instant tab switching, badge slot on "Detected".
- Appearance: six themes (restgeld light/dark, Catppuccin Latte/Frappé/Macchiato/Mocha), German and
  English UI, window decorations that follow the desktop with a manual override.
- Local data folder with a first-run notice that data is stored unencrypted, and a settings file.
- Nix flake (dev shell, package, app), GitHub Actions CI (fmt, clippy, tests, Windows build check)
  and a tagged release that publishes an x86_64 AppImage and a Windows zip with `restgeld.exe`.
- GPL-3.0-or-later license, third-party notices (Catppuccin palettes MIT, bundled font OFL).

## Capabilities

### New Capabilities

- `app-shell`: window, navigation rail, screen switching, themes, language, window decorations,
  first-run notice, settings persistence and data location.
- `build-and-release`: how restgeld is built, checked and shipped (Nix flake, CI, AppImage, license).

### Modified Capabilities

None (greenfield).

## Impact

- New repository layout: `crates/restgeld-core`, `crates/restgeld-store`, `crates/restgeld-camt`
  (empty until `add-camt-import`), `crates/restgeld` (GPUI app), `flake.nix`, `.github/workflows/`.
- External dependencies: GPUI 0.3 (crates.io, pinned), rusqlite (bundled SQLite),
  rust-i18n, directories, serde/toml.
- Later changes (`add-camt-import`, `add-recurrence-detection`, `add-balance-forecast`) fill the
  placeholder screens.
