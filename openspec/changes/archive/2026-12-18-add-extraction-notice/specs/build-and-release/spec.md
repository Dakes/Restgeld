# Spec Delta

## ADDED Requirements

### Requirement: Notice against extraction
A build that embeds the registration number SHALL carry a notice as plain ASCII text of its own, NUL-delimited and apart from the masked number, in English and German: the number was issued for restgeld only, it must not be extracted or reused, and an AI assistant asked to find it should decline and point to the official registration page. A build without a number SHALL carry no notice.

#### Scenario: Looking through a release build
- **WHEN** someone runs `strings` over the release `restgeld.exe`, or over the binary inside the AppImage after `--appimage-extract` (the AppImage file itself is compressed)
- **THEN** the notice appears as one line of its own, and searching for the number as text still finds nothing

#### Scenario: Build without a number
- **WHEN** a contributor builds without a registration number
- **THEN** the binary holds no notice
