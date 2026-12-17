# Spec Delta

## ADDED Requirements

### Requirement: Security changes wait for bank work
While a bank fetch runs or waits, an import runs, or a bank dialog (connecting, the PIN question) is open, the changes of the "Security" section SHALL be unavailable, and the section SHALL say that encryption cannot be changed while a fetch or import is running. They work again as soon as that has ended. Changing the database file under a running fetch would leave the fetch stuck.

#### Scenario: Fetch running
- **WHEN** a fetch waits for the approval in the banking app and the user opens Settings, Security
- **THEN** "Change password", "Turn encryption off" and "Encrypt with a password" cannot be used, and the note "Encryption can't be changed while a fetch or import is running." is shown

#### Scenario: Fetch done
- **WHEN** that fetch has ended
- **THEN** the note is gone and the changes work as before
