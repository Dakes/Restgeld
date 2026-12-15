//! Error messages for the user, in the UI language. The library's own text (English) follows in
//! parentheses only where it names the cause.

use restgeld_camt::CamtError;
use restgeld_store::StoreError;
use rust_i18n::t;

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
    }
}

/// A selected file or archive entry that could not be opened at all.
pub fn unreadable_file(detail: &str) -> String {
    t!("error.file.unreadable", detail = detail).into_owned()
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
        assert_eq!(unreadable_file("denied"), "Cannot read the file (denied).");
        Language::De.activate();
    }
}
