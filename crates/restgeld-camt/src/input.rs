//! Turning what the user picked (XML files, ZIP archives) into documents (statement-import:
//! Accepted inputs). ZIPs are unpacked in memory; non-XML entries and nested ZIPs are skipped.

use std::{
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

/// A selected file that could not be opened at all (unreadable, broken ZIP).
#[derive(Debug)]
pub struct InputFailure {
    pub file_name: String,
    pub error: String,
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
    let result = decode_xml(bytes).and_then(|s| parse_document(&s));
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

fn too_large(limit: u64) -> String {
    format!("larger than {} MiB", limit / (1024 * 1024))
}

/// Reads every path; any mix of XML files and ZIP archives.
pub fn read_paths(paths: &[impl AsRef<Path>]) -> Inputs {
    let mut out = Inputs::default();
    for p in paths {
        let p = p.as_ref();
        match std::fs::File::open(p).and_then(|f| read_limited(f, MAX_FILE_BYTES)) {
            Ok(Some(bytes)) => add_bytes(&mut out, file_name(p), &bytes),
            Ok(None) => out.failures.push(InputFailure { file_name: file_name(p), error: too_large(MAX_FILE_BYTES) }),
            Err(e) => out.failures.push(InputFailure { file_name: file_name(p), error: e.to_string() }),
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
            out.failures.push(InputFailure { file_name: name, error: e.to_string() });
            return;
        }
    };
    for i in 0..zip.len() {
        let mut entry = match zip.by_index(i) {
            Ok(e) => e,
            Err(e) => {
                out.failures.push(InputFailure { file_name: name.clone(), error: e.to_string() });
                continue;
            }
        };
        let Ok(full_name) = entry.name().map(std::borrow::Cow::into_owned) else {
            out.failures.push(InputFailure { file_name: name.clone(), error: "entry with unreadable name".into() });
            continue;
        };
        if !entry.is_file() || !full_name.to_ascii_lowercase().ends_with(".xml") {
            continue; // PDFs, nested ZIPs, folders: skipped silently
        }
        let inner = full_name.rsplit('/').next().unwrap_or(&full_name).to_owned();
        match read_limited(&mut entry, MAX_DOCUMENT_BYTES) {
            Ok(Some(buf)) => out.documents.push(document(inner, Some(name.clone()), &buf)),
            Ok(None) => out
                .failures
                .push(InputFailure { file_name: format!("{name}/{inner}"), error: too_large(MAX_DOCUMENT_BYTES) }),
            Err(e) => out.failures.push(InputFailure { file_name: format!("{name}/{inner}"), error: e.to_string() }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_stops_past_the_limit() {
        assert_eq!(read_limited(&b"12345"[..], 5).unwrap(), Some(b"12345".to_vec()));
        assert_eq!(read_limited(&b"123456"[..], 5).unwrap(), None);
        assert_eq!(read_limited(std::io::repeat(0), 1024).unwrap(), None, "an endless stream ends at the limit");
    }
}
