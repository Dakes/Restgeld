//! Turning what the user picked (XML files, ZIP archives) into documents (statement-import:
//! Accepted inputs). ZIPs are unpacked in memory; non-XML entries and nested ZIPs are skipped,
//! and an archive with nothing but those is reported with what it held.

use std::{
    fmt,
    io::{Cursor, Read},
    path::Path,
};

use crate::{CamtError, Statement, parse_document};

/// One XML document from the user's selection, parsed.
#[derive(Debug)]
pub struct InputDocument {
    /// File name of the XML (inside the archive, if any).
    pub file_name: String,
    /// Name of the ZIP it came from.
    pub archive_name: Option<String>,
    /// SHA-256 of the XML bytes, hex.
    pub sha256: String,
    pub result: Result<Vec<Statement>, CamtError>,
}

/// A selected file that could not be opened at all (unreadable, broken ZIP), or an archive
/// without a statement.
#[derive(Debug)]
pub struct InputFailure {
    pub file_name: String,
    pub error: InputError,
}

/// Why a selected file gave no document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputError {
    /// Reading failed; `message` is the system's.
    Unreadable {
        kind: std::io::ErrorKind,
        message: String,
    },
    TooLarge {
        limit_mib: u64,
    },
    /// The ZIP or one of its entries cannot be opened; the ZIP library's message.
    BrokenArchive(String),
    /// A ZIP without a single XML entry: what it held instead (nothing for an empty one).
    NoStatements(Skipped),
}

/// English, with the system's or the ZIP library's message: for developers and logs that mask
/// it, never for a report (those take the kind only).
impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { message, .. } => write!(f, "not readable: {message}"),
            Self::TooLarge { limit_mib } => write!(f, "larger than {limit_mib} MiB"),
            Self::BrokenArchive(message) => write!(f, "broken archive: {message}"),
            Self::NoStatements(skipped) if skipped.by_extension.is_empty() => f.write_str("empty archive"),
            Self::NoStatements(skipped) => {
                let entries: Vec<String> = skipped
                    .by_extension
                    .iter()
                    .map(
                        |(ext, n)| {
                            if ext.is_empty() { format!("{n} × no extension") } else { format!("{n} × .{ext}") }
                        },
                    )
                    .collect();
                let formats: Vec<String> = skipped.formats.iter().map(ToString::to_string).collect();
                write!(f, "no XML entry: {}", [entries, formats].concat().join(", "))
            }
        }
    }
}

/// The entries of an archive without statements.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    /// Lowercased extension (empty when there is none or it is not a short plain one) and how
    /// many entries have it, the most first.
    pub by_extension: Vec<(String, usize)>,
    /// The formats recognised among them.
    pub formats: Vec<OtherFormat>,
}

/// A statement format restgeld recognises but does not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum OtherFormat {
    Mt940,
    Pdf,
}

impl fmt::Display for OtherFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Mt940 => "MT940",
            Self::Pdf => "PDF",
        })
    }
}

/// How much of a file the format check looks at.
const SNIFF_BYTES: usize = 4096;

/// The format of a file restgeld does not read, by its content: a PDF, or an MT940 statement
/// (lines `:20:`, `:25:` and an opening balance `:60F:`/`:60M:`; lines end with CR LF, LF or
/// `@@`, and a SWIFT header may come first). The extension does not count: banks name MT940
/// files `.sta`, `.txt`, `.mt940` or `.940`.
pub fn other_format(bytes: &[u8]) -> Option<OtherFormat> {
    if bytes.starts_with(b"%PDF-") {
        return Some(OtherFormat::Pdf);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(SNIFF_BYTES)]).replace("@@", "\n");
    let (mut reference, mut account, mut opening) = (false, false, false);
    for line in head.lines() {
        let line = line.trim_start_matches('\u{feff}').trim_start();
        // `{1:…}{2:…}{4:` opens the text block of a SWIFT message.
        let line = line.rsplit("{4:").next().unwrap_or(line);
        reference |= line.starts_with(":20:");
        account |= line.starts_with(":25:");
        opening |= line.starts_with(":60F:") || line.starts_with(":60M:");
    }
    (reference && account && opening).then_some(OtherFormat::Mt940)
}

/// The extension of an entry name, lowercased, when it is a short plain one; otherwise empty.
fn extension(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    match base.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty() && (1..=10).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            ext.to_ascii_lowercase()
        }
        _ => String::new(),
    }
}

#[derive(Debug, Default)]
pub struct Inputs {
    pub documents: Vec<InputDocument>,
    pub failures: Vec<InputFailure>,
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    Sha256::digest(bytes).iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Decodes XML bytes using the BOM or the `encoding` of the XML declaration (GLS exports are
/// ISO-8859-1); UTF-8 when neither says otherwise.
pub fn decode_xml(bytes: &[u8]) -> Result<String, CamtError> {
    if let Some((enc, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, had_errors) = enc.decode_without_bom_handling(&bytes[bom_len..]);
        return if had_errors {
            Err(CamtError::NotXml(format!("invalid {}", enc.name())))
        } else {
            Ok(text.into_owned())
        };
    }
    let head = &bytes[..bytes.len().min(200)];
    let declared = head
        .windows(9)
        .position(|w| w == b"encoding=")
        .and_then(|i| {
            let rest = &head[i + 9..];
            let quote = *rest.first()?;
            let end = rest[1..].iter().position(|&b| b == quote)?;
            encoding_rs::Encoding::for_label(&rest[1..=end])
        })
        .unwrap_or(encoding_rs::UTF_8);
    // ISO-8859-1 labels map to windows-1252 in encoding_rs (a superset, as browsers do).
    let (text, _, had_errors) = declared.decode(bytes);
    if had_errors {
        return Err(CamtError::NotXml(format!("invalid {} text", declared.name())));
    }
    Ok(text.into_owned())
}

fn document(file_name: String, archive_name: Option<String>, bytes: &[u8]) -> InputDocument {
    let sha256 = sha256_hex(bytes);
    let result = match other_format(bytes) {
        Some(format) => Err(CamtError::OtherFormat(format)),
        None => decode_xml(bytes).and_then(|s| parse_document(&s)),
    };
    InputDocument { file_name, archive_name, sha256, result }
}

/// Statement exports are a few MB at most; the limits keep a bogus or hostile file (a ZIP bomb)
/// from filling the memory.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: u64 = 64 * 1024 * 1024;

/// Reads at most `limit` bytes; `None` when there is more.
fn read_limited(r: impl Read, limit: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    r.take(limit + 1).read_to_end(&mut buf)?;
    Ok((buf.len() as u64 <= limit).then_some(buf))
}

fn too_large(limit: u64) -> InputError {
    InputError::TooLarge { limit_mib: limit / (1024 * 1024) }
}

fn unreadable(e: &std::io::Error) -> InputError {
    InputError::Unreadable { kind: e.kind(), message: e.to_string() }
}

/// Reads every path; any mix of XML files and ZIP archives.
pub fn read_paths(paths: &[impl AsRef<Path>]) -> Inputs {
    let mut out = Inputs::default();
    for p in paths {
        let p = p.as_ref();
        match std::fs::File::open(p).and_then(|f| read_limited(f, MAX_FILE_BYTES)) {
            Ok(Some(bytes)) => add_bytes(&mut out, file_name(p), &bytes),
            Ok(None) => out.failures.push(InputFailure { file_name: file_name(p), error: too_large(MAX_FILE_BYTES) }),
            Err(e) => out.failures.push(InputFailure { file_name: file_name(p), error: unreadable(&e) }),
        }
    }
    out
}

/// Adds one selected file's bytes (an XML document or a ZIP archive).
pub fn add_bytes(out: &mut Inputs, name: String, bytes: &[u8]) {
    if !is_zip(bytes) {
        if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
            out.failures.push(InputFailure { file_name: name, error: too_large(MAX_DOCUMENT_BYTES) });
        } else {
            out.documents.push(document(name, None, bytes));
        }
        return;
    }
    let mut zip = match zip::ZipArchive::new(Cursor::new(bytes)) {
        Ok(z) => z,
        Err(e) => {
            out.failures.push(InputFailure { file_name: name, error: InputError::BrokenArchive(e.to_string()) });
            return;
        }
    };
    let failures_before = out.failures.len();
    let (mut xml_entries, mut skipped) = (0, Vec::new());
    for i in 0..zip.len() {
        let mut entry = match zip.by_index(i) {
            Ok(e) => e,
            Err(e) => {
                let error = InputError::BrokenArchive(e.to_string());
                out.failures.push(InputFailure { file_name: name.clone(), error });
                continue;
            }
        };
        let Ok(full_name) = entry.name().map(std::borrow::Cow::into_owned) else {
            let error = InputError::BrokenArchive("entry with unreadable name".into());
            out.failures.push(InputFailure { file_name: name.clone(), error });
            continue;
        };
        if !entry.is_file() {
            continue;
        }
        if !full_name.to_ascii_lowercase().ends_with(".xml") {
            skipped.push(i); // PDFs, nested ZIPs: skipped silently when the archive holds XML
            continue;
        }
        xml_entries += 1;
        let inner = full_name.rsplit('/').next().unwrap_or(&full_name).to_owned();
        match read_limited(&mut entry, MAX_DOCUMENT_BYTES) {
            Ok(Some(buf)) => out.documents.push(document(inner, Some(name.clone()), &buf)),
            Ok(None) => out
                .failures
                .push(InputFailure { file_name: format!("{name}/{inner}"), error: too_large(MAX_DOCUMENT_BYTES) }),
            Err(e) => out.failures.push(InputFailure { file_name: format!("{name}/{inner}"), error: unreadable(&e) }),
        }
    }
    if xml_entries == 0 && out.failures.len() == failures_before {
        let error = InputError::NoStatements(skipped_entries(&mut zip, &skipped));
        out.failures.push(InputFailure { file_name: name, error });
    }
}

/// What the skipped entries of an archive without XML are: their extensions and, from their
/// first bytes, the formats restgeld recognises.
fn skipped_entries(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, indices: &[usize]) -> Skipped {
    let mut skipped = Skipped::default();
    for &i in indices {
        let Ok(mut entry) = zip.by_index(i) else { continue };
        let ext = entry.name().map_or_default(|name| extension(&name));
        match skipped.by_extension.iter_mut().find(|(e, _)| *e == ext) {
            Some((_, count)) => *count += 1,
            None => skipped.by_extension.push((ext, 1)),
        }
        let mut head = Vec::with_capacity(SNIFF_BYTES);
        if (&mut entry).take(SNIFF_BYTES as u64).read_to_end(&mut head).is_ok()
            && let Some(format) = other_format(&head)
            && !skipped.formats.contains(&format)
        {
            skipped.formats.push(format);
        }
    }
    skipped.by_extension.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    skipped.formats.sort();
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The invented MT940 fixture with its lines joined by `end`.
    fn mt940(end: &str) -> String {
        include_str!("../tests/fixtures/invented.sta").lines().collect::<Vec<_>>().join(end)
    }

    // statement-import: Supported formats / Loose MT940 file
    #[test]
    fn mt940_is_recognised_with_any_line_ending() {
        for end in ["\r\n", "\n", "@@"] {
            assert_eq!(other_format(mt940(end).as_bytes()), Some(OtherFormat::Mt940), "{end:?}");
        }
        let swift = format!("{{1:F01MUSTDEFFAXXX0000000000}}{{2:I940MUSTDEFFXXXXN}}{{4:\r\n{}", mt940("\r\n"));
        assert_eq!(other_format(swift.as_bytes()), Some(OtherFormat::Mt940), "with a SWIFT header");
        let bom = format!("\u{feff}\r\n{}", mt940("\r\n"));
        assert_eq!(other_format(bom.as_bytes()), Some(OtherFormat::Mt940), "with a BOM and a blank line first");
        let umlauts = mt940("\r\n").replace("Stadtwerke", "Bäckerei");
        let (latin, _, _) = encoding_rs::WINDOWS_1252.encode(&umlauts);
        assert_eq!(other_format(&latin), Some(OtherFormat::Mt940), "ISO-8859-1 text");
        assert_eq!(other_format(b"%PDF-1.7\n%\xe2\xe3"), Some(OtherFormat::Pdf));
    }

    #[test]
    fn xml_csv_and_text_are_not_mt940() {
        let xml = include_str!("../tests/fixtures/gls_like_v08.xml");
        let csv = "Buchungstag;Betrag;Verwendungszweck\n01.12.2026;-85,00;Stadtwerke\n";
        let partial = ":20:STARTUMSE\n:86:nothing else\n";
        for text in [xml, csv, partial, "", "hello"] {
            assert_eq!(other_format(text.as_bytes()), None, "{text:.30}");
        }
    }

    #[test]
    fn extensions_are_short_and_plain_or_empty() {
        assert_eq!(extension("Umsaetze/2026-12.MT940"), "mt940");
        assert_eq!(extension("auszug.sta"), "sta");
        assert_eq!(extension("README"), "");
        assert_eq!(extension(".hidden"), "");
        assert_eq!(extension("DE00123456780000000001.Erika Mustermann"), "", "not plain");
        assert_eq!(extension("a.verylongextension"), "", "too long");
    }

    #[test]
    fn reading_stops_past_the_limit() {
        assert_eq!(read_limited(&b"12345"[..], 5).unwrap(), Some(b"12345".to_vec()));
        assert_eq!(read_limited(&b"123456"[..], 5).unwrap(), None);
        assert_eq!(read_limited(std::io::repeat(0), 1024).unwrap(), None, "an endless stream ends at the limit");
    }
}
