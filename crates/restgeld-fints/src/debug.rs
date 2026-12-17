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

/// CAMT elements whose text is a code of the standard, such as `BOOK` or `DBIT`.
const CODES: [&str; 3] = ["Cd", "CdtDbtInd", "Sts"];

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
/// outside quotes every word with 8 or more digits or a capital followed by small letters (a
/// name, an IBAN, an account number); element names after `<` or `/` stay. Such texts quote
/// values from the bank's answer.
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
    let mut before = ' ';
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_alphanumeric() {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            let digits = word.chars().filter(char::is_ascii_digit).count();
            let mut letters = word.chars();
            let named = letters.next().is_some_and(char::is_uppercase) && letters.any(char::is_lowercase);
            let element = matches!(before, '<' | '/');
            out.push_str(&if digits >= 8 || (named && !element) { shape(&word) } else { std::mem::take(&mut word) });
            word.clear();
        }
        out.push(c);
        before = c;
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
        let code = CODES.contains(&node.tag_name().name())
            && (2..=4).contains(&own_text.len())
            && own_text.chars().all(|c| c.is_ascii_uppercase());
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
    fn error_texts_lose_their_quoted_values_and_long_numbers() {
        assert_eq!(
            masked("entry 3: bad amount '1234,56': invalid digit"),
            "entry 3: bad amount '9+,9+': invalid digit"
        );
        assert_eq!(masked("unknown entity `Mustermann`"), "unknown entity `a+`");
        assert_eq!(masked("account 0532013000 at byte 120"), "account 9+ at byte 120");
        assert_eq!(masked("unclosed 'Erika 12"), "unclosed 'a+_9+");
        // Names and IBANs outside quotes too; element names and codes stay.
        assert_eq!(
            masked("entry 2 of Erika Mustermann DE89370400440532013000 ends inside <Ntry/NtryDtls> (HKCAZ)"),
            "entry 2 of a+ a+ a+9+ ends inside <Ntry/NtryDtls> (HKCAZ)"
        );
    }

    #[test]
    fn messages_show_structure_but_hide_login_pin_and_values() {
        let sent = b"HNHBK:1:3+000000000150+300+0+1'HKIDN:2:2+280:12345678+mustermann+0+0'\
            HKVVB:3:3+0+0+0+0123456789ABCDEF012345678+1.0'HNSHA:4:2+1++4711'\
            HIRMS:5:2:3+3040::Es liegen weitere Daten vor:Erika-7'\
            HIUPD:6:6:4+0532013000::280:12345678+DE89370400440532013000+Erika Mustermann'\
            HIXYZ:7:1+@5@ab:cd'HNHBS:8:1+1'";
        let text = message(sent).join("\n");
        for wanted in [
            "HKIDN:2:2+(hidden)",
            "HKVVB:3:3+(hidden)",
            "HNSHA:4:2+(hidden)",
            "HIRMS:5:2:3+3040::a+_a+_a+_a+_a+:a+-9",
            "a+_a+",
            "HIXYZ:7:1+@5@",
        ] {
            assert!(text.contains(wanted), "{wanted:?} missing in\n{text}");
        }
        for secret in ["mustermann", "4711", "0123456789ABCDEF", "Erika", "0532013000", "DE89", "weitere", "ab:cd"] {
            assert!(!text.contains(secret), "{secret:?} in\n{text}");
        }
    }

    #[test]
    fn camt_outline_names_paths_and_shapes() {
        let document = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"><BkToCstmrAcctRpt>
            <Rpt><Ntry><Amt Ccy="EUR">1234.56</Amt><Sts><Cd>BOOK</Cd></Sts></Ntry>
            <Ntry><Amt Ccy="EUR">7.10</Amt><Sts><Cd>PDNG</Cd></Sts><NtryDtls><TxDtls><RltdPties><Dbtr><Nm>Erika Mustermann</Nm></Dbtr></RltdPties></TxDtls></NtryDtls></Ntry></Rpt>
            </BkToCstmrAcctRpt></Document>"#;
        let text = camt_outline(document.as_bytes()).join("\n");
        for wanted in [
            "namespace urn:iso:std:iso:20022:tech:xsd:camt.052.001.08",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry x2",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/Amt x2: @Ccy=EUR | 9+.9+ | 9.9+",
            "Document/BkToCstmrAcctRpt/Rpt/Ntry/Sts/Cd x2: BOOK | PDNG",
            "Nm x1: a+_a+",
        ] {
            assert!(text.contains(wanted), "{wanted:?} missing in\n{text}");
        }
        for secret in ["Erika", "1234", "7.10"] {
            assert!(!text.contains(secret), "{secret:?} in\n{text}");
        }
        assert!(camt_outline(b"<Document><unclosed>").join("").starts_with("not XML"));
    }
}
