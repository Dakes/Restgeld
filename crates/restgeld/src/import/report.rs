//! The problem report of an import (statement-import: Problem report): what the link to the
//! issue form fills in. It is built from kinds and counts only, never from a file name, an
//! account or a text of a file, so nothing personal can get in; the error texts the screen shows
//! can hold such values and stay out.

use restgeld_camt::{CamtError, InputError, OtherFormat};
use restgeld_store::StoreError;

use super::ImportResultRow;

/// The repository's new-issue form for import problems; `.github/ISSUE_TEMPLATE/import.yml`.
const ISSUE_FORM: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new?template=import.yml&report=");

/// More lines than this are summed up: GitHub takes URLs up to about 8 KB.
const MAX_LINES: usize = 20;

/// What kind of file a result line is about.
pub(crate) const ZIP: &str = "ZIP archive";
pub(crate) const FILE: &str = "file";

/// A file that gave no document.
pub(crate) fn input_error(e: &InputError) -> String {
    match e {
        InputError::Unreadable { kind, .. } => format!("not readable ({kind:?})"),
        InputError::TooLarge { limit_mib } => format!("larger than {limit_mib} MiB"),
        InputError::BrokenArchive(_) => "broken archive".to_owned(),
        InputError::NoStatements(skipped) if skipped.by_extension.is_empty() => "empty archive".to_owned(),
        InputError::NoStatements(skipped) => {
            let n: usize = skipped.by_extension.iter().map(|(_, n)| n).sum();
            let mut parts: Vec<String> = skipped
                .by_extension
                .iter()
                .map(|(ext, n)| if ext.is_empty() { format!("{n} × no extension") } else { format!("{n} × .{ext}") })
                .collect();
            parts.extend(skipped.formats.iter().map(OtherFormat::to_string));
            format!("no statement, {n} entries skipped ({})", parts.join(", "))
        }
    }
}

/// A document that could not be read. Only the namespace of an ISO 20022 document is told: it
/// names the message type and version.
pub(crate) fn camt_error(e: &CamtError) -> String {
    match e {
        CamtError::Unsupported(ns)
            if ns.strip_prefix("urn:iso:std:iso:20022:tech:xsd:").is_some_and(|rest| {
                !rest.is_empty() && rest.len() <= 32 && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
            }) =>
        {
            format!("{} ({ns})", e.kind())
        }
        e => e.kind().to_owned(),
    }
}

/// A statement the database refused.
pub(crate) fn store_error(e: &StoreError) -> &'static str {
    match e {
        StoreError::FilledFromBank => "account is filled from the bank as MT940 and takes no files",
        StoreError::HasFileBookings => "account holds file bookings and cannot be fetched as MT940",
        StoreError::Io(_) | StoreError::CreateDir { .. } => "file system error",
        StoreError::Migration(_) => "database migration error",
        _ => "database error",
    }
}

/// A statement in another currency than restgeld's setting.
pub(crate) const OTHER_CURRENCY: &str = "statement in another currency than restgeld is set to";
/// A statement in another currency than its account.
pub(crate) const ACCOUNT_CURRENCY: &str = "statement in another currency than its account";

/// The report for an import's result lines; `None` when no file failed. Fetched accounts stay
/// out: their failures have the bank's error log.
pub(crate) fn report(rows: &[ImportResultRow]) -> Option<String> {
    let mut lines: Vec<(String, usize)> = Vec::new();
    for row in rows.iter().filter(|row| !row.fetched && !row.problems.is_empty()) {
        let line = format!("{}: {}", row.what, row.problems.join("; "));
        match lines.iter_mut().find(|(seen, _)| *seen == line) {
            Some((_, n)) => *n += 1,
            None => lines.push((line, 1)),
        }
    }
    if lines.is_empty() {
        return None;
    }
    let (version, os, arch) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let mut out = vec![
        format!("restgeld {version} ({os} {arch}), file import"),
        "This report holds no file names, account names, amounts or texts from the files.".to_owned(),
    ];
    let more: usize = lines.iter().skip(MAX_LINES).map(|(_, n)| n).sum();
    for (line, n) in lines.into_iter().take(MAX_LINES) {
        out.push(if n == 1 { line } else { format!("{line} ({n} files)") });
    }
    if more > 0 {
        out.push(format!("and {more} more files"));
    }
    Some(out.join("\n"))
}

/// The address of the issue form with the report filled in.
pub(crate) fn issue_url(report: &str) -> String {
    use std::fmt::Write as _;
    let mut url = String::with_capacity(ISSUE_FORM.len() + report.len() * 3);
    url.push_str(ISSUE_FORM);
    for byte in report.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            let _ = write!(url, "%{byte:02X}");
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use restgeld_camt::Skipped;

    use super::*;

    fn failed(what: &'static str, problems: &[&str]) -> ImportResultRow {
        ImportResultRow {
            name: "DE00123456780000000001_Erika Mustermann.zip".into(),
            what,
            problems: problems.iter().map(|p| (*p).to_owned()).collect(),
            errors: vec!["DE00123456780000000001: Fehlerhafter Kontoauszug (invalid amount 4711,00)".into()],
            ..ImportResultRow::default()
        }
    }

    // statement-import: Problem report / No personal data in the report
    #[test]
    fn report_holds_kinds_not_file_data() {
        let malformed = CamtError::Malformed("Ntry 3: invalid amount 4711,00".into());
        let rows = [failed(FILE, &[&camt_error(&malformed)])];
        let report = report(&rows).unwrap();
        assert!(report.ends_with("\nfile: malformed statement"), "{report}");
        for private in ["DE00", "Erika", "4711", "Ntry"] {
            assert!(!report.contains(private), "{private} in {report}");
        }
        let header = report.lines().next().unwrap();
        assert!(header.starts_with(&format!("restgeld {} (", env!("CARGO_PKG_VERSION"))), "{header}");
    }

    // statement-import: Problem report / Link after a failed file
    #[test]
    fn report_names_the_skipped_entries() {
        let skipped = Skipped { by_extension: vec![("mt940".into(), 12)], formats: vec![OtherFormat::Mt940] };
        let line = input_error(&InputError::NoStatements(skipped));
        assert_eq!(line, "no statement, 12 entries skipped (12 × .mt940, MT940)");
        assert_eq!(input_error(&InputError::NoStatements(Skipped::default())), "empty archive");
        let pain = CamtError::Unsupported("urn:iso:std:iso:20022:tech:xsd:pain.001.001.09".into());
        assert_eq!(
            camt_error(&pain),
            "not a supported statement format (urn:iso:std:iso:20022:tech:xsd:pain.001.001.09)"
        );
        let other = CamtError::Unsupported("urn:example:Erika Mustermann".into());
        assert_eq!(camt_error(&other), "not a supported statement format");
    }

    #[test]
    fn report_merges_and_caps_lines() {
        let mut rows = vec![failed(ZIP, &["empty archive"]); 3];
        rows.extend((0..30).map(|i| {
            let mut row = failed(FILE, &["not XML"]);
            row.problems.push(format!("larger than {i} MiB"));
            row
        }));
        let mut ok = failed(FILE, &[]);
        ok.read = 5;
        let mut fetched = failed(FILE, &["database error"]);
        fetched.fetched = true;
        rows.extend([ok, fetched]);
        let report = report(&rows).unwrap();
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[2], "ZIP archive: empty archive (3 files)");
        assert_eq!(lines.len(), 2 + MAX_LINES + 1);
        assert_eq!(lines.last(), Some(&"and 11 more files"));
        assert!(!report.contains("database error"), "fetched accounts stay out");
        assert_eq!(super::report(&[failed(FILE, &[])]), None);
    }

    #[test]
    fn issue_url_encodes_the_report() {
        let url = issue_url("a b&c#d\nä/=?");
        assert_eq!(
            url,
            "https://github.com/Dakes/Restgeld/issues/new?template=import.yml&report=a%20b%26c%23d%0A%C3%A4%2F%3D%3F"
        );
        let rows: Vec<ImportResultRow> = (0..40)
            .map(|i| failed(ZIP, &[&format!("no statement, {i} entries skipped (12 × .mt940, 3 × .pdf, MT940, PDF)")]))
            .collect();
        assert!(issue_url(&report(&rows).unwrap()).len() < 8000);
    }
}
