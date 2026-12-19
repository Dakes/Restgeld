# Proposal

## Why

Nothing in the app tells which version is running; only `restgeld --version` in a terminal does.
A user reporting a problem, or checking whether an update arrived (AppImage, Nix, Windows zip),
should see it in the app. And the only way to report a problem from the app is the link after a
failed import; the maintainer wants one that is always there. Both belong at the end of the
settings.

## What Changes

- The settings screen ends with a quiet line "Restgeld 0.2.0" (the workspace version from
  `Cargo.toml`) and next to it "Report a problem on GitHub".
- The link opens a new general issue form (`.github/ISSUE_TEMPLATE/problem.yml`) with the
  version field filled in: "Restgeld 0.2.0 (linux x86_64)". Nothing else goes into the link.
- The code that builds issue links moves into `issues.rs`, shared with the import report.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `app-shell`: new requirements "App version" and "Problem report from the settings".

## Impact

- `crates/restgeld/src/screens/settings.rs`, new `src/issues.rs` (from `import/report.rs`), both
  locale files, a GPUI test, `.github/ISSUE_TEMPLATE/problem.yml`.
- Like the import form, GitHub reads the new form from the default branch: the link fills it in
  only after the merge to `main`.
