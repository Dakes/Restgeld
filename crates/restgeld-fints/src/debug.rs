//! The development build's detailed error log (feature `debug-log`, never in a release): every
//! message's segments with each value replaced by its shape, the outline of every CAMT
//! document, and error texts with quoted values shaped.
//!
//! A shape keeps only the kinds of characters, runs collapsed: "Erika 1234,56" becomes
//! "a+ 9+,9+", so neither a name nor an amount nor a length gets into the log. The segments that
//! carry the login name, the PIN or a TAN are hidden whole.

use crate::wire;

/// Segments whose values are hidden whole: the login name (`HKIDN`, and the key names of
/// `HNSHK` and `HNVSK`), the PIN and the TAN (`HNSHA`), and the product registration number
/// (`HKVVB`).
const HIDDEN: [&str; 5] = ["HKIDN", "HNSHK", "HNVSK", "HNSHA", "HKVVB"];

/// The ends of CAMT element paths whose text is a code of the standard that tells nothing about
/// the user: the entry's status (`BOOK`), credit or debit (`DBIT`), the bank transaction code
/// (`PMNT`, `RCDT`, `ESCT`) and the balance type (`CLBD`). Any other code, such as the purpose
/// `Purp/Cd` (`SALA`, `PENS`), tells what the user's money is and is shaped.
const CODE_PATHS: [&str; 7] = [
    "Ntry/Sts",
    "Ntry/Sts/Cd",
    "CdtDbtInd",
    "BkTxCd/Domn/Cd",
    "BkTxCd/Domn/Fmly/Cd",
    "BkTxCd/Domn/Fmly/SubFmlyCd",
    "Bal/Tp/CdOrPrtry/Cd",
];

/// The words of the error texts of the `FinTS` library (CAMT, MT940, answers) and of restgeld's
/// CAMT parser that `masked` keeps; it shapes any other word outside quotes.
const WORDS: [&str; 71] = [
    "a",
    "Acct",
    "Amt",
    "amount",
    "an",
    "answer",
    "at",
    "bad",
    "balance",
    "BkToCstmrAcctRpt",
    "BookgDt",
    "but",
    "byte",
    "camt",
    "CdtDbtInd",
    "closed",
    "count",
    "credit",
    "currency",
    "date",
    "debit",
    "Document",
    "document",
    "element",
    "empty",
    "end",
    "ends",
    "entity",
    "entry",
    "error",
    "expected",
    "field",
    "first",
    "format",
    "found",
    "holds",
    "in",
    "inside",
    "invalid",
    "is",
    "line",
    "malformed",
    "mark",
    "missing",
    "MT940",
    "neither",
    "no",
    "nor",
    "not",
    "of",
    "or",
    "out",
    "range",
    "reference",
    "root",
    "statement",
    "supported",
    "syntax",
    "tag",
    "text",
    "the",
    "transaction",
    "type",
    "unexpected",
    "unknown",
    "unreadable",
    "ValDt",
    "value",
    "with",
    "without",
    "XML",
];

/// Words of `WORDS` after which a number, one space away, counts places in the text (`entry 3`,
/// `MT940 line 12`, `at byte 120`) and stays.
const PLACES: [&str; 3] = ["byte", "entry", "line"];

/// The kinds of characters of `text`: `9` digits, `a` letters, `_` space; other characters as
/// they are; a run of the same kind once, marked `+`.
pub fn shape(text: &str) -> String {
    let mut out = String::new();
    let mut last: Option<char> = None;
    let mut run = false;
    for c in text.chars() {
        let kind = if c.is_numeric() {
            '9'
        } else if c.is_alphabetic() {
            'a'
        } else if c.is_whitespace() {
            '_'
        } else if c.is_ascii_punctuation() {
            c
        } else {
            '?'
        };
        if last == Some(kind) {
            if !run {
                out.push('+');
                run = true;
            }
        } else {
            out.push(kind);
            last = Some(kind);
            run = false;
        }
    }
    out
}

/// An error text of the library or a parser with every quoted part ('…', "…", `…`) shaped, and
/// outside quotes every word but the known words of such texts (`WORDS`), every number too but
/// a place right after `PLACES`. Such texts quote values from the bank's answer, and not always
/// in quotes (`&name;`).
pub fn masked(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(['\'', '"', '`']) {
        let quote = rest[start..].chars().next().unwrap_or('\'');
        let after = &rest[start + 1..];
        out.push_str(&unquoted(&rest[..start]));
        out.push(quote);
        // An unclosed quote: whatever follows it is shaped.
        let len = after.find(quote).unwrap_or(after.len());
        out.push_str(&shape(&after[..len]));
        if len == after.len() {
            return out;
        }
        out.push(quote);
        rest = &after[len + 1..];
    }
    out.push_str(&unquoted(rest));
    out
}

fn unquoted(text: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    // A word of `PLACES` and one space came just before the current word.
    let mut at_place = false;
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_alphanumeric() {
            word.push(c);
            continue;
        }
        let place = PLACES.contains(&word.as_str());
        if !word.is_empty() {
            let number = word.chars().all(|d| d.is_ascii_digit());
            let kept = WORDS.contains(&word.as_str()) || (at_place && number);
            out.push_str(&if kept { std::mem::take(&mut word) } else { shape(&word) });
            word.clear();
        }
        at_place = place && c == ' ';
        out.push(c);
    }
    out.pop();
    out
}

/// One line per segment of `message`, values shaped, and the outline of each CAMT document.
pub(crate) fn message(message: &[u8]) -> Vec<String> {
    let Ok(segments) = wire::segments(message) else { return vec!["(unreadable)".to_owned()] };
    let mut lines = Vec::new();
    for segment in segments {
        let name = segment.name();
        let Ok(elements) = segment.elements() else {
            lines.push(format!("{} (unreadable)", shape(name)));
            continue;
        };
        let mut parts = vec![header(elements.first().copied().unwrap_or_default())];
        if HIDDEN.contains(&name) {
            parts.push("(hidden)".to_owned());
        } else {
            for (at, element) in elements.iter().enumerate().skip(1) {
                parts.push(element_shape(name, at, element));
            }
        }
        lines.push(parts.join("+"));
        if name == "HICAZ" {
            for (at, kind) in [(3, "booked"), (4, "pending")] {
                let element = elements.get(at).copied().unwrap_or_default();
                for document in wire::binaries(element).unwrap_or_default() {
                    lines.push(format!("  {kind} CAMT document, {} bytes:", document.len()));
                    lines.extend(camt_outline(document).into_iter().map(|line| format!("    {line}")));
                }
            }
        }
    }
    lines
}

/// The segment header: name, number, version and reference, all names and digits.
fn header(element: &[u8]) -> String {
    let members = wire::members(element).unwrap_or_default();
    let kept: Vec<String> = members
        .iter()
        .map(|member| {
            let text = String::from_utf8_lossy(member);
            if text.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
                text.into_owned()
            } else {
                shape(&text)
            }
        })
        .collect();
    kept.join(":")
}

fn element_shape(segment: &str, at: usize, element: &[u8]) -> String {
    let members = wire::members(element).unwrap_or_default();
    let shown: Vec<String> = members
        .iter()
        .enumerate()
        .map(|(index, member)| {
            if member.first() == Some(&b'@') {
                let size = wire::binaries(member).ok().and_then(|found| found.first().map(|data| data.len()));
                return format!("@{}@", size.unwrap_or_default());
            }
            let text = String::from_utf8_lossy(member);
            // A return code and the element it refers to are numbers of the protocol.
            let code = matches!(segment, "HIRMG" | "HIRMS") && index < 2 && at > 0;
            if code && text.chars().all(|c| c.is_ascii_digit() || c == ',') { text.into_owned() } else { shape(&text) }
        })
        .collect();
    shown.join(":")
}

/// Each element path of a CAMT document once, with how often it occurs and the shapes of its
/// text (at most three), and the document's namespace, which names the camt version.
pub(crate) fn camt_outline(document: &[u8]) -> Vec<String> {
    let text = match std::str::from_utf8(document) {
        Ok(text) => text,
        Err(error) => return vec![format!("not UTF-8: {error}")],
    };
    let tree = match roxmltree::Document::parse(text) {
        Ok(tree) => tree,
        Err(error) => return vec![format!("not XML: {}", masked(&error.to_string()))],
    };
    let root = tree.root_element();
    let mut lines =
        vec![format!("namespace {}", root.tag_name().namespace().map_or_else(|| "none".to_owned(), namespace))];
    let mut paths: Vec<(String, usize, Vec<String>)> = Vec::new();
    for node in root.descendants().filter(roxmltree::Node::is_element) {
        let path: Vec<&str> =
            node.ancestors().filter(roxmltree::Node::is_element).map(|n| n.tag_name().name()).collect();
        let path = path.into_iter().rev().collect::<Vec<_>>().join("/");
        let mut shapes: Vec<String> =
            node.attributes().map(|a| format!("@{}={}", a.name(), attribute(a.name(), a.value()))).collect();
        let own_text: String = node.children().filter(roxmltree::Node::is_text).filter_map(|t| t.text()).collect();
        let own_text = own_text.trim();
        let code =
            code_path(&path) && (2..=4).contains(&own_text.len()) && own_text.chars().all(|c| c.is_ascii_uppercase());
        if code {
            shapes.push(own_text.to_owned());
        } else if !own_text.is_empty() {
            shapes.push(shape(own_text));
        }
        match paths.iter_mut().find(|(p, _, _)| *p == path) {
            Some((_, count, seen)) => {
                *count += 1;
                for shape in shapes {
                    if seen.len() < 3 && !seen.contains(&shape) {
                        seen.push(shape);
                    }
                }
            }
            None => paths.push((path, 1, shapes.into_iter().take(3).collect())),
        }
    }
    for (path, count, shapes) in paths {
        lines.push(format!("{path} x{count}{}{}", if shapes.is_empty() { "" } else { ": " }, shapes.join(" | ")));
    }
    lines
}

/// Whether `path` ends in one of the `CODE_PATHS`, whole element names only.
fn code_path(path: &str) -> bool {
    CODE_PATHS.iter().any(|end| path.strip_suffix(end).is_some_and(|rest| rest.is_empty() || rest.ends_with('/')))
}

/// The ISO 20022 namespace names the message version and is the same for everyone.
fn namespace(uri: &str) -> String {
    if uri.starts_with("urn:iso:std:iso:20022:tech:xsd:") { uri.to_owned() } else { shape(uri) }
}

/// A currency code is the same for everyone; any other value is shaped.
fn attribute(name: &str, value: &str) -> String {
    if name == "Ccy" && value.len() == 3 && value.chars().all(|c| c.is_ascii_uppercase()) {
        value.to_owned()
    } else {
        shape(value)
    }
}

#[cfg(test)]
mod tests {
    use super::{camt_outline, masked, message, shape};

    #[test]
    fn shapes_keep_kinds_of_characters_only() {
        assert_eq!(shape("Erika Mustermann"), "a+_a+");
        assert_eq!(shape("1234,56"), "9+,9+");
        assert_eq!(shape("DE89370400440532013000"), "a+9+");
        assert_eq!(shape("2026-12-15"), "9+-9+-9+");
        assert_eq!(shape("€"), "?");
    }

    #[test]
    fn error_texts_keep_their_known_words_only() {
        assert_eq!(
            masked("entry 3: bad amount '1234,56': invalid amount"),
            "entry 3: bad amount '9+,9+': invalid amount"
        );
        assert_eq!(masked("unknown entity `Mustermann`"), "unknown entity `a+`");
        assert_eq!(masked("unclosed 'Erika 12"), "a+ 'a+_9+");
        // Outside quotes every other word is shaped: names, IBANs, element names, segment names.
        assert_eq!(
            masked("entry 2 of Erika Mustermann DE89370400440532013000 ends inside <Ntry/NtryDtls> (HKCAZ)"),
            "entry 2 of a+ a+ a+9+ ends inside <a+/a+> (a+)"
        );
        // The library names an unknown entity without quotes, and a word in small letters or a
        // short number can be a login name, an account number or an amount.
        assert_eq!(masked("unknown entity &mustermann;"), "unknown entity &a+;");
        assert_eq!(
            masked("MT940 line 14 (:61:): invalid amount 4711 for erika"),
            "MT940 line 14 (:9+:): invalid amount 9+ a+ a+"
        );
        assert_eq!(
            masked("root element is <Erika>, expected <Document> (camt.052)"),
            "root element is <a+>, expected <Document> (camt.9+)"
        );
        // Only a number right after a word that counts places stays.
        assert_eq!(
            masked("XML error at byte 120: entry: 4711 line  12 byte 3a"),
            "XML error at byte 120: entry: 9+ line  9+ byte 9a"
        );
    }

    #[test]
    fn messages_show_structure_but_hide_login_pin_and_values() {
        let camt = "<Document><BkToCstmrAcctRpt><Rpt><Ntry><Amt Ccy=\"EUR\">2500.00</Amt><NtryDtls><TxDtls>\
            <Purp><Cd>PENS</Cd></Purp></TxDtls></NtryDtls></Ntry></Rpt></BkToCstmrAcctRpt></Document>";
        let sent = format!(
            "HNHBK:1:3+000000000150+300+0+1'HKIDN:2:2+280:12345678+mustermann+0+0'\
            HKVVB:3:3+0+0+0+0123456789ABCDEF012345678+1.0'HNSHA:4:2+1++4711'\
            HIRMS:5:2:3+3040::Es liegen weitere Daten vor:Erika-7'\
            HIUPD:6:6:4+0532013000::280:12345678+DE89370400440532013000+Erika Mustermann'\
            HIXYZ:7:1+@5@ab:cd'HICAZ:8:1:3+DE89370400440532013000:MUSTDEXXXXX+camt+@{}@{camt}'HNHBS:9:1+1'",
            camt.len()
        );
        let text = message(sent.as_bytes()).join("\n");
        let document = format!("booked CAMT document, {} bytes:", camt.len());
        for wanted in [
            "HKIDN:2:2+(hidden)",
            "HKVVB:3:3+(hidden)",
            "HNSHA:4:2+(hidden)",
            "HIRMS:5:2:3+3040::a+_a+_a+_a+_a+:a+-9",
            "a+_a+",
            "HIXYZ:7:1+@5@",
            document.as_str(),
            // The purpose code says what the money is (a pension here): shaped like any value.
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/NtryDtls/TxDtls/Purp/Cd x1: a+",
        ] {
            assert!(text.contains(wanted), "{wanted:?} missing in\n{text}");
        }
        for secret in [
            "mustermann",
            "4711",
            "0123456789ABCDEF",
            "Erika",
            "0532013000",
            "DE89",
            "weitere",
            "ab:cd",
            "PENS",
            "2500",
        ] {
            assert!(!text.contains(secret), "{secret:?} in\n{text}");
        }
    }

    #[test]
    fn camt_outline_names_paths_and_shapes() {
        let document = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"><BkToCstmrAcctRpt>
            <Rpt><Acct><Tp><Cd>CACC</Cd></Tp></Acct>
            <Bal><Tp><CdOrPrtry><Cd>CLBD</Cd></CdOrPrtry></Tp><CdtDbtInd>CRDT</CdtDbtInd></Bal>
            <Ntry><Amt Ccy="EUR">1234.56</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>
            <BkTxCd><Domn><Cd>PMNT</Cd><Fmly><Cd>RCDT</Cd><SubFmlyCd>ESCT</SubFmlyCd></Fmly></Domn></BkTxCd>
            <NtryDtls><TxDtls><Purp><Cd>SALA</Cd></Purp></TxDtls></NtryDtls></Ntry>
            <Ntry><Amt Ccy="EUR">7.10</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts><Cd>PDNG</Cd></Sts><NtryDtls><TxDtls><RltdPties><Dbtr><Nm>Erika Mustermann</Nm></Dbtr></RltdPties></TxDtls></NtryDtls></Ntry></Rpt>
            </BkToCstmrAcctRpt></Document>"#;
        let text = camt_outline(document.as_bytes()).join("\n");
        for wanted in [
            "namespace urn:iso:std:iso:20022:tech:xsd:camt.052.001.08",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry x2",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/Amt x2: @Ccy=EUR | 9+.9+ | 9.9+",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/Sts/Cd x2: BOOK | PDNG",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/CdtDbtInd x2: CRDT | DBIT",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/BkTxCd/Domn/Cd x1: PMNT",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/BkTxCd/Domn/Fmly/Cd x1: RCDT",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/BkTxCd/Domn/Fmly/SubFmlyCd x1: ESCT",
            "Document/BkToCstmrAcctRpt/Rpt/Bal/Tp/CdOrPrtry/Cd x1: CLBD",
            "Document/BkToCstmrAcctRpt/Rpt/Bal/CdtDbtInd x1: CRDT",
            // A code outside the list of protocol codes is shaped: the purpose tells it is a salary.
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/NtryDtls/TxDtls/Purp/Cd x1: a+",
            "Document/BkToCstmrAcctRpt/Rpt/Acct/Tp/Cd x1: a+",
            "Nm x1: a+_a+",
        ] {
            assert!(text.contains(wanted), "{wanted:?} missing in\n{text}");
        }
        for secret in ["Erika", "1234", "7.10", "SALA", "CACC"] {
            assert!(!text.contains(secret), "{secret:?} in\n{text}");
        }
        assert!(camt_outline(b"<Document><unclosed>").join("").starts_with("not XML"));
    }
}
