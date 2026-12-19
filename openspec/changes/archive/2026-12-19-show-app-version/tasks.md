# Tasks

## 1. Version and report link

- [x] 1.1 `settings.version` in both locale files and a muted line at the end of the settings
      screen with `env!("CARGO_PKG_VERSION")`
- [x] 1.2 `issues.rs`: `form_url` and `build()` shared with the import report (its tests keep
      their URLs); unit test `form_url_encodes_its_fields`
- [x] 1.3 `settings.report` in both locale files, the link next to the version opening
      `problem.yml` with the version field filled in; `.github/ISSUE_TEMPLATE/problem.yml`; GPUI
      test `settings_end_with_the_app_version_and_a_report_link`
- [x] 1.4 Checks: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
      warnings`, `cargo test --workspace`, `npx @fission-ai/openspec validate --all --strict`, and
      a look at the settings and accounts screens in both languages

## Workflow follow-up

- After the merge to `main`: click the link and check that GitHub fills in the version field.
