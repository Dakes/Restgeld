//! Error messages for the user, in the UI language. The library's own text (English) follows in
//! parentheses only where it names the cause.

use restgeld_camt::{CamtError, InputError, OtherFormat};
use restgeld_fints::BankError;
use restgeld_store::StoreError;
use rust_i18n::t;

use crate::banking::Failure;

/// A database error as shown in forms and the import report.
pub fn store_error(e: &StoreError) -> String {
    match e {
        StoreError::CreateDir { path, source } => {
            t!("error.store.create_dir", path = path.display(), detail = source).into_owned()
        }
        StoreError::WrongPassphrase => t!("unlock.wrong").into_owned(),
        StoreError::AlreadyExists(path) => t!("error.store.exists", path = path.display()).into_owned(),
        StoreError::Missing(path) => t!("error.store.missing", path = path.display()).into_owned(),
        StoreError::NotEncrypted => t!("error.store.not_encrypted").into_owned(),
        StoreError::AlreadyEncrypted => t!("error.store.already_encrypted").into_owned(),
        StoreError::AlreadyConnected => t!("error.store.already_connected").into_owned(),
        StoreError::PinNeedsEncryption => t!("error.store.pin_needs_encryption").into_owned(),
        StoreError::FormatFixed => t!("error.store.format_fixed").into_owned(),
        StoreError::FilledFromBank => t!("error.store.filled_from_bank").into_owned(),
        StoreError::HasFileBookings => t!("error.store.has_file_bookings").into_owned(),
        StoreError::Io(source) => t!("error.store.io", detail = source).into_owned(),
        StoreError::Sqlite(source) => t!("error.store.database", detail = source).into_owned(),
        StoreError::Migration(source) => t!("error.store.migration", detail = source).into_owned(),
        // Only the developer tools (`revert_db`, `check_import --db`) meet these, never the app.
        StoreError::NewerSchema { .. } | StoreError::RevertTarget { .. } | StoreError::OtherSchema { .. } => {
            t!("error.store.migration", detail = e).into_owned()
        }
    }
}

/// Why a statement file could not be read.
pub fn camt_error(e: &CamtError) -> String {
    match e {
        CamtError::NotXml(detail) => t!("error.camt.not_xml", detail = detail).into_owned(),
        CamtError::Unsupported(format) => t!("error.camt.unsupported", format = format).into_owned(),
        CamtError::Malformed(detail) => t!("error.camt.malformed", detail = detail).into_owned(),
        CamtError::UnknownCurrency(code) => t!("error.camt.unknown_currency", currency = code).into_owned(),
        CamtError::MixedCurrency { account, amount } => {
            t!("error.camt.mixed_currency", account = account, amount = amount).into_owned()
        }
        CamtError::OtherFormat(format) => other_format(*format),
    }
}

/// A format restgeld does not read, with what to export instead.
fn other_format(format: OtherFormat) -> String {
    match format {
        OtherFormat::Mt940 => t!("error.camt.mt940").into_owned(),
        OtherFormat::Pdf => t!("error.camt.pdf").into_owned(),
    }
}

/// Why a selected file gave no statement: a line for the error, and one for each format
/// recognised among the skipped entries of an archive.
pub fn input_error(e: &InputError) -> Vec<String> {
    match e {
        InputError::Unreadable { message, .. } => vec![t!("error.file.unreadable", detail = message).into_owned()],
        InputError::TooLarge { limit_mib } => vec![t!("error.file.too_large", n = limit_mib).into_owned()],
        InputError::BrokenArchive(detail) => vec![t!("error.file.broken_zip", detail = detail).into_owned()],
        InputError::NoStatements(skipped) if skipped.by_extension.is_empty() => {
            vec![t!("error.file.empty_zip").into_owned()]
        }
        InputError::NoStatements(skipped) => {
            let entries: Vec<String> = skipped
                .by_extension
                .iter()
                .map(|(ext, n)| match ext.as_str() {
                    "" => t!("error.file.skipped_no_extension", n = n).into_owned(),
                    ext => t!("error.file.skipped", n = n, ext = ext).into_owned(),
                })
                .collect();
            let mut lines = vec![t!("error.file.no_statements", skipped = entries.join(", ")).into_owned()];
            lines.extend(skipped.formats.iter().map(|format| other_format(*format)));
            lines
        }
    }
}

/// Why a connect or a fetch failed, in plain words, saying whether trying again makes sense
/// (bank-sync: Failures in plain words). Only an unknown refusal shows the bank's own text.
pub fn bank_failure(failure: &Failure) -> String {
    match failure {
        Failure::Bank(BankError::Bank { code, message }) if !message.is_empty() => {
            t!("bank.error.bank", message = message.trim_end_matches('.'), code = code).into_owned()
        }
        Failure::Bank(BankError::ApprovalRejected { code, .. }) => {
            t!("bank.error.approval_rejected", code = code).into_owned()
        }
        other => outcome(&other.key()).unwrap_or_default(),
    }
}

/// [`bank_failure`] after a fetch; a rejected PIN that was remembered is gone now.
pub fn bank_failure_after_fetch(failure: &Failure, pin_remembered: bool) -> String {
    let text = bank_failure(failure);
    if pin_remembered && *failure == Failure::Bank(BankError::PinRejected) {
        format!("{text} {}", t!("bank.error.pin_forgotten"))
    } else {
        text
    }
}

/// The text of a stored outcome key ([`Failure::key`], `cancelled`, `partial`); `None` for a
/// success.
pub fn outcome(key: &str) -> Option<String> {
    if key.is_empty() {
        return None;
    }
    if let Some(code) = key.strip_prefix("bank:") {
        return Some(t!("bank.error.bank_code", code = code).into_owned());
    }
    let text = match key {
        "cancelled" => t!("bank.outcome.cancelled"),
        "partial" => t!("bank.outcome.partial"),
        "no_registration" => t!("bank.error.no_registration"),
        "unknown_bank" => t!("bank.error.unknown_bank"),
        "not_registered" => t!("bank.error.not_registered"),
        "pin_rejected" => t!("bank.error.pin_rejected"),
        "locked" => t!("bank.error.locked"),
        "approval_rejected" => t!("bank.error.approval_rejected", code = "–"),
        "approval_timeout" => t!("bank.error.approval_timeout"),
        "unreachable" => t!("bank.error.unreachable"),
        "certificate" => t!("bank.error.certificate"),
        "unexpected" => t!("bank.error.unexpected"),
        "format_not_offered" => t!("bank.error.format_not_offered"),
        "incomplete" => t!("bank.error.incomplete"),
        "refused" => t!("bank.error.refused"),
        "other_account" => t!("bank.error.other_account"),
        "account_gone" => t!("bank.error.account_gone"),
        "file_bookings" => t!("error.store.has_file_bookings"),
        _ => t!("bank.error.internal"),
    };
    Some(text.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn errors_follow_the_ui_language() {
        let _lock = crate::i18n::locale_lock();
        Language::De.activate();
        assert_eq!(
            camt_error(&CamtError::UnknownCurrency("XAU".into())),
            "Die Datei ist in XAU, diese Währung kennt restgeld nicht."
        );
        assert_eq!(store_error(&StoreError::NotEncrypted), "Die Datenbank ist nicht verschlüsselt.");
        Language::En.activate();
        assert_eq!(
            camt_error(&CamtError::Unsupported("pain.001".into())),
            "Not a supported statement format (pain.001)."
        );
        assert_eq!(store_error(&StoreError::WrongPassphrase), "Wrong password");
        let denied = InputError::Unreadable { kind: std::io::ErrorKind::PermissionDenied, message: "denied".into() };
        assert_eq!(input_error(&denied), ["Cannot read the file (denied)."]);
        Language::De.activate();
    }

    // statement-import: Accepted inputs / ZIP without XML, Empty ZIP; Supported formats / ZIP of MT940 files
    #[test]
    fn archive_without_statements_says_what_it_held() {
        let _lock = crate::i18n::locale_lock();
        let skipped = restgeld_camt::Skipped {
            by_extension: vec![("mt940".into(), 12), (String::new(), 1)],
            formats: vec![OtherFormat::Mt940],
        };
        Language::De.activate();
        assert_eq!(
            input_error(&InputError::NoStatements(skipped.clone())),
            [
                "Kein Kontoauszug darin, den restgeld lesen kann. Übersprungen: 12 × .mt940, 1 × ohne Endung.",
                "restgeld kann MT940 nicht lesen. Wähle beim Export CAMT, bei manchen Banken heißt das nur „XML“.",
            ]
        );
        assert_eq!(input_error(&InputError::NoStatements(restgeld_camt::Skipped::default())), ["Das ZIP ist leer."]);
        Language::En.activate();
        assert_eq!(
            input_error(&InputError::NoStatements(skipped))[0],
            "No statement in it that restgeld can read. Skipped: 12 × .mt940, 1 × no extension."
        );
        assert_eq!(
            camt_error(&CamtError::OtherFormat(OtherFormat::Pdf)),
            "restgeld can't read PDF statements. Choose CAMT when exporting; some banks just call it “XML”."
        );
        Language::De.activate();
    }

    // bank-sync: Failures in plain words
    #[test]
    fn every_failure_kind_has_a_text_in_both_languages() {
        let _lock = crate::i18n::locale_lock();
        let failures = [
            BankError::NoRegistration,
            BankError::UnknownBank,
            BankError::NotRegistered,
            BankError::PinRejected,
            BankError::Locked,
            BankError::ApprovalRejected { code: "9942".into(), message: "TAN falsch".into() },
            BankError::ApprovalTimeout,
            BankError::Unreachable,
            BankError::Certificate,
            BankError::Unexpected,
            BankError::FormatNotOffered,
            BankError::Incomplete,
            BankError::Refused,
            BankError::Bank { code: "9010".into(), message: "Auftrag abgelehnt".into() },
            BankError::NothingPending,
            BankError::Internal,
        ]
        .into_iter()
        .map(Failure::Bank)
        .chain([Failure::OtherAccount, Failure::AccountGone, Failure::FileBookings]);
        for failure in failures {
            for language in [Language::De, Language::En] {
                language.activate();
                let text = bank_failure(&failure);
                assert!(!text.is_empty() && !text.contains("bank.error"), "{failure:?} in {language:?}: {text}");
                let stored = outcome(&failure.key()).unwrap();
                assert!(!stored.contains("bank.error"), "{failure:?} in {language:?}: {stored}");
            }
        }
        Language::De.activate();
        // The bank's own text with its code for a refusal restgeld has no text for.
        let refused = Failure::Bank(BankError::Bank { code: "9010".into(), message: "Auftrag abgelehnt.".into() });
        assert_eq!(bank_failure(&refused), "Die Bank hat abgelehnt: „Auftrag abgelehnt“ (Code 9010).");
        // Locked says that trying again does not help; unreachable that it may.
        assert!(bank_failure(&Failure::Bank(BankError::Locked)).contains("entsperrt"));
        assert!(bank_failure(&Failure::Bank(BankError::Unreachable)).contains("später"));
        assert_eq!(outcome(""), None);
        assert!(outcome("cancelled").unwrap().contains("abgebrochen"));
    }
}
