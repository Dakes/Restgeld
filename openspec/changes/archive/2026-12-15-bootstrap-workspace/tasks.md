# Tasks

## 1. GPUI feel spike (go/no-go, throwaway)

- [x] 1.1 Build `spikes/gpui-feel/` with a rail of large icon tabs that switch instantly; verify by running it and seeing the highlight jump without sliding
- [x] 1.2 Add one wide card with square ✗/✓ buttons that flies out right on ✓ and left on ✗ in about 200 ms, then closes the gap; verify by running it
- [x] 1.3 Draw a band chart (past line, expected line, shaded band, dashed buffer line, hover tooltip) from synthetic data with GPUI paths; verify by running it
- [x] 1.4 Capture screenshots/screen recording (Xvfb + lavapipe in Docker if no display) and hand the spike to the user to run on niri; record the go/no-go decision in this file before starting group 2
  - Decision: go. The owner has used the GPUI app on niri for a long time and everything works (2026-12-13).

## 2. Workspace and dependencies

- [x] 2.1 Create the Cargo workspace with `restgeld-core`, `restgeld-camt`, `restgeld-store`, `restgeld`; pin `gpui`/`gpui_platform` 0.3 from crates.io in the workspace manifest; verify `cargo build --workspace` succeeds
- [x] 2.2 Add `rust-toolchain.toml`, `rustfmt.toml`, workspace clippy lints, LICENSE (GPL-3.0-or-later) and license fields in every crate; verify `cargo fmt --check` and `cargo clippy --workspace -- -D warnings` pass
- [x] 2.3 Add `restgeld-core::Money` (integer cents) with parsing from decimal strings and arithmetic; verify unit tests for rounding-free parsing, negative values and overflow checks

## 3. Nix flake

- [x] 3.1 Write `flake.nix` with rust-overlay toolchain, crane package, dev shell with GPUI build and runtime libraries; verify `nix flake check` and `nix develop -c cargo build` succeed
  - The owner develops in the dev shell all along; `nix flake check` passes on the owner's machine (2026-12-13).
- [x] 3.2 Expose `packages.default` and `apps.default` with the runtime library path wrapped; verify `nix build` produces `result/bin/restgeld` and `nix run` opens the window on the user's machine
  - Verified by the owner (2026-12-13), after the source filter got the SQL migrations. The package also installs the desktop entry and the icon; a launcher or bar shows them once the package is installed (not with `nix run`).

## 4. Storage foundation

- [x] 4.1 Implement `restgeld-store` open/migrate with WAL mode, embedded migrations and a `meta` table; verify tests that a fresh database migrates and a second open is a no-op
- [x] 4.2 Resolve the data directory from `--data-dir`, `RESTGELD_DATA_DIR`, then platform default; verify unit tests for precedence

## 5. Settings, i18n, formatting

- [x] 5.1 Implement the settings struct with TOML load/save (atomic write, defaults on missing or corrupt file); verify tests for round trip and corrupt-file fallback
- [x] 5.2 Add rust-i18n with `de.yml` and `en.yml`, initial language from the system locale; verify a test that both catalogues have identical key sets and a test for locale detection
- [x] 5.3 Implement amount and date formatting for German and English (typographic minus, separators); verify tests with the examples from the app-shell spec

## 6. Theme and motion

- [x] 6.1 Define `Theme` tokens and the six themes from the mockup and the Catppuccin palette; verify a test that every theme sets every token and a test for the derived soft colours
- [x] 6.2 Read dark/light and reduced-motion preferences from the XDG portal with safe fallback; verify by unit-testing the fallback path and checking manually on niri
  - Done as: the first theme follows the desktop's light or dark appearance (GPUI's window appearance, read from the XDG portal; unit-tested); reduced motion follows GNOME's `enable-animations` switch, as the portal has no key for it (design D8), and the reduced paths are GPUI-tested. The owner confirmed the themes and needs nothing more for reduced motion, as the app has little motion (2026-12-13).
- [x] 6.3 Add the `motion` module with the allowed durations and easings; verify clippy-level grep test that no view uses a literal duration (test scans `crates/restgeld/src` for `Duration::from_millis` outside `motion.rs`)

## 7. Application shell

- [x] 7.1 Implement the window with the rail, six placeholder screens, instant switching and Ctrl+1..6; verify GPUI `TestAppContext` tests for tab order, active state and keyboard switching
- [x] 7.2 Implement the review badge bound to a count provider (zero until detection exists); verify a GPUI test that the badge hides at zero and shows the number otherwise
- [x] 7.3 Implement the settings screen sections Appearance (language, theme swatches, Title bar) with immediate persistence; verify GPUI tests that changing theme and language updates the window and the settings file
- [x] 7.4 Implement window decorations (Automatic/Show/Hide) with our own title bar widget; verify manually on niri (no bar in Automatic) and with the setting Show on niri (bar with working buttons), and note GNOME as untested if unavailable
  - Verified by the owner on niri (2026-12-13); GNOME untested.
- [x] 7.5 (superseded by 9.3) Implement the first-run storage notice (modal, path shown, stored per data dir); verify GPUI tests for first and second start with a temporary data dir
- [x] 7.6 Bundle Instrument Sans and the notices file (Catppuccin MIT, font OFL); verify the app renders with the bundled font and the notices file is installed by the Nix package
  - The font is compiled into the binary (every screenshot shows it); the Nix package installs `NOTICES.md`, `LICENSE` and the font's OFL under `share/doc/restgeld`, the AppImage carries them too.

## 9. Database encryption (added at the user's request)

- [x] 9.1 Switch rusqlite to SQLCipher (vendored OpenSSL), add `Store::probe` and `Store::open` with an optional passphrase, `change_passphrase`, `encrypt`, `decrypt` via `sqlcipher_export`, and `reset` deleting database and settings; verify store tests: probe states, wrong key fails, rekey keeps data, encrypt/decrypt round trip keeps data, an encrypted file is not readable as plain SQLite, reset removes the files
- [x] 9.2 Add a masked password input widget (typing, backspace, paste, Enter); verify GPUI tests typing into it and submitting with Enter
- [x] 9.3 Replace the first-run notice by the setup screen (encrypt with password twice, min. 8 characters, or without password) and add the unlock screen with "Wrong password" and the forgotten-password reset with confirmation; verify GPUI tests for each app-shell scenario (first start, passwords differ, without password, wrong/correct password, reset, cancel)
- [x] 9.4 Add the settings section "Security" (change password, turn encryption off, encrypt later); verify GPUI/store tests for change password and encrypt later
- [x] 9.5 Add `perl` to the flake's build inputs and the CI/AppImage dependency lists; verify the workspace builds with SQLCipher in the sandbox and the flake still evaluates

## 8. CI and release

- [x] 8.1 Add `ci.yml` (fmt, clippy, test on Linux with GPUI system libs, Windows `cargo check`) with SHA-pinned actions; verify a pushed branch runs green
  - Green on GitHub for the pushes to main (2026-12-13), as reported by the owner.
- [x] 8.2 Add `release.yml` that builds the AppImage on ubuntu-22.04 with linuxdeploy and publishes it on a plain version tag `x.y.z` (no `v`) that equals the version in `Cargo.toml`; verify with the first release (`packaging/release.sh 0.1.0`) that the release carries `restgeld-0.1.0-x86_64.AppImage` and it starts on the user's machine
  - Checked before the first push (2026-12-13): the workflow's steps in an ubuntu:22.04 container built `restgeld-0.0.1-test-x86_64.AppImage` (16.8 MB, release build 3.5 min on 32 cores), which starts on Debian 13 with Mesa's Vulkan; it needs `fusermount`, not `libfuse2`. Still to do: the test tag on GitHub and a start on the owner's machine.
  - The first manual run's AppImage failed on the owner's NixOS (niri, Mesa 26): the bundled libwayland-client 1.20 hid the host's, and the Vulkan driver failed with "undefined symbol: wl_fixes_interface". Reproduced in ubuntu:26.04 (Mesa 26.2, weston on Xvfb, lavapipe); without the bundled libwayland the window opens and draws. The build script no longer bundles it and fails if it gets bundled.
  - The AppImage of the next manual run (with that fix) starts on the owner's NixOS (2026-12-13). Still to do: release 0.1.0 with `packaging/release.sh 0.1.0` and check that it carries both files.
  - Release 0.1.0 (2026-12-13) carries `restgeld-0.1.0-x86_64.AppImage` and `restgeld-0.1.0-x86_64-windows.zip`, as confirmed by the owner on 2026-12-15.
- [x] 8.3 Write README (what restgeld is, build with Nix, AppImage needs Vulkan, where the data is stored and that it can be encrypted, license); verify the documented commands run as written
  - Includes installing on NixOS (flake input, Home Manager, `nix profile`). The apt list and `cargo build --release -p restgeld` were run as written in an ubuntu:22.04 container; `nix run github:Dakes/Restgeld` can only run after the first push.
- [x] 8.4 Add `packaging/release.sh` (added at the owner's request: plain `x.y.z` tags that also set the Rust version) and the tag/version check in `release.yml`; verify in a scratch clone with a local origin: refusals (no tag yet for `patch`, `v0.1.0`, dirty tree, empty CHANGELOG section, existing or older version), `release.sh 0.1.0` and then `patch` give the right `Cargo.toml`, `Cargo.lock`, CHANGELOG, commit, tag and push; the check passes 0.1.1 against 0.1.1 and fails 0.2.0

- [x] 8.5 Add the Windows build (added at the owner's request, design D13): icon resource and 8 MiB main stack in `crates/restgeld/build.rs`, no console window in release builds, static C runtime in `.cargo/config.toml`, a `windows` job and a publish job that needs both builds in `release.yml`, and the manual test run; verify the Linux checks and the flake source still pass, then a manual run on GitHub offers both files and a tester starts the zip on Windows (window, icon, no console, demo data, import, encryption)
  - First manual run (2026-12-13): the zip's exe has the GUI subsystem, 8 MiB stack reserve, icon group 1 and GPUI's manifest, and imports no Visual C++ runtime DLL. Under Wine 10 it creates the database and a Direct3D 11 device, then opening the window fails: Wine lacks Direct Manipulation (and `icuuc.dll`, present since Windows 10 1903; only `u_strlen` is imported). Wine cannot go further; the Windows test is still open.
  - Found on the way: a window that cannot open left restgeld running invisibly; it now prints the reason and exits with code 1 (app-shell: Window cannot open), checked without and with a Vulkan driver.
  - A tester ran the first manual run's zip on real Windows (2026-12-13): it works, as reported by the owner.

## Workflow follow-up

- Archive the change after the user has reviewed the shell on their machine.
