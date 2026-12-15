# build-and-release Specification

## Purpose

How restgeld is built, checked and shipped, so that contributors on NixOS and other Linux
systems get the same build and users get a ready-to-run AppImage or Windows zip.

## Requirements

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
Pushing a plain version tag `x.y.z` (no `v`) SHALL build an x86_64 AppImage and attach it to a GitHub release for that tag; other tags SHALL build nothing. A tag that differs from the workspace version in `Cargo.toml` SHALL fail the build with a message naming both. The AppImage SHALL start on a current mainstream Linux desktop that has a Vulkan driver, without installing anything else.

#### Scenario: Tag a release
- **WHEN** the maintainer pushes tag 0.1.0 and `Cargo.toml` has version 0.1.0
- **THEN** a GitHub release 0.1.0 exists with a file named restgeld-0.1.0-x86_64.AppImage

#### Scenario: Current Mesa under Wayland
- **WHEN** a user starts the AppImage in a Wayland session on Ubuntu 26.04 with Mesa's Vulkan driver
- **THEN** the window opens and draws

#### Scenario: Tag without version bump
- **WHEN** the maintainer pushes tag 0.2.0 while `Cargo.toml` still has 0.1.0
- **THEN** the release build fails, saying the tag is 0.2.0 but `Cargo.toml` has 0.1.0, and no release is created

### Requirement: Windows release
The same tag SHALL build `restgeld.exe` for x86_64 Windows 10 and 11 and attach it, with the license and notices files, as `restgeld-x.y.z-x86_64-windows.zip` to the same release. The release SHALL be created only after the AppImage and the Windows build both succeeded. The exe SHALL open no console window, SHALL show the restgeld icon and SHALL need nothing installed besides Windows.

#### Scenario: Both files in the release
- **WHEN** the maintainer pushes tag 0.1.0 and `Cargo.toml` has version 0.1.0
- **THEN** release 0.1.0 has restgeld-0.1.0-x86_64.AppImage and restgeld-0.1.0-x86_64-windows.zip

#### Scenario: Windows build fails
- **WHEN** the Windows build of a tagged version fails
- **THEN** no release is created, also not one with the AppImage alone

### Requirement: Test build
Starting the release workflow by hand SHALL build the AppImage and the Windows zip as files that can be downloaded from that run, without a tag and without publishing anything, so both can be tried before a release.

#### Scenario: Try before tagging
- **WHEN** the maintainer starts the release workflow by hand on main with version 0.1.0 in `Cargo.toml`
- **THEN** the run offers restgeld-0.1.0-x86_64.AppImage and restgeld-0.1.0-x86_64-windows.zip for download and no release or tag exists afterwards

### Requirement: Release script
`packaging/release.sh` SHALL make a release in one step: from `patch`, `minor` or `major` (bumping the latest `x.y.z` tag) or an explicit `x.y.z` it SHALL set the workspace version in `Cargo.toml` and `Cargo.lock`, date the top CHANGELOG section, commit "Release x.y.z", tag `x.y.z` and push main and the tag together after a short countdown. It SHALL refuse a dirty tree, another branch, an outdated main, an existing or older version and an empty CHANGELOG section.

#### Scenario: Patch release
- **WHEN** the latest tag is 0.1.0, the CHANGELOG starts with a filled "## [Unreleased]" and the maintainer runs `packaging/release.sh patch`
- **THEN** `Cargo.toml` and `Cargo.lock` say 0.1.1, the CHANGELOG has "## [0.1.1] - <today>" under a new empty "## [Unreleased]", and commit "Release 0.1.1" and tag 0.1.1 are pushed

#### Scenario: First release
- **WHEN** no tag exists yet and the maintainer runs `packaging/release.sh patch`
- **THEN** nothing changes and the script asks for the version, e.g. `packaging/release.sh 0.1.0`

### Requirement: License and notices
The project SHALL be licensed GPL-3.0-or-later, stated in a LICENSE file and in every crate manifest. Third-party material that is bundled or derived, such as the Catppuccin palettes (MIT) and bundled fonts (OFL), SHALL be credited with its license text in a notices file that ships with the app.

#### Scenario: Notices shipped
- **WHEN** a user opens the AppImage contents or unpacks the Windows zip
- **THEN** the notices file with the Catppuccin MIT license text is present
