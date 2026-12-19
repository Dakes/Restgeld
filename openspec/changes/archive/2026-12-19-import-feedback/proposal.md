# Proposal

## Why

The maintainer exported statements from another bank as a ZIP that held only `.mt940` files and
dropped it on the import area: nothing happened. The import skips every ZIP entry that is not
XML without a word, so an archive without XML gives no result line at all, and the user cannot
tell a failed import from one that never started. An import that stores nothing must always say
so and why, and the user should have a direct way to report a file restgeld cannot read.

## What Changes

- Every selected file gets a result line. A ZIP from which no statement could be read (no XML
  entries, or an empty archive) gets an error that counts the skipped entries by file extension.
  ZIPs that hold statements still skip PDFs and other entries silently, as GLS exports need.
- Files in a format restgeld does not read are recognised by their content and named, with what
  to do instead: an MT940 file or entry ("restgeld can't read MT940. Choose CAMT when exporting;
  some banks just call it “XML”.") and a PDF statement. Other non-XML files keep the "not XML"
  error.
- The import area and the hints say what to export: "Drop an XML or ZIP file with a CAMT export
  here"; the empty-state lead names CAMT and that some banks just call it "XML" (Vivid Business
  offers "XML" without the word CAMT).
- When at least one file line of an import shows an error, the result list ends with a link
  "Report the problem on GitHub". It opens the repository's new-issue form in the browser with a
  short report filled in: the restgeld version, the system, and for each failed file only the
  kind of error (for example "ZIP, 12 entries skipped: 12 × .mt940 (MT940)"). The report holds no
  file names, account names, amounts or texts from the files; the form asks for no statements.
- A GitHub issue form for import problems (`.github/ISSUE_TEMPLATE/`) with a field the link fills
  in and a reminder never to attach a real statement.
- No MT940 file import: Vivid Business and other banks that offer MT940 also offer CAMT.053, and
  MT940 files beside CAMT exports would store the same booking twice (bank-sync: Either fetch or
  files for MT940 accounts). The maintainer agreed; the screen has to say it clearly.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `statement-import`: "Accepted inputs" (an archive without statements is reported), "Supported
  formats" (MT940 and PDF are named with a hint), "Import result" (the report link).

## Impact

- `crates/restgeld-camt/src/input.rs`: count skipped entries by extension, recognise MT940 and
  PDF content; new error kinds in `parse.rs`/`input.rs`.
- `crates/restgeld/src/import.rs`, `errors.rs`, `screens/accounts.rs`: result lines for empty
  archives, the report and the link (`cx.open_url`).
- Both locale files, the statement-import spec, README ("Export files"), CHANGELOG.
- `.github/ISSUE_TEMPLATE/import.yml` (new).
- Opening the link sends the report to GitHub only when the user clicks it; the app itself still
  talks to nothing but the bank.
