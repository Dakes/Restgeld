# Spec Delta

## Purpose

How restgeld is built, checked and shipped, so that contributors on NixOS and other Linux
systems get the same build and users get a ready-to-run AppImage.

## ADDED Requirements

### Requirement: Nix development shell
The repository SHALL contain a flake whose default dev shell provides the Rust toolchain pinned by `rust-toolchain.toml` and every native library the GUI needs at build and run time, so that `nix develop -c cargo run` starts the app on NixOS.

#### Scenario: Run from the dev shell
- **WHEN** a NixOS user runs `nix develop -c cargo run -p restgeld` in a fresh clone
- **THEN** the app window opens

### Requirement: Nix package
The flake SHALL expose the app as `packages.default` and `apps.default`, so that `nix build` produces a runnable binary and `nix run` starts it.

#### Scenario: nix run
- **WHEN** a NixOS user runs `nix run github:<owner>/restgeld`
- **THEN** the app window opens

### Requirement: Continuous integration
Every push and pull request SHALL run on GitHub Actions: a format check, clippy with warnings as errors, and the test suite on Linux, plus a compile check of the workspace for Windows. Any failing step SHALL fail the run.

#### Scenario: Clippy warning
- **WHEN** a pull request introduces a clippy warning
- **THEN** the CI run fails

#### Scenario: Windows breakage
- **WHEN** a change uses a Linux-only API in shared code
- **THEN** the Windows compile check fails

### Requirement: AppImage release
Pushing a tag matching `v*` SHALL build an x86_64 AppImage and attach it to a GitHub release for that tag. The AppImage SHALL start on a current mainstream Linux desktop that has a Vulkan driver, without installing anything else.

#### Scenario: Tag a release
- **WHEN** the maintainer pushes tag v0.1.0
- **THEN** a GitHub release v0.1.0 exists with a file named restgeld-0.1.0-x86_64.AppImage

### Requirement: License and notices
The project SHALL be licensed GPL-3.0-or-later, stated in a LICENSE file and in every crate manifest. Third-party material that is bundled or derived, such as the Catppuccin palettes (MIT) and bundled fonts (OFL), SHALL be credited with its license text in a notices file that ships with the app.

#### Scenario: Notices shipped
- **WHEN** a user opens the AppImage contents
- **THEN** the notices file with the Catppuccin MIT license text is present
