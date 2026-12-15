# Tasks

## 1. Product number and release wiring

- [ ] 1.1 Create `crates/restgeld-fints` (GPUI-free, in the workspace, manifest fields like the other crates); `cargo check --workspace --all-targets` passes
- [ ] 1.2 `build.rs` reads the number from `RESTGELD_FINTS_PRODUCT_ID`, then `data/fints/product-registration.txt`, treats an empty variable as unset, validates 1 to 25 letters and digits, fails without printing a malformed value, writes it XORed to `$OUT_DIR` and prints "embedded" or "not embedded"; tests `product_number_validation` (shared validation function) and a build with a 30-character variable that fails without the value in its output
- [ ] 1.3 `ProductNumber` type: decode the built-in number, redacting `Debug`, `built_in() -> Option`, and no other source; tests `obfuscation_round_trip`, `debug_never_shows_the_number`, and `strings` on a release binary built with an invented number does not find it
- [ ] 1.4 `release.yml`: `RESTGELD_FINTS_PRODUCT_ID` as step-level `env` on "Build AppImage" and "Build restgeld.exe"; the `version` job fails on a tag when the secret is empty, naming the secret; verify the guard's shell logic with an empty and a set value locally, and that `ci.yml` is unchanged
- [ ] 1.5 AGENTS.md: where the number lives, that it is compile-time only and never goes into tracked files, tests, logs or commit messages; the privacy principle names FinTS as present, not planned
- [ ] 1.6 AGENTS.md, Dependencies checklist: every version bump of `fints-client` (and `fints-client-derive`) is its own commit and needs a review of the code changes first, as in design D2 (diff of both crates between the two versions, the crate against its repository commit, new dependencies, anything that can send, read files or the environment, new segments on the read path against the allow-list); the commit message states that the review was done; verify the section reads as a checklist a contributor can follow

## 2. Bank directory, transport, check tool and the library gate

- [ ] 2.1 `examples/bank_directory.rs` generates `crates/restgeld-fints/data/banks.csv` (`blz;bic;name;url`, first line with the source list's SHA-256 and date) from the official CSV, failing on a non-https address or two addresses for one bank code; lookup by bank code and search by name in the library part; Nix source filter rule for the file; tests `directory_generator_rejects_http_and_conflicts` (invented list), `directory_lookup_and_search`, `directory_file_is_well_formed` (every row 8 digits and https); generate the file from the list in `data/fints/`
- [ ] 2.2 `packaging/release.sh` stops when the newest CSV in `data/fints/` has another SHA-256 than the directory file names, and passes when `data/fints/` does not exist; verify both with a scratch copy of the repository
- [ ] 2.3 Add `ureq` 3 (rustls with ring and `webpki-roots`, default features off; reason: the only HTTPS client, no async runtime) and `fints-client = "=0.3.0"` (default features off; reason: FinTS protocol) with one-line reasons in `Cargo.toml`; confirm with `cargo tree -p restgeld-fints -e features` that neither tokio, reqwest nor aws-lc is pulled in by them
- [ ] 2.4 Wire reader: segments with `?` escapes and `@len@` binaries, `HNVSD` unwrapping, segment names of a message, booked and pending documents of `HICAZ`; tests `wire_splits_escaped_and_binary`, `wire_unwraps_hnvsd`, `hicaz_booked_and_pending_documents` with invented messages
- [ ] 2.5 `BankTransport`: POST base64 as `text/plain`, https only, address must be the directory's for the bank code, no redirects, no proxy, 60 s timeout, read-only allow-list and job budget of 500 messages and 64 MiB (design D4), errors mapped to the library's transport errors; tests `refuses_http`, `refuses_address_outside_directory`, `refuses_transfer_order`, `does_not_follow_redirect` (local test server), `untrusted_certificate_is_tls_error`, `job_budget_stops_endless_paging`
- [ ] 2.6 Check tool `examples/check_bank.rs` without login: anonymous dialog with our number and an invented one, verdict "accepted", "not registered (9078)" or "does not tell without a login", plus offered formats and storage period, return codes only; test of the verdict function with the three answer shapes; run against BLZ 43060967 and record the verdict with its date in design.md Context
- [ ] 2.7 Adapter over the library behind the `Bank` trait: synchronise, method list, open, poll, submit TAN, cancel, account list with offered formats, CAMT fetch collecting the documents from the wire, MT940 fetch mapped to `TransactionData`, balance, end; `block_on` helper; the wire cross-check of design D3 and the login name a bank assigns anew; tests `block_on_completes_with_blocking_transport`, `mt940_booking_maps_all_fields`, `mt940_amount_with_fraction_of_a_cent_fails`, `mt940_booking_count_mismatch_fails_the_account`, `unread_balance_segment_fails_the_account`, `unparsable_camt_document_fails_the_account`, `login_name_assigned_by_the_bank_is_adopted`, and adapter tests against a scripted transport for open, 9078, wrong PIN and locked access
- [ ] 2.8 Logging: the app's logger switches the target `fints_client` off; `restgeld-fints` logs only bank code, host, return code numbers and counts; test `no_library_records_reach_the_log` with a capturing logger at trace level around a scripted dialog that carries a login name, a PIN and a bank text
- [ ] 2.9 Check tool with `--login` (hidden PIN prompt via `rpassword` as dev-dependency; reason: no echo of the PIN), `--days`, `--format`; prints per message segment names and return code numbers, per account only counts; test that its report formatter prints no field of an invented account beyond counts
- [ ] 2.10 Live check, run by the maintainer once 2.6 reports "accepted" for GLS (the other groups do not wait for it; what it finds is fixed afterwards): `check_bank 43060967 --login` gets through approval, lists the accounts and fetches CAMT, and again with `--format mt940`; record the counts, whether balances were present and which accounts and formats are offered in design.md. If the library cannot get through, revise the adapter or the design behind the `Bank` trait

## 3. Store

- [ ] 3.1 Migration `002_bank_connections.sql` appended to `MIGRATIONS` (design D7); tests `migrates_0_1_0_database` (a database created by `001` only keeps all rows, gains the tables and `accounts.fetched_as` as NULL) and `released_migrations_are_unchanged` still passes
- [ ] 3.2 Connections: create, list, delete, unique bank code plus login name, account selection upsert that keeps `selected` and adds new accounts unticked; tests `connection_crud`, `same_access_twice_is_refused`, `new_bank_account_appears_unticked`, `deleting_a_connection_keeps_accounts_and_transactions`
- [ ] 3.3 PIN rule: setting a PIN on an unencrypted database is an error; forgetting one PIN; turning encryption off deletes all PINs in the same step and reports how many; tests `pin_needs_encryption`, `forgetting_a_pin_keeps_the_connection`, `turning_encryption_off_deletes_pins`, `failed_decryption_keeps_pins`
- [ ] 3.4 Session JSON: store, load, discard when unreadable while the connection stays; tests `session_round_trip`, `unreadable_session_is_discarded`
- [ ] 3.5 One fetch of one account as one statement in one database transaction, for a list of CAMT documents (pending-marked ones counted as pending) and for a list of mapped MT940 bookings; tests `two_identical_bookings_in_two_documents_are_both_kept`, `refetch_adds_none`, `file_then_fetch_and_fetch_then_file_store_once`, `overlapping_mt940_fetches_store_once`, `failing_document_stores_nothing_of_the_account`
- [ ] 3.6 Format of an account: `fetched_as` set at the first fetch and never changed; the file import refuses a file for an MT940 account with its reason; "holds bookings from files" query; deleting the account clears the way; tests `format_is_fixed_at_first_fetch`, `file_for_mt940_account_is_skipped_with_reason`, `account_with_file_bookings_is_unavailable_for_mt940`, `camt_account_still_takes_files`

## 4. Connecting

- [ ] 4.1 Bank connections area on "Accounts" replacing the "soon" card: connection cards, "Connect a bank", and for a build without registration the explanation without any field or button to enter a number; all texts in `de.yml` and `en.yml`; tests `accounts_shows_connect_card`, `build_without_number_explains_and_offers_no_connect`, `empty_state_offers_connect`
- [ ] 4.2 Connect dialog, step bank: search the directory by name and bank code, no address field; tests `bank_search_by_name_and_code`, `connect_dialog_has_no_address_field`
- [ ] 4.3 Connect dialog, step login: login name, PIN, "Remember PIN" disabled with info mark and hover text on an unencrypted database; the check with the bank runs in the background; failures keep the dialog and the login name; tests `remember_pin_disabled_without_encryption`, `connect_failure_saves_nothing`, `connect_9078_explains_registration`, `same_access_twice_is_reported`
- [ ] 4.4 Approval method choice when several are allowed, app approval preselected; changeable on the card; tests `single_method_is_not_asked`, `app_approval_is_preselected`
- [ ] 4.5 Account selection after connecting and on the card: unavailable accounts greyed with the reason (no CAMT and no MT940, or MT940 while the account holds bookings from files), MT940 accounts marked as filled from the bank only; tests `unavailable_account_cannot_be_ticked`, `mt940_account_with_files_names_its_reason`, `selection_survives_reload`
- [ ] 4.6 Connection card: bank name, masked login name, last fetch time and outcome, "Fetch now", remember PIN, remove with confirmation, and the notice for a bank that left the directory; tests `login_name_is_masked`, `remove_connection_keeps_account`, `bank_missing_from_directory_sends_nothing`
- [ ] 4.7 Scripted `Bank` for tests and the "Musterbank" connection in `--demo` (German and English seed, one CAMT and one MT940 account); test `demo_has_a_bank_connection`; check both languages in the running app

## 5. Approval

- [ ] 5.1 Approval dialog, app approval: bank's message, waiting state, polls timed by the bank's values through the executor timer, poll limit, "I have approved" where automatic polling is forbidden, cancel; tests `app_approval_continues_when_approved`, `app_approval_respects_not_before`, `manual_poll_button_when_auto_polling_forbidden`, `approval_timeout_is_reported`
- [ ] 5.2 Typed TAN with the bank's message, rejection with remaining attempts; tests `typed_tan_continues`, `wrong_tan_shows_remaining_attempts`
- [ ] 5.3 Picture: PNG, JPEG and GIF at integer scale, unknown format reported; tests `picture_challenge_shows_image`, `unknown_picture_format_is_reported`
- [ ] 5.4 Flicker: frames from the bank's code per HHD 1.4 in `restgeld-fints`, five bars stepped by the timer, width and speed controls saved in the settings; tests `flicker_frames_match_the_specification_examples`, `flicker_width_is_remembered`
- [ ] 5.5 PIN question for connections without a remembered PIN, kept in a zeroizing wrapper until the fetch ends; wrong PIN deletes the remembered one and never retries; tests `fetch_asks_for_pin_each_time`, `wrong_pin_deletes_remembered_pin_and_does_not_retry`

## 6. Fetching

- [ ] 6.1 Fetch state per connection in the app: steps run in `cx.background_spawn`, one fetch per connection, cancel between steps ends the dialog; tests `fetch_now_is_disabled_while_running`, `cancel_ends_the_dialog_and_stores_nothing_of_the_account`, `dialog_is_ended_after_a_failure`
- [ ] 6.2 Fetch period: bank's storage period at the first fetch, 14 days before the last successful fetch later; test `fetch_period_first_and_later`
- [ ] 6.3 Format per account: CAMT when offered, else MT940, fixed after the first fetch, failure when the bank dropped it; tests `camt_is_preferred`, `mt940_account_stays_mt940`, `dropped_format_fails_the_account`
- [ ] 6.4 Fetched data into the import as one statement per account, unknown identifier opens the new-account dialog (prefilled from the bank's product name for MT940), a CAMT document for another account than requested is refused; tests `fetched_account_goes_through_new_account_dialog`, `document_of_another_account_is_refused`, `mt940_fetch_runs_linking_and_detection`
- [ ] 6.5 Balance: from CAMT documents, otherwise and for MT940 asked from the bank and stored as interim balance with exact cents; tests `balance_from_statements`, `balance_asked_when_statements_have_none`, `fractional_cent_balance_fails_the_account`
- [ ] 6.6 Progress on the card, result lines per account in the import results, last fetch time, "fetched from the bank" on the account card; tests `progress_steps_are_shown`, `result_line_per_account`, `one_account_failing_keeps_the_other`
- [ ] 6.7 Failure texts for unreachable, certificate, locked, approval rejected or timed out, no format for the account, 9078, and the bank's own message with code otherwise, each saying whether to retry; test `every_failure_kind_has_a_text_in_both_languages`
- [ ] 6.8 "Fetch all" for two or more connections, one after another; test `fetch_all_runs_connections_in_turn`
- [ ] 6.9 Live check by the maintainer on a copy of the real database (`--data-dir`): a CAMT fetch over a period already imported from files reports 0 new for that period; record only the counts in this file. A difference stops the change here
- [ ] 6.10 Detection on MT940: `check_import`-style aggregate output for a scratch database filled by an MT940 fetch of GLS, compared with the same period from CAMT (series found, counts only); record the comparison here and fix the mapping where a structured field got lost

## 7. Settings and encryption

- [ ] 7.1 Settings section "Bank connection" with "Fetch at start" (`fetch_at_start`, default false), disabled with its reason while no connection has a remembered PIN; no field for a product number anywhere; the fetch runs after unlock, never opens a dialog, shows the "Approve" notice; tests `fetch_at_start_is_off_by_default`, `fetch_at_start_skips_connections_without_pin`, `approval_at_start_is_a_notice`, `old_settings_file_without_the_key_loads`, `no_screen_has_a_product_number_field`
- [ ] 7.2 "Turn encryption off" names the number of remembered PINs that will be deleted; test `turning_encryption_off_warns_about_pins`

## 8. Nix package from the release

- [ ] 8.1 `packaging/nix/release.json` (version, url, hash) and `packages.default` on x86_64 Linux built from the release AppImage (design D15), `packages.from-source` as the build from source and the default elsewhere, `apps.default` following `packages.default`; `nix flake check` evaluates and a dry-run of the default package shows no Rust compilation
- [ ] 8.2 `packaging/release.sh pin <x.y.z>`: fetch the published AppImage, write `release.json`, commit that file alone and push; refuses when the release or the file is missing; verify with the 0.1.0 release that the written hash equals the one of the downloaded file, and with an invented version that it refuses and changes nothing
- [ ] 8.3 Run by the maintainer on NixOS: `nix run .` starts the pinned binary (window opens under niri, Vulkan works), and after the first release with bank sync and its pin, "Accounts" offers "Connect a bank"
- [ ] 8.4 README.md and README.de.md, Nix section: the default package is the release binary with bank sync and nothing to compile; `from-source` and how to build it with an own registration (`overrideAttrs` with `RESTGELD_FINTS_PRODUCT_ID`); the documented commands evaluate as written

## 9. Documentation and release checks

- [ ] 9.1 README.md and README.de.md: FinTS as a feature, what the user needs, PIN and privacy, CAMT and MT940 with the either-or rule, the note for builds from source, and a table that says for each bank, format and approval method whether it was tested live, tested only against the scripted bank, or is untested (so nobody takes flicker code, picture, typed TAN or MT940 at a real bank for proven before they are); CHANGELOG under "Unreleased"; NOTICES.md for `fints-client`, `ureq`, rustls, ring, `webpki-roots` (Mozilla's root CA list) and the bank directory's source; AGENTS.md release routine: regenerate the directory when a new list arrived, run the pin step after the workflow published
- [ ] 9.2 Retake the README screenshots of "Accounts" from `--demo` in both languages and themes, keeping the file names
- [ ] 9.3 Windows: a manual run of the release workflow builds both files with the number embedded (the build log says "embedded", never the value), and `restgeld.exe` gets through a connect to a real bank on a tester's Windows (or, failing a tester with a FinTS bank, through the anonymous check of task 2.6 built for Windows); the Nix source filter check from the release notes still passes for `from-source`
- [ ] 9.4 Final checks: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npx @fission-ai/openspec validate --all --strict`, and a walk through connect, each approval method and a fetch of both formats against the Musterbank in `--demo` in both languages

## Workflow follow-up

- When the release with migration `002` is tagged, add its hash to `RELEASED`, and run `packaging/release.sh pin` once the workflow has published.
- Ask the `fints-client` maintainer for a public accessor to the raw CAMT pages; when it exists, replace the `HICAZ` part of the wire reader.
- Archive the change after the maintainer's review of the finished work.
