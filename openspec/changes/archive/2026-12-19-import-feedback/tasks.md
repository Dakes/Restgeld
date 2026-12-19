# Tasks

## 1. Reading files (restgeld-camt)

- [x] 1.1 Recognise MT940 and PDF content (design D2) in `input.rs`; unit tests
      `mt940_is_recognised_with_any_line_ending` (CR LF, LF, `@@`, with and without `{1:` header,
      invented account and amounts) and `xml_csv_and_text_are_not_mt940`
- [x] 1.2 Give `InputFailure` an error kind instead of a string and add
      `CamtError::OtherFormat` (design D1); a loose MT940 or PDF file gets that error; tests
      `loose_mt940_file_is_named_as_mt940` (named `umsaetze.txt`) and `loose_pdf_is_named_as_pdf`
      in `tests/parse.rs`
- [x] 1.3 An archive without XML entries becomes a `NoStatements` failure with the skipped
      extensions, counts and formats; an empty archive reports as empty (design D3); tests
      `zip_with_only_mt940_entries_is_reported`, `empty_zip_is_reported`, and the existing
      `zip_with_xml_files_and_a_pdf` still passes unchanged
- [x] 1.4 `check_files` prints the new kinds; run it on the GLS export in `testdata/private`
      and compare its output with before (same documents, no new failures)
      <!-- Identical output before and after: 4 documents, 2 accounts, balance checks OK. -->

## 2. Result lines and report (restgeld)

- [x] 2.1 German and English texts for the new kinds in `errors.rs` and both locale files (the
      wording goes to the maintainer for review first); `catalogues_have_identical_keys` passes;
      test `archive_without_statements_says_what_it_held`
- [x] 2.2 Every failure and refused statement also gives a report line built from its kind only
      (design D4); unit tests `report_holds_kinds_not_file_data` (a file named after an invented
      IBAN with a malformed amount: neither appears) and `report_merges_and_caps_lines`
- [x] 2.3 Issue URL: `repository` in the workspace `Cargo.toml`, percent-encoding of our own
      (design D5); unit test `issue_url_encodes_the_report` (umlauts, `&`, `#`, line breaks,
      length below 8 KB at the cap)
- [x] 2.4 The link under the result list when a file row has an error, opening the URL with
      `cx.open_url`; GPUI tests `zip_without_statements_gets_a_line_and_the_report_link`,
      `loose_mt940_file_is_named_and_a_good_import_offers_no_report`, and
      `dropped_format_fails_the_account` checks that a failed fetch gives no report
- [x] 2.5 Check in the running app (`--demo`) in German and English: the new texts of the
      import area; retake the README screenshots of "Accounts", which show it
      <!-- 2026-12-19: release build in Xvfb, both languages and themes; the four
      docs/screenshots/*/accounts-*.png retaken (also show "Restgeld" capitalized). -->


## 3. Repository and docs

- [x] 3.1 `.github/ISSUE_TEMPLATE/import.yml` (design D6); check it with GitHub's form schema
      (YAML parses, field ids `report`, `bank`, `format`)
- [x] 3.2 README and README.de "Export files": unreadable files are named with the reason and
      offer the report link; CHANGELOG entry under "Fixed" (import of a ZIP without XML
      showed nothing) and "Added" (report link)
- [x] 3.3 Run the checks of AGENTS.md: `cargo fmt --all --check`, `cargo clippy --workspace
      --all-targets -- -D warnings`, `cargo test --workspace`,
      `npx @fission-ai/openspec validate --all --strict`
      <!-- Every step of ci.yml, also the debug-log clippy and test runs, which CI first
      failed on (InputError reached `masked` in error_log.rs; fixed with Display). -->


## Workflow follow-up

- After the merge to `main`: open the link from a failed import and check that GitHub fills the
  report into the form (issue forms are read from the default branch).
- Archive the change after review.
