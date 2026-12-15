# Spec Delta

## ADDED Requirements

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
Every build without the number (continuous integration, a build from source with Nix, a contributor's `cargo build`) SHALL compile, pass the tests and run. A build SHALL take the number only at compile time: from the variable `RESTGELD_FINTS_PRODUCT_ID`, otherwise from the git-ignored file `data/fints/product-registration.txt` when it exists. A number that is set but malformed SHALL fail the build with a message that does not repeat it.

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
The repository SHALL hold, in one file, the version, download address and hash of the newest release's Linux binary. `packaging/release.sh` SHALL offer a step that the maintainer runs once the release workflow has published: it SHALL fetch that release's binary, write the three values, and commit and push that file alone. It SHALL refuse when the release or its binary does not exist.

#### Scenario: After a release
- **WHEN** release 0.2.0 is published and the maintainer runs the pin step for 0.2.0
- **THEN** the file names 0.2.0 with the hash of its Linux binary, and one commit holding only that file is pushed

#### Scenario: Release not there yet
- **WHEN** the maintainer runs the pin step while the release workflow is still building
- **THEN** the step fails saying that release 0.2.0 has no Linux binary yet, and changes nothing

### Requirement: Bank directory at release
The bank directory SHALL be a tracked file generated from the Deutsche Kreditwirtschaft's list of FinTS banks by a tool in the repository, holding only bank code, name and PIN/TAN server address. `packaging/release.sh` SHALL refuse to release while a bank list in `data/fints/` is newer than the directory generated from it. The tool SHALL reject a list with an address that is not https or with two addresses for one bank code.

#### Scenario: New list arrived
- **WHEN** the maintainer saved a newer bank list in `data/fints/` and runs `packaging/release.sh patch` without regenerating the directory
- **THEN** the script stops and names the command that regenerates the directory

#### Scenario: Regenerate
- **WHEN** the maintainer runs the tool on a list with 1,716 bank codes that have a PIN/TAN address
- **THEN** the directory file holds those 1,716 bank codes with their names and addresses and nothing else from the list

## MODIFIED Requirements

### Requirement: Nix package
On x86_64 Linux the flake SHALL expose as `packages.default` and `apps.default` the official release binary, fetched by pinned hash and made runnable on NixOS, so that `nix run` and an installation through the flake give the app with bank sync and without compiling. The build from source SHALL stay available as `packages.from-source` and SHALL be the default on other systems.

#### Scenario: nix run
- **WHEN** a NixOS user runs `nix run github:<owner>/restgeld`
- **THEN** the app window opens

#### Scenario: Bank sync on NixOS
- **WHEN** a NixOS user installs `packages.default` from the flake after a release with bank sync was pinned
- **THEN** nothing is compiled on their machine and "Accounts" offers "Connect a bank"

#### Scenario: From source
- **WHEN** a user builds `packages.from-source`
- **THEN** the app is compiled on their machine and runs, without bank sync
