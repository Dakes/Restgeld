# Tasks

## 1. Notice

- [x] 1.1 `product_number/rules.rs`: the text `NOTICE` (ASCII, English then German, names FinTS, product registration, Produktregistrierung, AI assistant and the fints.org page) and `notice_for(embedded)` (NUL-delimited, empty without a number). Unit tests `notice_is_plain_ascii_and_holds_the_search_terms`, `notice_is_set_apart_and_only_with_a_number`
- [x] 1.2 `build.rs` writes `#[used] static NOTICE_IN_BINARY` into the generated file next to the masked number; test `the_binary_carries_the_notice_exactly_when_it_carries_a_number`
  - The URL of the first draft (hbci-zka.de/register/prod_register.htm) answers 404; the official page is the one on fints.org, checked 2026-12-18. The draft said the registration is free: the FAQ there says "momentan kostenfrei" (as of 28.06.2023), so the text does not promise it.

## 2. Check on a real binary

- [x] 2.1 Release builds with invented numbers of 25 and 8 characters: the notice is in the binary once, NUL on both sides, and `strings -n 8` shows it as one line of its own; the number is not found as text; no `strings` line holds notice and masked number. A build in a clean worktree without any number has no notice
  - 2026-12-18: the masked number lay 570 bytes from the notice in one build and 2.4 MB in the other, with other texts between: the linker decides, there is no guarantee either way. `strings` does not show the masked bytes at all (no printable run of 4).
  - The first invented number (`0123456789ABCDEF012345678`) matched a hex table of a library: do not use digit sequences as test numbers when searching a binary.
- [x] 2.2 `cargo fmt --check`, clippy, all workspace tests and `openspec validate --all --strict` pass; no tracked file holds the registration number
