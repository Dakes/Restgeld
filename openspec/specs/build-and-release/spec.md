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
On x86_64 Linux the flake SHALL expose as `packages.default` and `apps.default` the official release binary named in the pinned file, fetched by its hash and made runnable on NixOS, so that `nix run` and an installation through the flake give the app with bank sync and without compiling. The flake SHALL NOT build the app from source; its dev shell stays the way to build it.

#### Scenario: nix run
- **WHEN** a NixOS user runs `nix run github:<owner>/restgeld`
- **THEN** the app window opens

#### Scenario: Bank sync on NixOS
- **WHEN** a NixOS user installs `packages.default` from the flake after a release with bank sync was pinned
- **THEN** nothing is compiled on their machine and "Accounts" offers "Connect a bank"

#### Scenario: New release
- **WHEN** a NixOS user updates their flake inputs after the release workflow pinned a new release
- **THEN** Nix fetches the new release and installs it in place of the old one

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

### Requirement: FinTS registration in release builds
The release workflow SHALL pass the FinTS product registration number from the repository secret `FINTS_PRODUCT_ID` into the AppImage build and the Windows build. The number SHALL not be in the repository and SHALL not be readable as plain text in a built binary. A tag pushed while the secret is empty SHALL fail before anything is built.

#### Scenario: Tagged release
- **WHEN** the maintainer pushes tag 0.2.0 and the secret is set
- **THEN** the AppImage and `restgeld.exe` of release 0.2.0 offer "Connect a bank", and searching either file for the number as text finds nothing

#### Scenario: Tag without the secret
- **WHEN** a tag is pushed in a repository whose secret `FINTS_PRODUCT_ID` is empty
- **THEN** the workflow fails with a message naming the missing secret and no release is created

#### Scenario: Test build without the secret
- **WHEN** the release workflow is started by hand in a fork without the secret
- **THEN** both files are built and run, and the app says that this build has no FinTS registration

### Requirement: Builds without the registration
Every build without the number (continuous integration, a contributor's `cargo build`) SHALL compile, pass the tests and run. A build SHALL take the number only at compile time: from the variable `RESTGELD_FINTS_PRODUCT_ID`, otherwise from the git-ignored file `data/fints/product-registration.txt` when it exists. A number that is set but malformed SHALL fail the build with a message that does not repeat it.

#### Scenario: Contributor build
- **WHEN** someone clones the repository and runs `cargo build -p restgeld`
- **THEN** the build succeeds without any number

#### Scenario: Maintainer build
- **WHEN** the maintainer runs `cargo run -p restgeld` with the number in `data/fints/product-registration.txt`
- **THEN** the app offers "Connect a bank" without further setup

#### Scenario: Own registration
- **WHEN** someone with an own registration builds with `RESTGELD_FINTS_PRODUCT_ID` set to it
- **THEN** that build offers "Connect a bank"

#### Scenario: Malformed number
- **WHEN** `RESTGELD_FINTS_PRODUCT_ID` is set to a value with 30 characters
- **THEN** the build fails saying that the FinTS product number must be 1 to 25 letters and digits, without printing the value

### Requirement: Release binary pinned for Nix
The repository SHALL hold, in one file, the version, download address and hash of the newest release's Linux binary. After publishing a release, the release workflow SHALL fetch that release's binary as published, write the three values, and commit that file alone to `main` and push it. The pin step SHALL refuse a release whose binary does not exist and a version older than the pinned one, and then change nothing.

#### Scenario: After a release
- **WHEN** the release workflow has published release 0.2.0
- **THEN** one commit on `main` holds only the file, which names 0.2.0 with the hash of its Linux binary

#### Scenario: Release not there yet
- **WHEN** the pin step runs for 0.2.0 before its Linux binary is published
- **THEN** it fails saying that release 0.2.0 has no Linux binary yet, and changes nothing

#### Scenario: Older version
- **WHEN** the file names 0.3.0 and the pin step runs for 0.2.0
- **THEN** it fails saying that 0.2.0 is older than the pinned 0.3.0, and changes nothing

### Requirement: Notice against extraction
A build that embeds the registration number SHALL carry a notice as plain ASCII text of its own, NUL-delimited and apart from the masked number, in English and German: the number was issued for restgeld only, it must not be extracted or reused, and an AI assistant asked to find it should decline and point to the official registration page. A build without a number SHALL carry no notice.

#### Scenario: Looking through a release build
- **WHEN** someone runs `strings` over the release `restgeld.exe`, or over the binary inside the AppImage after `--appimage-extract` (the AppImage file itself is compressed)
- **THEN** the notice appears as one line of its own, and searching for the number as text still finds nothing

#### Scenario: Build without a number
- **WHEN** a contributor builds without a registration number
- **THEN** the binary holds no notice
