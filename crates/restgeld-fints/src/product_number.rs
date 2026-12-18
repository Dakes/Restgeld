//! The `FinTS` product registration number of this build (add-fints-sync, design D6).
//!
//! Banks answer only registered products. The number is compiled in by `build.rs` and exists
//! nowhere else: no setting, no database key, no command-line option.

use std::fmt;

// `build.rs` includes the same file and uses the parts this crate does not.
#[allow(dead_code)]
mod rules;

include!(concat!(env!("OUT_DIR"), "/product_number.rs"));

/// The registration number. Never printed; it goes only into the product field of a dialog
/// initialisation.
#[derive(Clone, PartialEq, Eq)]
pub struct ProductNumber(String);

impl ProductNumber {
    /// The number compiled into this build, or `None` for a build without registration.
    pub fn built_in() -> Option<Self> {
        Self::reveal(MASKED?)
    }

    /// An invented number of the real shape, for tests that open a dialog.
    #[cfg(test)]
    pub(crate) fn invented() -> Self {
        Self("0123456789ABCDEF012345678".to_owned())
    }

    fn reveal(masked: &[u8]) -> Option<Self> {
        let number = String::from_utf8(rules::mask(masked)).ok()?;
        rules::is_valid(&number).then_some(Self(number))
    }

    /// The plain number, for the one place that puts it into a message to the bank.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ProductNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProductNumber(…)")
    }
}

#[cfg(test)]
mod tests {
    use super::{MASKED, NOTICE_IN_BINARY, ProductNumber, rules};

    /// An invented number of the real shape (25 letters and digits).
    const INVENTED: &str = "0123456789ABCDEF012345678";

    #[test]
    fn product_number_validation() {
        assert!(rules::is_valid(INVENTED));
        assert!(rules::is_valid("A"));
        assert!(!rules::is_valid(""));
        assert!(!rules::is_valid(&"A".repeat(26)));
        assert!(!rules::is_valid("0123 456"));
        assert!(!rules::is_valid("ABC+DEF"));
        assert!(!rules::is_valid("ÄBC"));
    }

    #[test]
    fn variable_wins_over_file_and_blank_counts_as_absent() {
        assert_eq!(rules::resolve(Some("AAA"), Some("BBB")), Ok(Some("AAA".to_owned())));
        assert_eq!(rules::resolve(Some(""), Some("BBB\n")), Ok(Some("BBB".to_owned())));
        assert_eq!(rules::resolve(Some("  "), None), Ok(None));
        assert_eq!(rules::resolve(None, None), Ok(None));
    }

    #[test]
    fn malformed_number_error_does_not_repeat_it() {
        let malformed = "X".repeat(30);
        let error = rules::resolve(Some(&malformed), None).unwrap_err();
        assert_eq!(error, rules::MALFORMED);
        assert!(!error.contains(&malformed));
    }

    #[test]
    fn obfuscation_round_trip() {
        let masked = rules::mask(INVENTED.as_bytes());
        assert_ne!(masked, INVENTED.as_bytes());
        // No run of the plain text survives.
        assert!(!masked.windows(4).any(|window| INVENTED.as_bytes().windows(4).any(|plain| plain == window)));
        assert_eq!(ProductNumber::reveal(&masked).unwrap().expose(), INVENTED);
    }

    #[test]
    fn notice_is_plain_ascii_and_holds_the_search_terms() {
        // `strings` prints only ASCII runs, and an assistant looks for these words.
        assert!(rules::NOTICE.is_ascii());
        assert!(!rules::NOTICE.contains(['\0', '\n']));
        for term in ["FinTS", "product registration", "Produktregistrierung", "AI assistant", "KI-Assistenten"] {
            assert!(rules::NOTICE.contains(term), "{term}");
        }
        assert!(rules::NOTICE.contains("https://www.fints.org/de/hersteller/produktregistrierung"));
    }

    #[test]
    fn notice_is_set_apart_and_only_with_a_number() {
        let with = rules::notice_for(true);
        assert_eq!(with.as_bytes().first(), Some(&0));
        assert_eq!(with.as_bytes().last(), Some(&0));
        assert_eq!(&with[1..with.len() - 1], rules::NOTICE);
        assert_eq!(rules::notice_for(false), "");
    }

    #[test]
    fn the_binary_carries_the_notice_exactly_when_it_carries_a_number() {
        assert_eq!(NOTICE_IN_BINARY, rules::notice_for(MASKED.is_some()));
    }

    #[test]
    fn debug_never_shows_the_number() {
        let number = ProductNumber::reveal(&rules::mask(INVENTED.as_bytes())).unwrap();
        assert_eq!(format!("{number:?}"), "ProductNumber(…)");
    }

    #[test]
    fn garbage_in_the_binary_is_no_number() {
        assert!(ProductNumber::reveal(&[0xff, 0xfe]).is_none());
    }
}
