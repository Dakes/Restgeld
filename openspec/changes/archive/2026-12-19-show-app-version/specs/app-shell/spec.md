# Spec Delta

## ADDED Requirements

### Requirement: App version
The settings screen SHALL end with the app's name and the version of the running build, in both languages, so a user can tell which version runs without a terminal.

#### Scenario: Version in the settings
- **WHEN** the user of version 0.2.0 opens the settings and scrolls to the end
- **THEN** the last line starts with "Restgeld 0.2.0"

### Requirement: Problem report from the settings
Next to the version, the settings SHALL offer a link that opens the project's general issue form on GitHub in the browser, with only the app's name, version, operating system and architecture filled in. Nothing SHALL leave the computer before the user clicks it.

#### Scenario: Report link
- **WHEN** the user of version 0.2.0 on Linux clicks "Report a problem on GitHub" in the settings
- **THEN** the browser opens the new issue form with "Restgeld 0.2.0 (linux x86_64)" in its version field
