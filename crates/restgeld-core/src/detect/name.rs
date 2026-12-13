//! Name normalisation (recurrence-detection: Name normalisation).
//!
//! [`normalise_name`] builds the comparison form used in series keys; [`display_name`] keeps the
//! original spelling and only trims legal forms and branch numbers for the UI.

/// Legal forms dropped from names, as normalised tokens. `ek` is "e.K.", `ev` "e.V.", `bv` "B.V.":
/// runs of single letters are joined before the lookup.
const LEGAL_FORMS: &[&str] = &[
    "gmbh",
    "mbh",
    "ag",
    "kg",
    "kgaa",
    "se",
    "ek",
    "ohg",
    "co",
    "ug",
    "haftungsbeschraenkt",
    "gbr",
    "ev",
    "ltd",
    "inc",
    "llc",
    "plc",
    "bv",
    "sarl",
];

/// Words that introduce a branch or store number ("Filiale 1234", "Fil. Nr. 17").
const BRANCH_WORDS: &[&str] = &["filiale", "fil", "filialnr", "nr", "nummer"];

/// Comparison form of a counterparty name: lowercase, German umlauts folded (`ä` → `ae`,
/// `ß` → `ss`, so SEPA-transliterated spellings match), everything after `//` (card location
/// suffix) cut, apostrophes removed, other punctuation turned into spaces, runs of single letters
/// joined (`e. K.` → `ek`, `H&M` → `hm`), then legal forms, branch words and branch or store
/// numbers (all-digit tokens, or tokens with three or more digits) dropped and spaces collapsed.
///
/// Short alphanumeric brands such as `o2` survive. The result may be empty (e.g. for `"GmbH"`).
pub fn normalise_name(raw: &str) -> String {
    let head = raw.split("//").next().unwrap_or("");
    let mut folded = String::with_capacity(head.len());
    for c in head.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => folded.push_str("ae"),
            'ö' => folded.push_str("oe"),
            'ü' => folded.push_str("ue"),
            'ß' => folded.push_str("ss"),
            '\'' | '’' | '`' | '´' => {}
            c if c.is_alphanumeric() => folded.push(c),
            _ => folded.push(' '),
        }
    }
    let tokens = join_single_letters(folded.split_whitespace().map(str::to_owned));
    tokens.into_iter().filter(|t| !is_noise(t)).collect::<Vec<_>>().join(" ")
}

/// Name for the UI: the original spelling with everything after `//`, legal forms, branch words,
/// branch numbers and trailing connectors (`&`, `+`, `und`) removed. Falls back to the trimmed
/// input when nothing would be left.
pub fn display_name(raw: &str) -> String {
    let head = raw.split("//").next().unwrap_or("").trim();
    let words: Vec<&str> = head.split_whitespace().collect();
    let mut kept: Vec<&str> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        if is_single_letter(&word_key(words[i])) {
            let mut j = i;
            let mut combined = String::new();
            while j < words.len() {
                let key = word_key(words[j]);
                if !is_single_letter(&key) {
                    break;
                }
                combined.push_str(&key);
                j += 1;
            }
            if !LEGAL_FORMS.contains(&combined.as_str()) {
                kept.extend_from_slice(&words[i..j]);
            }
            i = j;
            continue;
        }
        if !is_noise(&word_key(words[i])) {
            kept.push(words[i]);
        }
        i += 1;
    }
    while kept.last().is_some_and(|w| {
        let key = word_key(w);
        key.is_empty() || key == "und"
    }) {
        kept.pop();
    }
    let out = kept.join(" ");
    let out = out.trim_end_matches([',', ';', ':', '-', '/']).trim();
    if out.is_empty() { head.to_owned() } else { out.to_owned() }
}

/// The merchant part of a card remittance line: the text before the `//` location suffix.
pub fn remittance_merchant(remittance: &str) -> &str {
    remittance.split("//").next().unwrap_or("").trim()
}

/// Lowercase alphanumeric characters of one word, umlauts folded like [`normalise_name`].
fn word_key(word: &str) -> String {
    let mut key = String::with_capacity(word.len());
    for c in word.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => key.push_str("ae"),
            'ö' => key.push_str("oe"),
            'ü' => key.push_str("ue"),
            'ß' => key.push_str("ss"),
            c if c.is_alphanumeric() => key.push(c),
            _ => {}
        }
    }
    key
}

fn is_single_letter(token: &str) -> bool {
    let mut chars = token.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if c.is_alphabetic())
}

/// Joins runs of single-letter tokens: `["e", "k"]` → `["ek"]`.
fn join_single_letters(tokens: impl Iterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut run = String::new();
    for token in tokens {
        if is_single_letter(&token) {
            run.push_str(&token);
        } else {
            if !run.is_empty() {
                out.push(std::mem::take(&mut run));
            }
            out.push(token);
        }
    }
    if !run.is_empty() {
        out.push(run);
    }
    out
}

fn is_noise(token: &str) -> bool {
    LEGAL_FORMS.contains(&token) || BRANCH_WORDS.contains(&token) || is_number_like(token)
}

/// Branch or store numbers: all digits, or at least three digits (`r1234`), but not `o2`.
fn is_number_like(token: &str) -> bool {
    let digits = token.chars().filter(char::is_ascii_digit).count();
    !token.is_empty() && (digits == token.chars().count() || digits >= 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_real_looking_names() {
        let cases = [
            ("REWE Markt GmbH Filiale 1234//Berlin/DE", "rewe markt"),
            ("REWE MARKT GMBH 0815", "rewe markt"),
            ("Stadtwerke München GmbH", "stadtwerke muenchen"),
            ("STADTWERKE MUENCHEN GMBH", "stadtwerke muenchen"),
            ("Bäckerei Schmidt e.K.", "baeckerei schmidt"),
            ("Baeckerei Schmidt e. K.", "baeckerei schmidt"),
            ("Müller GmbH & Co. KG", "mueller"),
            ("Allianz SE", "allianz"),
            ("Deutsche Telekom AG", "deutsche telekom"),
            ("Schulz OHG", "schulz"),
            ("Netflix International B.V.", "netflix international"),
            ("dm-drogerie markt GmbH + Co. KG", "dm drogerie markt"),
            ("  Spotify   GmbH ", "spotify"),
            ("Amazon.de", "amazon de"),
            ("AMAZON DE", "amazon de"),
            ("McDonald's", "mcdonalds"),
            ("H&M Hennes & Mauritz", "hm hennes mauritz"),
            ("ARAL Station 123456//Hamburg", "aral station"),
            ("O2 Germany", "o2 germany"),
            ("Landeshauptstadt München Kasse 0123", "landeshauptstadt muenchen kasse"),
            ("EDEKA Center Filiale Nr. 17", "edeka center"),
            ("Straßenbahn Verein e.V.", "strassenbahn verein"),
            ("Musterfirma UG (haftungsbeschränkt)", "musterfirma"),
            ("ALDI SUED R1234", "aldi sued"),
            ("GmbH", ""),
            ("", ""),
        ];
        for (raw, expected) in cases {
            assert_eq!(normalise_name(raw), expected, "{raw:?}");
        }
    }

    #[test]
    fn supermarket_branches_share_a_key() {
        assert_eq!(normalise_name("REWE Markt GmbH Filiale 1234//Berlin/DE"), normalise_name("REWE MARKT GMBH 0815"));
    }

    #[test]
    fn display_names_keep_spelling_and_drop_legal_forms() {
        let cases = [
            ("Stadtwerke München GmbH", "Stadtwerke München"),
            ("Müller GmbH & Co. KG", "Müller"),
            ("Bäckerei Schmidt e. K.", "Bäckerei Schmidt"),
            ("REWE Markt GmbH Filiale 1234//Berlin/DE", "REWE Markt"),
            ("Netflix International B.V.", "Netflix International"),
            ("H&M Hennes & Mauritz", "H&M Hennes & Mauritz"),
            ("GmbH", "GmbH"),
        ];
        for (raw, expected) in cases {
            assert_eq!(display_name(raw), expected, "{raw:?}");
        }
    }

    #[test]
    fn remittance_merchant_cuts_location() {
        assert_eq!(remittance_merchant(" SPOTIFY GMBH//Stockholm/SE "), "SPOTIFY GMBH");
        assert_eq!(remittance_merchant("Miete November"), "Miete November");
    }
}
