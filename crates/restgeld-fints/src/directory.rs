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

/// The banks that fit what the user typed into the bank search:
/// - nothing: every bank, in name order;
/// - only digits, also in groups as in an IBAN: the banks whose bank code holds them anywhere,
///   those that start with them first, then the names that hold them, each in bank code order;
/// - otherwise every word must stand in the name, in any order, case and umlauts aside ("a"
///   finds "ä"); a word of digits may stand in the bank code instead. The names that start with
///   the first word come first, then name order. Only when no bank fits that way do words of 5
///   or more letters fit with a typo (2 from 9 letters on), the fewest typos first; two swapped
///   letters count as one typo.
pub fn search(query: &str) -> Vec<&'static Bank> {
    search_in(banks(), query)
}

/// [`search`] over another list of banks sorted by bank code, such as the invented ones of tests
/// and the demo.
pub fn search_in<'a>(banks: &'a [Bank], query: &str) -> Vec<&'a Bank> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let code = words.concat();
    if !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()) {
        return by_code(banks, &code);
    }
    let names: Vec<String> = banks.iter().map(|bank| fold(&bank.name)).collect();
    // Typos only count when nothing fits as typed: "Sparda" would find every "Sparka(sse)".
    let found = by_name(banks, &names, &words, false);
    if found.is_empty() { by_name(banks, &names, &words, true) } else { found }
}

fn by_code<'a>(banks: &'a [Bank], code: &str) -> Vec<&'a Bank> {
    let mut found: Vec<_> = banks
        .iter()
        .filter_map(|bank| {
            let rank = if bank.blz.starts_with(code) {
                0
            } else if bank.blz.contains(code) {
                1
            } else if fold(&bank.name).contains(code) {
                2
            } else {
                return None;
            };
            Some((rank, bank))
        })
        .collect();
    // Stable, so each rank keeps the bank code order of `banks`.
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, bank)| bank).collect()
}

/// `names` are the folded names of `banks`.
fn by_name<'a>(banks: &'a [Bank], names: &[String], words: &[&str], typos: bool) -> Vec<&'a Bank> {
    let mut found: Vec<_> = banks
        .iter()
        .zip(names)
        .filter_map(|(bank, name)| {
            let cost = words.iter().map(|word| word_cost(word, name, &bank.blz, typos)).sum::<Option<usize>>()?;
            let first = words.first().is_some_and(|word| name.starts_with(word));
            Some(((cost, !first), name, bank))
        })
        .collect();
    // Equal names, such as the branches of one bank, stay in bank code order.
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)).then_with(|| a.2.blz.cmp(&b.2.blz)));
    found.into_iter().map(|(_, _, bank)| bank).collect()
}

/// The typos `word` needs to stand in the folded `name` (0 when it stands there as typed), or
/// `None` when it does not fit; a word of digits may stand in the bank code, but never with typos.
fn word_cost(word: &str, name: &str, blz: &str, typos: bool) -> Option<usize> {
    let digits = word.bytes().all(|b| b.is_ascii_digit());
    if name.contains(word) || (digits && blz.contains(word)) {
        return Some(0);
    }
    let allowed = match word.chars().count() {
        0..=4 => 0,
        5..=8 => 1,
        _ => 2,
    };
    if !typos || digits || allowed == 0 {
        return None;
    }
    let found = fewest_typos(word, name);
    (found <= allowed).then_some(found)
}

/// The fewest typos (a letter added, dropped, changed, or two neighbours swapped) that turn some
/// part of `text` into `word`: the edit distance of Sellers, where the part may start and end
/// anywhere, with swaps as in the optimal string alignment distance.
fn fewest_typos(word: &str, text: &str) -> usize {
    let word: Vec<char> = word.chars().collect();
    let len = word.len();
    // One column per letter of `text`: `now[i]` is the fewest typos for the first `i` letters of
    // `word` ending at this letter. Index 0 is never written and stays 0: a part may start anywhere.
    let start: Vec<usize> = (0..=len).collect();
    let (mut before, mut last, mut now) = (start.clone(), start, vec![0; len + 1]);
    let mut previous = None;
    let mut best = len;
    for letter in text.chars() {
        for i in 1..=len {
            let mut typos = (last[i - 1] + usize::from(word[i - 1] != letter)).min(last[i] + 1).min(now[i - 1] + 1);
            if i > 1 && previous == Some(word[i - 1]) && letter == word[i - 2] {
                typos = typos.min(before[i - 2] + 1);
            }
            now[i] = typos;
        }
        best = best.min(now[len]);
        previous = Some(letter);
        std::mem::swap(&mut before, &mut last);
        std::mem::swap(&mut last, &mut now);
    }
    best
}

/// The name as the list sorts and the search compares it: case does not count, and umlauts count
/// as their vowel (DIN 5007-1), so "Ärztebank" stands under A.
fn fold(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => key.push('a'),
            'ö' => key.push('o'),
            'ü' => key.push('u'),
            'ß' => key.push_str("ss"),
            c => key.push(c),
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::{Bank, banks, lookup, search, search_in};

    fn invented() -> Vec<Bank> {
        let bank = |blz: &str, name: &str| Bank {
            blz: blz.to_owned(),
            name: name.to_owned(),
            url: "https://fints.musterbank.example/fints".to_owned(),
        };
        vec![
            bank("10000000", "Testbank 2345"),
            bank("12300000", "Musterbank eG"),
            bank("12345678", "Musterbank eG"),
            bank("12399999", "Sparkasse Musterstadt"),
            bank("55500000", "Ärztebank Beispielstadt"),
            bank("87654321", "Volksbank Beispieltal"),
        ]
    }

    const NONE: [&str; 0] = [];

    fn codes(query: &str) -> Vec<String> {
        search_in(&invented(), query).iter().map(|bank| bank.blz.clone()).collect()
    }

    // bank-connection: Bank search / Before typing, Search by name; Bank search matching / Several words
    #[test]
    fn search_by_name() {
        // Every bank by name, "Ä" under A, the same name by bank code.
        assert_eq!(codes(""), ["55500000", "12300000", "12345678", "12399999", "10000000", "87654321"]);
        assert_eq!(codes("beispiel"), ["55500000", "87654321"]);
        // A name that starts with the first word comes before one that only holds it.
        assert_eq!(codes("MUSTER"), ["12300000", "12345678", "12399999"]);
        assert_eq!(codes("  volksbank "), ["87654321"]);
        // Every word must stand in the name, in any order; a word of digits also in the code.
        assert_eq!(codes("tal beispiel"), ["87654321"]);
        assert_eq!(codes("beispiel bank"), ["55500000", "87654321"]);
        assert_eq!(codes("musterbank 345"), ["12345678"]);
        assert_eq!(codes("testbank 2345"), ["10000000"]);
        for umlaut in ["ärzte", "ARZTE", "Ärztebank"] {
            assert_eq!(codes(umlaut), ["55500000"], "{umlaut}");
        }
        assert_eq!(codes("gibtesnicht"), NONE);
    }

    // bank-connection: Bank search / Search by bank code; Bank search matching / Part of a bank code
    #[test]
    fn search_by_bank_code_finds_the_digits_anywhere() {
        assert_eq!(codes("87654321"), ["87654321"]);
        assert_eq!(codes("876 543 21"), ["87654321"], "in groups as in an IBAN");
        assert_eq!(codes("4321"), ["87654321"], "at the end");
        assert_eq!(codes("0000"), ["10000000", "12300000", "55500000"]);
        // Codes that start with the digits first, then the other codes, then names.
        assert_eq!(codes("5"), ["55500000", "12345678", "87654321", "10000000"]);
        assert_eq!(codes("12345679"), NONE, "no typos in a bank code");
    }

    // bank-connection: Bank search matching / Typo, Typed correctly
    #[test]
    fn search_forgives_typos_only_when_nothing_fits_as_typed() {
        assert_eq!(codes("musterbnak"), ["12300000", "12345678"]);
        assert_eq!(codes("sparkase"), ["12399999"]);
        // Two swapped letters are one typo, so a 6-letter word may have them.
        assert_eq!(codes("musetr"), ["12300000", "12345678", "12399999"]);
        assert_eq!(codes("aerztebank"), ["55500000"]);
        // The fewest typos first, whatever the name order: "beispieltal" needs 1, "beispielstadt" 2.
        assert_eq!(codes("beispieltl"), ["87654321", "55500000"]);
        // "beispielstadt" is 2 typos from "beispieltal" too, but a name holds it as typed.
        assert_eq!(codes("beispieltal"), ["87654321"]);
        // Short words must fit as typed: too many names are one letter away.
        assert_eq!(codes("bnak"), NONE);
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
        assert_eq!(search("").len(), banks.len(), "the empty search lists every bank");
    }
}
