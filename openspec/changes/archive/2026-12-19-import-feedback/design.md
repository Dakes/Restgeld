# Design

## Context

`restgeld_camt::add_bytes` turns a selected file into `InputDocument`s (XML, parsed) and
`InputFailure`s (file not readable, too large; the error is a `String`). ZIP entries whose name
does not end in `.xml` are dropped with `continue`, so an archive of `.mt940` files yields neither
a document nor a failure, and `ImportSession::fill` makes no row for it. A loose non-XML file
reaches `decode_xml`/`parse_document` and ends as `CamtError::NotXml`, whose detail is the XML
parser's message. Several `CamtError` details carry text from the file (`Malformed` holds the
amount that failed to parse, `CdtDbtInd {other:?}`), so error texts must not leave the computer.

The bank sync already has a shareable report built from kinds only (`banking::error_log`), and
the README asks users to open an issue for files that do not import.

## Goals / Non-Goals

**Goals:**
- No import action ends without a line for each selected file.
- A report a user can send with one click that is safe by construction, not by filtering.

**Non-Goals:**
- Reading MT940, CSV or PDF files.
- Reporting skipped entries of archives that hold statements (GLS ZIPs carry PDFs).
- A report link for failed fetches: the bank card already offers its error log.

## Decisions

**D1: Failures get kinds, not strings.** `InputFailure.error` becomes an enum (`Unreadable` with
the `io::ErrorKind`, `TooLarge(limit)`, `BrokenArchive`, `NoStatements { skipped }`) and
`CamtError` gains `OtherFormat(OtherFormat)` with `Mt940` and `Pdf`. The app builds the localized
line and the report line from the same kind. Alternative: keep strings and filter the report with
patterns; rejected, a filter misses what nobody thought of.

**D2: Recognising MT940 and PDF by content.** PDF: the bytes start with `%PDF-`. MT940: within the
first 4 KiB, after an optional SWIFT header block `{1:…}`, there are lines starting with `:20:`,
`:25:` and `:60F:` or `:60M:` (lines end with CR LF, LF or `@@`, as in `restgeld-fints`'s
`wire.rs`). Extensions are not trusted: banks name MT940 files `.sta`, `.txt`, `.mt940` or `.940`.
For skipped archive entries only the first 4 KiB are unpacked, and only when the archive has no
XML entry, so normal imports read nothing extra.

**D3: The empty-archive line.** `NoStatements` holds the skipped entries as (lowercased
extension, count), the most first, and the formats recognised among them (MT940, PDF), each
adding its advice line. An extension longer than 10 characters or not plain ASCII letters and
digits counts as none, so a file name never reaches the report. An archive without any entry
reports as empty. Folders do not count.

**D4: The report.** English, one line per failed file:
`ZIP archive: no statement, 12 entries skipped (12 × .mt940, MT940)`. Kinds map to
fixed phrases (`CamtError::kind`, shared with `check_bank`); the only values that pass are
counts, extensions of at most 10 ASCII letters or digits, size limits, `io::ErrorKind` names and
the namespace of an unsupported document when it is an ISO 20022 one
(`urn:iso:std:iso:20022:tech:xsd:` and a short message name); any other namespace is left out.
Rows that failed for a store reason (account in another currency, MT940 account) report the
kind of that refusal. The header line matches `error_log`: version, OS and architecture.
Identical lines are merged with a count; after 20 lines the rest is "and N more files", so the URL
stays far below the 8 KB GitHub accepts.

**D5: The link.** `https://github.com/Dakes/Restgeld/issues/new?template=import.yml&report=…`,
the repository URL taken from a new `repository` key in the workspace `Cargo.toml`
(`env!("CARGO_PKG_REPOSITORY")`), the report percent-encoded by a few lines of our own (unreserved
characters stay, everything else becomes `%XX` of its UTF-8 bytes). GPUI's `cx.open_url` opens
it in the default browser. The link shows when a file row (not a fetched row) has an error.

**D6: The issue form.** `.github/ISSUE_TEMPLATE/import.yml`: a textarea with `id: report` (GitHub
fills form fields from query parameters named by their `id`), inputs for the bank and the export
format chosen, and a required checkbox "I attached no real statement and no screenshot with
account data". No labels: a label the repository lacks would only confuse the form.

## Risks / Trade-offs

- [GitHub reads issue forms from the default branch] → the link works once the change is merged
  to `main`; before that it opens a blank issue. The tasks check it after the merge.
- [A user without a GitHub account] → GitHub asks for a login; the README keeps its plain
  sentence about opening an issue.
- [MT940 detection misses an unusual layout] → such a file still gets the generic "not XML" line
  and a report; the report shows the extension, which tells the maintainer what to look at.
- [Clicking the link sends the report to GitHub] → it only holds kinds and counts (D4) and is
  shown in the form before the user submits; nothing is sent without the click.
