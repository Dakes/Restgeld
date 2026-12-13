# Design

## Context

Empty repository. The approved UI mockup is `mockups/ui-v2.html` (v1 kept for comparison). This
change sets up the architecture all later changes build on, so the crate layout and cross-cutting
choices below also bind `add-camt-import`, `add-recurrence-detection` and `add-balance-forecast`.

Development happens partly in an agent sandbox without a display; domain logic must therefore be
testable headless, and GUI behaviour as far as possible with GPUI's test context.

## Goals / Non-Goals

**Goals:**
- Workspace layout that keeps banking, detection and forecast logic free of GUI code.
- Prove GPUI can deliver the mockup's feel before investing in the shell.
- Reproducible build on NixOS, CI on GitHub, AppImage for everyone else.

**Non-Goals:**
- Any banking feature (import, detection, forecast): later changes.
- macOS packages. Windows gets a plain zip with `restgeld.exe` (D13; added 13 Dec 2026 at the
  owner's request), no installer and no code signing.
- Encryption of stored data (user accepted plain SQLite plus a first-run notice).

## Decisions

### D1 Crate layout
```
crates/
  restgeld-core/   domain types (Money, Account, Transaction, Series, PlannedEntry),
                   detection and forecast engines; pure Rust, no IO, no GPUI
  restgeld-camt/   CAMT.052/.053 parsing and ZIP unpacking; produces core types
  restgeld-store/  SQLite persistence (rusqlite, bundled), migrations, queries
  restgeld/        GPUI binary: views, theme, i18n, settings, wiring
```
Detection and forecast stay in `restgeld-core` (not separate crates) until they grow large; they
share the domain types and are tested together. Alternative "one crate per engine" rejected as
premature. A future `restgeld-fints` crate will produce the same core types as `restgeld-camt`.

### D2 GPUI version pinning (revised during task group 1)
Zed published GPUI as a standalone crate on 9 Dec 2026 (`gpui 0.3.0` + `gpui_platform 0.3.0`,
repository zed-industries/gpui). We depend on exactly those crates.io versions (`=0.3.x` pin in
the workspace manifest; bumps are deliberate, separate commits).

`gpui-component` (now "gpui-kit", 0.13) builds on its own GPUI fork (`gpui-pre 0.3.16`), not on
official GPUI 0.3, so the two cannot be combined. We therefore write our own small widget layer
in the app crate: button, segmented control, toggle, slider, text input (adapted from GPUI's
`examples/input.rs`), modal/side panel, toast and title bar. Lists use GPUI's built-in
`uniform_list`. This is less code than it sounds because the mockup needs few widget kinds, and it
keeps us on Zed's maintained GPUI. Alternative "use gpui-component on gpui-pre" rejected: it ties
the project to a third-party fork of the framework.

### D3 Feel spike first (go/no-go)
Task group 1 builds a throwaway binary under `spikes/gpui-feel/` (not a workspace member of the
release build) with: the rail, one card that flies out sideways on accept/reject in about 200 ms
with the gap closing after, and a band chart drawn with paths from synthetic data. The user runs it
on their niri desktop and decides. If GPUI cannot do it acceptably, we stop and revisit the
framework choice (fallback order from the brainstorm: Slint, then Tauri) before task group 2.

### D4 Theme tokens
A `Theme` struct of semantic colours mirrors the mockup's CSS variables: backdrop, paper, card,
line, ink, ink2, ink3, rail, rail_ink, rail_active, rail_pill, accent, pos, neg, warn, past, plus
derived soft variants (colour mixed with the card colour at a fixed ratio). Six constant themes are
defined in code; values for the restgeld themes are taken from the mockup, Catppuccin values from
the official palette (MIT). Views only ever read tokens, never literal colours. "restgeld Light" uses
a dark rail on a light page like the mockup.

### D5 Internationalisation
`rust-i18n` with one YAML catalogue per language under `crates/restgeld/locales/`. German is the
reference; a unit test fails when a key exists in one catalogue but not the other. Number and date
formatting go through a small `format` module (amounts from integer cents, typographic minus,
thousands separators per language) instead of a heavy ICU dependency. Alternative Fluent rejected:
heavier and we need no complex plurals beyond simple count forms that rust-i18n covers.

### D6 Settings and data
- Settings: `settings.toml` in the config dir via `directories::ProjectDirs` (Linux XDG, Windows
  AppData), loaded at start, written atomically (write temp file then rename) on every change.
  Contents now: language, theme, decorations. Later changes add their
  settings (buffer, horizon, detection mode) to the same struct. Loading is lenient: each value
  is checked on its own, and an invalid one takes its default while the others stay. When a
  value was invalid, or the file is unreadable or no TOML, it is renamed to
  `settings.toml.invalid` before anything is saved, so the next save cannot destroy what the user
  wrote, and a notice above every screen says so until dismissed.
- Failed database operations (and a failed settings save) are logged and shown as a notice above
  every screen until dismissed, so an unsaved change is not taken for a saved one; forms stay open
  on such an error. Errors shown to the user are mapped to catalogue texts (`errors.rs`), so they
  follow the UI language; log lines stay English.
- Data: `restgeld.sqlite` in the data dir, opened by `restgeld-store` with WAL mode; migrations
  embedded and run at start (rusqlite_migration). Before the first release, feature changes edited
  the single migration (`001_schema.sql`) in place. It is the schema of 0.1.0 and frozen since:
  every schema change is a new appended migration, and a test pins the SHA-256 of each released
  one so an edit fails the build.
- `--data-dir` / `RESTGELD_DATA_DIR` override the data dir (used by tests, demo data and
  development). The first-run flag is stored in the database (`meta.first_run_ack`) so that it is
  naturally per data directory.

### D7 Window decorations
Open the window requesting server-side decorations. GPUI reports the outcome
(`Decorations::Server` / `Decorations::Client`). In "Automatic", draw our own title bar
only for `Client`. "Show" requests client-side decorations and always draws it; "Hide"
requests server-side and never draws it. Resize edges for client-side mode come from GPUI's
client-decoration support. Changing the setting applies at once through GPUI's
`Window::request_decorations` (found during implementation; cheaper than planned).

### D8 Motion
A tiny `motion` module defines the only allowed durations and easings, so review can check one
place: COLLAPSE 80 ms, FAST 120 ms, FLY 170 ms, MOVE 200 ms (user-action responses, any chained
pair ≤ 250 ms) and CHART 450 ms (data displays: chart draw-in, hero count-up). Reduced motion: read the desktop's preference through
the XDG settings portal (`org.freedesktop.appearance` has no reduced-motion key yet, so fall back to
the GTK/GNOME `enable-animations` setting when available, otherwise animations stay on). Dark/light
preference for the default theme comes from the same portal (`color-scheme`).

### D9 Fonts
Bundle Instrument Sans (OFL) as the UI font so the app looks the same everywhere; tabular figures
are enabled for amounts. Fallback: system sans-serif.

### D10 Nix flake and AppImage
- Flake inputs: nixpkgs (unstable), rust-overlay (toolchain from `rust-toolchain.toml`), crane
  (handles git dependencies like GPUI without manual output hashes).
- Dev shell adds: pkg-config, clang/mold for linking speed, wayland, libxkbcommon, xorg libs
  (libX11, libxcb, libXcursor, libXi, libXrandr), vulkan-loader, fontconfig, freetype, openssl, and
  sets `LD_LIBRARY_PATH` for the runtime libraries GPUI loads with dlopen (vulkan, wayland,
  xkbcommon).
- Package: crane `buildPackage`, wrapped with the same runtime library path.
- AppImage: built in GitHub Actions on ubuntu-22.04 (older glibc for wide compatibility) with plain
  cargo, then `linuxdeploy` bundles the non-system libraries (xkbcommon); the Vulkan loader, the
  GPU driver and libwayland-client are deliberately taken from the host. The driver links the
  host's libwayland-client and may need newer symbols than Ubuntu 22.04's (Mesa 26 needs
  `wl_fixes_interface` from 1.24), so a bundled copy breaks Vulkan under Wayland; the build script
  fails if one gets bundled. Not built with Nix because Nix-built binaries reference /nix/store
  paths.

### D11 CI
`.github/workflows/ci.yml`: jobs `fmt`, `clippy` (`-D warnings`), `test` (ubuntu-latest, with the
system libs GPUI needs), `windows-check` (`cargo check --workspace` on windows-latest).
`.github/workflows/release.yml`: on a plain version tag (`0.1.0`; the owner's convention has no
`v`), check that it equals the workspace version, build the AppImage and the Windows zip in
parallel jobs, and only when both succeeded create the release from their artifacts. Started by
hand (`workflow_dispatch`), it stops after the builds, so both files can be downloaded from the
run and tried before tagging. Actions are pinned to commit SHAs. The tag is made locally by
`packaging/release.sh`, which also writes the version into `Cargo.toml` and `Cargo.lock` and dates
the CHANGELOG, so tag, binary (`--version`) and changelog always agree; CI never commits.

### D12 Database encryption (added 10 Dec 2026 at the user's request)
SQLCipher through rusqlite's `bundled-sqlcipher-vendored-openssl` feature: whole-file AES-256,
key derived by SQLCipher's PBKDF2 from the passphrase (`PRAGMA key` right after opening). Works
the same for Nix, the AppImage and Windows; the vendored OpenSSL needs `perl` at build time.
- State detection without a password: no file → setup; opening without key and reading
  `sqlite_master` fails with "file is not a database" → encrypted; otherwise plain.
- Change password: `PRAGMA rekey`. Turn encryption on/off: `ATTACH` a new file with the target
  key, `SELECT sqlcipher_export('target')`, close, atomically replace the old file (plus `-wal`,
  `-shm`). WAL is checkpointed first. Every step that can fail runs before the swap; if the swap
  itself fails, the old file is still in place and is reopened with the old key, so the app keeps
  working on the previous database instead of an empty in-memory one.
- Key derivation and the copy of the whole database take long enough to freeze the window, so
  these changes run on the background executor while the gate shows the busy screen
  ("One moment …"); the store moves to the task and back.
- Reset after a forgotten password deletes the database files and the settings file; there is
  deliberately no recovery and no stored hint.
- The passphrase lives only in memory while the app runs (no keyring yet; possible later).
- `Store` gains `open(dir, Option<&Passphrase>)` and `probe(dir) -> NoDatabase | Plain | Encrypted`.
  The app root holds a `Gate` (Setup / Locked / Ready) and creates the store only after the gate.
- Password fields use a small masked text input widget (typing, backspace, paste, Enter); the
  full text input for later screens is a separate widget.
- The first-run flag in `meta` is no longer needed: "database exists" is the flag.

### D13 Windows build (added 13 Dec 2026 at the owner's request)
- Built natively with MSVC on `windows-latest`: GPUI renders with DirectX 11 and compiles its
  shaders for release builds with `fxc.exe` from the Windows SDK, which only runs on Windows, so
  cross-compiling from Linux is not an option. The runner brings MSVC, the SDK and Strawberry Perl
  (for the vendored OpenSSL).
- `crates/restgeld/build.rs` embeds `windows/restgeld.ico` (made from `packaging/restgeld.svg`)
  as icon resource 1, where GPUI loads the window and taskbar icon from; GPUI itself already links
  its manifest (DPI awareness), so restgeld adds no manifest. The build script also gives the main
  thread 8 MiB of stack as on Linux (Windows: 1 MiB).
- Release builds use `windows_subsystem = "windows"` (no console window; `--help` then prints
  nothing), debug builds keep the console for logs.
- `.cargo/config.toml` links the C runtime statically (`+crt-static`), so no Visual C++
  redistributable is needed; the vendored OpenSSL builds its static libraries runtime-neutral
  (`/MT /Zl`).
- Shipped as `restgeld-x.y.z-x86_64-windows.zip`: `restgeld.exe`, `LICENSE`, `NOTICES.md`,
  `OFL-InstrumentSans.txt`. Data and settings go to `%APPDATA%\restgeld\data` and `\config`
  (`directories`). Unsigned, so SmartScreen warns on first start; the README says how to proceed.
- Windows always draws its own window frame: the title bar setting "Automatic" shows no restgeld
  bar there. "Show" adds restgeld's bar below Windows' own; the owner keeps the setting as it is,
  since Automatic is the default and works.

## Risks / Trade-offs

- [GPUI API churn between pins] → pin revisions, bump deliberately, keep GPUI code in the app crate
  only so domain crates never break on a bump.
- [GPUI spike fails the feel test] → decided before the shell is built (D3); cost is one task group.
- [Own widget layer costs time] → only the widget kinds the mockup needs; GPUI's input example as the base for text input.
- [AppImage needs a host Vulkan driver] → documented in README; GPUI has no software fallback on
  Linux, and every mainstream distro ships Mesa Vulkan drivers.
- [CI only compiles for Windows and never starts the exe] → the manual release run builds the zip
  for a test on a real Windows machine before a tag; the Windows build is marked less tested.
- [No reduced-motion signal on many Linux desktops] → animations are short anyway (D8).

## Migration Plan

Greenfield; nothing to migrate. Rollback = revert the change.

## Open Questions

- None left for GPUI: 0.3.0 from crates.io (see D2).
