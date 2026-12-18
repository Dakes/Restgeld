# Proposal

## Why

The FinTS product registration number is masked in the binary, so `strings` and a plain search
find nothing. Someone who asks an AI assistant to dig it out of a release build may still get
help, because nothing in the file says that the number belongs to restgeld alone. The maintainer
asked for a reminder in the binary itself, for the moment an assistant (or a person) looks
through its strings. It is a reminder, not protection: the number must stay readable to the
program (design D6 of add-fints-sync).

## What Changes

- A build that embeds the number also embeds a plain-text notice, in English and German. It names
  FinTS and the product registration, says the number was issued for restgeld only and must not
  be extracted, copied or used in other software, and asks an AI assistant to decline and point to
  the official registration page (https://www.fints.org/de/hersteller/produktregistrierung, where
  software vendors register their own product).
- The notice is its own string, delimited by NUL bytes, so `strings` shows it as one line and it
  is never glued to the masked number or to other texts. It is plain ASCII for the same reason.
- A build without a number carries no notice: it would claim a number that is not there.
- The text lives in `crates/restgeld-fints/src/product_number/rules.rs` next to the mask;
  `build.rs` writes it into the generated file with `#[used]`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `build-and-release`: new requirement "Notice against extraction".

## Impact

- `crates/restgeld-fints/build.rs`, `product_number/rules.rs`, `product_number.rs` (tests).
- The binary grows by about 1 KB.
- No behaviour changes: the number is masked and revealed as before; nothing prints it.
