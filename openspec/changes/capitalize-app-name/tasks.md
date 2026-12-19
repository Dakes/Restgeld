# Tasks

## 1. Name

- [x] 1.1 "Restgeld" in every UI text of `locales/{de,en,planned.de,planned.en}.yml`; the tests
      that quote them follow; `catalogues_have_identical_keys` passes
- [x] 1.2 Window title (`main.rs`) and the own title bar (`app.rs`) say "Restgeld" through
      `app::APP_NAME`; the app ID stays `restgeld` (`app::APP_ID`); test
      `desktop_entry_window_and_texts_say_restgeld_capitalized` (also the welcome title and the
      theme names in both languages)
- [x] 1.3 `packaging/restgeld.desktop`: `Name=Restgeld`, the rest unchanged; the same test reads
      the entry; `desktop-file-validate` passes
- [x] 1.4 Checks: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
      warnings`, `cargo test --workspace`, `npx @fission-ai/openspec validate --all --strict`
