//! The bank directory: which bank code has which `FinTS` server (add-fints-sync, design D14).
//!
//! It is the copy of the Deutsche Kreditwirtschaft's list that the `FinTS` library compiles in,
//! and the only source of server addresses: a PIN can only go where this list says.

use std::sync::OnceLock;

/// One bank of the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bank {
    /// The 8-digit bank code (Bankleitzahl).
    pub blz: String,
    pub name: String,
    /// The PIN/TAN server address, always `https://`.
    pub url: String,
}

/// All banks, sorted by bank code.
pub fn banks() -> &'static [Bank] {
    static BANKS: OnceLock<Vec<Bank>> = OnceLock::new();
    BANKS.get_or_init(|| {
        let mut banks: Vec<Bank> = fints_client::all_banks()
            .into_iter()
            .map(|bank| Bank {
                blz: bank.blz.as_str().to_owned(),
                name: bank.name.as_str().trim().to_owned(),
                url: bank.url.as_str().to_owned(),
            })
            // The transport would refuse anything else; do not offer it in the first place.
            .filter(|bank| bank.url.starts_with("https://"))
            .collect();
        banks.sort_by(|a, b| a.blz.cmp(&b.blz));
        banks.dedup_by(|later, first| later.blz == first.blz);
        banks
    })
}

/// The bank with this bank code, if the directory has it.
pub fn lookup(blz: &str) -> Option<&'static Bank> {
    let banks = banks();
    banks.binary_search_by(|bank| bank.blz.as_str().cmp(blz)).ok().map(|index| &banks[index])
}

/// Banks whose name contains the query, or whose bank code starts with it when the query is
/// digits. Names that start with the query come first.
pub fn search(query: &str, limit: usize) -> Vec<&'static Bank> {
    search_in(banks(), query, limit)
}

fn search_in<'a>(banks: &'a [Bank], query: &str, limit: usize) -> Vec<&'a Bank> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let digits: String = query.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.chars().all(|c| c.is_ascii_digit()) {
        return banks.iter().filter(|bank| bank.blz.starts_with(&digits)).take(limit).collect();
    }
    let (mut first, mut rest) = (Vec::new(), Vec::new());
    for bank in banks {
        let name = bank.name.to_lowercase();
        if name.starts_with(&query) {
            first.push(bank);
        } else if name.contains(&query) {
            rest.push(bank);
        }
    }
    first.into_iter().chain(rest).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::{Bank, banks, lookup, search_in};

    fn invented() -> Vec<Bank> {
        let bank = |blz: &str, name: &str| Bank {
            blz: blz.to_owned(),
            name: name.to_owned(),
            url: "https://fints.musterbank.example/fints".to_owned(),
        };
        vec![
            bank("12345678", "Musterbank eG"),
            bank("12399999", "Sparkasse Musterstadt"),
            bank("87654321", "Volksbank Beispieltal"),
        ]
    }

    #[test]
    fn directory_lookup_and_search() {
        let banks = invented();
        let names =
            |query: &str| search_in(&banks, query, 10).iter().map(|bank| bank.name.as_str()).collect::<Vec<_>>();
        // A name that starts with the query comes before one that only contains it.
        assert_eq!(names("MUSTER"), ["Musterbank eG", "Sparkasse Musterstadt"]);
        assert_eq!(names("  volksbank "), ["Volksbank Beispieltal"]);
        assert_eq!(names("123"), ["Musterbank eG", "Sparkasse Musterstadt"]);
        assert_eq!(names("876 543 21"), ["Volksbank Beispieltal"]);
        assert_eq!(names(""), Vec::<&str>::new());
        assert_eq!(names("gibtesnicht"), Vec::<&str>::new());
        assert_eq!(search_in(&banks, "muster", 1).len(), 1);
    }

    #[test]
    fn directory_entries_are_https_with_8_digit_codes() {
        let banks = banks();
        assert!(banks.len() > 1000, "the library's directory is compiled in");
        for bank in banks {
            assert!(bank.blz.len() == 8 && bank.blz.bytes().all(|b| b.is_ascii_digit()), "{}", bank.blz);
            assert!(bank.url.starts_with("https://") && !bank.url.contains(char::is_whitespace), "{}", bank.blz);
            assert!(!bank.name.is_empty(), "{}", bank.blz);
        }
        assert!(banks.windows(2).all(|pair| pair[0].blz < pair[1].blz), "sorted, each bank code once");
        assert_eq!(lookup(&banks[0].blz), Some(&banks[0]));
        assert_eq!(lookup("00000000"), None);
    }
}
