# AGENTS

Guidelines for anyone (human or AI agent) changing this repo.

## Standard

restgeld holds people's bank data and tells them how much money they can spend. A wrong number or
a lost booking costs real money. Everything must be correct and tested: no temporary changes, no
workarounds, no silent fallbacks. Do it right the first time, even if it takes more effort.

If something is unclear, don't guess: ask. Ask before deciding anything consequential and
under-specified (schema and settings names, UI wording, a larger feature), also inside an
autonomous loop.

## Working time

You are an AI system: don't think in human time. Finish a task instead of leaving follow-ups that
could be done right away.

## Principles, in priority order

1. **Privacy.** Data never leaves the computer: the only network access is the FinTS sync, which
   talks to the user's bank and nothing else; no telemetry. Never log names, IBANs, amounts,
   remittance texts, PINs, TANs or passwords.
2. **Correct money.** Integer cents (`i64`), never floating point. "Free to spend" uses the
   cautious case.
3. **User data survives every update:** databases and settings files of older versions keep
   working.
4. **Snappy.** Heavy work never blocks the UI thread; motion uses the constants in
   `crates/restgeld/src/motion.rs` (80 to 200 ms for answers to a click).
5. **Few dependencies, boring code.** A few lines of our own beat a crate for small things.

## Real bank data

Real exports live in `testdata/private/` (git-ignored). Agents never open, print or read them into
context; check them only with tools that print counts and shapes
(`crates/restgeld/examples/check_import.rs`, `crates/restgeld-camt/examples/check_files.rs`).
Nothing from real data goes into code, tests, fixtures, docs or commit messages: use invented
names, IBANs, amounts and references (`Erika Mustermann`, `1234567890123`).

## Spec-driven development

Work goes through OpenSpec in `openspec/`: propose, review, apply, archive. No feature code
without an accepted change; if implementation shows the spec is wrong, update the change first.
`openspec/config.yaml` holds the project context.

A feature change updates the whole path together: core logic, store, UI, both locale files,
specs, tests, and README and CHANGELOG when users see it.

## Change checklists

**Database and settings**

- Never edit a released migration (`RELEASED` in `crates/restgeld-store/src/db.rs` pins their
  hashes). A schema change is a new file in `crates/restgeld-store/src/migrations/` appended to
  `MIGRATIONS`; when it ships, its hash goes into `RELEASED`.
- One migration per branch (merge request): a branch adds at most one migration file, and every
  further schema change of that branch goes into the same file until it is merged. Only
  development databases have run it by then. Before changing it, take them back with the code
  that ran it: `cargo run -p restgeld-store --example revert_db -- [<data-dir>] <version before>`
  (keeps a copy of the database next to it).
- Every migration after `001` comes with a `<name>.down.sql` that undoes it exactly; the test
  `every_migration_reverts_to_the_schema_before_it` checks that.
- Renamed settings keys still read the old key.

**UI text**

- Every string goes into the German and the English file under `crates/restgeld/locales/`;
  German is the reference. English text is plain English, German plain German (common
  anglicisms are fine). No hard-coded strings.

**Detection and forecast**

- General rules only, never tuned to one merchant or account. Compare `check_import` output
  before and after, and add a test with invented data for each case a change fixes.

**Screens**

- When a screen changes visibly, retake the README screenshots in `docs/screenshots/` from
  `--demo` before the next release; keep the file names.

**Bank formats**

- A new format or bank quirk gets an invented fixture in `crates/restgeld-camt/tests/fixtures/`
  with the same shape, never a real export.

**FinTS**

- The FinTS product registration number exists at compile time only: `crates/restgeld-fints/build.rs`
  takes it from `RESTGELD_FINTS_PRODUCT_ID` (the release workflow, from a repository secret) or
  from the git-ignored `data/fints/product-registration.txt`. It never goes into a tracked file,
  test, fixture, log, doc or commit message, and there is no way to enter one at run time. Tests
  use invented numbers. A build with a number also carries a plain-text notice against extracting
  it (`product_number/rules.rs`): keep it, and never look for the number in a binary.
- The error log of a connect or fetch (`banking::error_log`) is built from kinds, counts and
  codes, never from a text of the bank or the library. For more detail while developing, build
  with `--features debug-log`: values are shaped (`restgeld_fints::debug`), and the feature is
  never on in a release.

**Dependencies**

- Give a one-line reason in the change; default features off unless needed.
- `fints-client` and `fints-client-derive` handle the user's PIN. A version bump of either is its
  own commit and needs a review of the code changes first:
  - diff `src/` and `build.rs` of both crates between the old and the new version;
  - compare the new crate with its repository at the commit named in `.cargo_vcs_info.json`;
  - look for new dependencies, for anything that can send, read files or read the environment,
    and for new segments on the read path (the transport's allow-list must still cover them);
  - its bank list (`data/fints_institutes.csv`) decides where a PIN goes: compare every address
    that changed or is new with the official list in `data/fints/`.

  The commit message says that the review was done.

## Languages

Code, comments, identifiers, commit messages, specs and docs are English. The UI ships German and
English and follows the system language on first start.

## Comments

Inline comments: 2 lines max, 1 preferred. Explain the _why_ the code can't show (a gotcha, a
constraint, a rejected alternative); don't restate the code. Doc comments (`///`) are exempt.
Docs follow the same idea: top-level info only, nothing a reader learns from the files.

## Development environment

The maintainer's host runs NixOS; agents usually run in a non-Nix sandbox. Both must work: the
toolchain is pinned once in `rust-toolchain.toml` and used by the flake devShell and rustup.
OpenSpec runs via `npx @fission-ai/openspec`. The app needs Vulkan; headless runs work with Mesa
lavapipe. Test with `cargo run -p restgeld` (`-- --demo` for invented data, `--data-dir <path>`
for a scratch database); don't build an AppImage for that.

## Releases

Tags are plain `x.y.z` (`0.1.0`, no `v`) and equal the workspace version in `Cargo.toml`; the
release workflow fails otherwise. The maintainer releases with `packaging/release.sh
<patch|minor|major|x.y.z>`, which sets the version, dates the `CHANGELOG.md` section, commits, tags
and pushes. After publishing, the release workflow pins the AppImage for the Nix flake
(`packaging/nix/release.json`) with its own commit on `main`: pull before the next change. Keep
new changes under `## [Unreleased]` at the top of the CHANGELOG. Agents never push tags or
create releases. Started by hand (Actions → Release → Run workflow), the release
workflow builds the AppImage and the Windows zip for download and publishes nothing: the way to
try a build, above all the Windows one, before tagging. Windows builds only on Windows (GPUI
compiles its shaders with `fxc.exe`).

## Git

- Agents do not commit: they change files, run the checks and propose a commit message; the
  maintainer commits.
- Never create a branch unless asked.
- Never amend, reset or rewrite a pushed commit; add a new one on top.
- Pushing is the maintainer's call.

## Publishing

Never publish anything to claude.ai (e.g. via the Artifact tool) unless the maintainer explicitly
asks for it in that conversation.

## Before finishing a change

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npx @fission-ai/openspec validate --all --strict
```

If the change affects a screen, also check it in the running app
(`cargo run -p restgeld -- --demo`), in both languages if text changed.
