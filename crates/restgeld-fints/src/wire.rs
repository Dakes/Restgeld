//! Reading `FinTS` 3.0 messages as they travel (add-fints-sync, design D3 and D4).
//!
//! The transport looks into every message: outgoing ones to enforce the read-only allow-list,
//! answers to take the raw CAMT documents and to count what the bank really sent. Syntax: a
//! segment ends with `'`, data elements are separated by `+`, group members by `:`, `?` escapes
//! the next character, and `@len@` starts `len` bytes of binary data.

/// A message that does not follow the syntax. Carries no message content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Malformed {
    #[error("a binary block is longer than the message")]
    Binary,
    #[error("the message does not end with a segment terminator")]
    Unterminated,
    #[error("a segment has no name")]
    Name,
}

/// If a binary block starts at `at` (`@len@`), the range of its data.
fn binary_at(bytes: &[u8], at: usize) -> Option<Result<std::ops::Range<usize>, Malformed>> {
    if bytes.get(at) != Some(&b'@') {
        return None;
    }
    let digits = bytes[at + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || bytes.get(at + 1 + digits) != Some(&b'@') {
        return None;
    }
    let start = at + digits + 2;
    let length: usize = std::str::from_utf8(&bytes[at + 1..at + 1 + digits]).ok()?.parse().ok()?;
    Some(match start.checked_add(length) {
        Some(end) if end <= bytes.len() => Ok(start..end),
        _ => Err(Malformed::Binary),
    })
}

/// Splits at unescaped `separator`s, never inside a binary block. A binary block can only
/// start a data element or a group member.
fn split(bytes: &[u8], separator: u8) -> Result<Vec<&[u8]>, Malformed> {
    let (mut parts, mut start, mut at) = (Vec::new(), 0, 0);
    let mut member_start = true;
    while at < bytes.len() {
        if member_start && let Some(binary) = binary_at(bytes, at) {
            at = binary?.end;
            member_start = false;
            continue;
        }
        let byte = bytes[at];
        if byte == b'?' {
            at += 2;
            member_start = false;
            continue;
        }
        if byte == separator {
            parts.push(&bytes[start..at]);
            start = at + 1;
        }
        member_start = matches!(byte, b'+' | b':' | b'\'');
        at += 1;
    }
    parts.push(&bytes[start..bytes.len().min(at.max(start))]);
    Ok(parts)
}

/// One segment, without its terminator.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Segment<'a>(&'a [u8]);

impl<'a> Segment<'a> {
    /// The segment type, such as `HKCAZ`.
    pub(crate) fn name(&self) -> &'a str {
        let end = self.0.iter().position(|b| matches!(b, b':' | b'+')).unwrap_or(self.0.len());
        std::str::from_utf8(&self.0[..end]).unwrap_or_default()
    }

    /// The data elements; the first one is the segment header.
    pub(crate) fn elements(&self) -> Result<Vec<&'a [u8]>, Malformed> {
        split(self.0, b'+')
    }
}

/// The members of one data element (a group is separated by `:`).
pub(crate) fn members(element: &[u8]) -> Result<Vec<&[u8]>, Malformed> {
    split(element, b':')
}

/// The binary blocks among the members of one data element.
pub(crate) fn binaries(element: &[u8]) -> Result<Vec<&[u8]>, Malformed> {
    let mut found = Vec::new();
    for member in split(element, b':')? {
        if let Some(binary) = binary_at(member, 0) {
            found.push(&member[binary?]);
        }
    }
    Ok(found)
}

/// The segments of a message as sent, the encrypted-data container `HNVSD` still closed.
fn outer_segments(message: &[u8]) -> Result<Vec<Segment<'_>>, Malformed> {
    let mut parts = split(message, b'\'')?;
    // Everything after the last terminator must be blank (some banks append a line break).
    let rest = parts.pop().unwrap_or_default();
    if !rest.iter().all(u8::is_ascii_whitespace) || parts.is_empty() {
        return Err(Malformed::Unterminated);
    }
    let segments: Vec<Segment<'_>> = parts.into_iter().map(Segment).collect();
    if segments.iter().any(|segment| segment.name().is_empty()) {
        return Err(Malformed::Name);
    }
    Ok(segments)
}

/// All segments of a message, with those inside `HNVSD` in its place. PIN/TAN messages are
/// not really encrypted: the container holds the plain segments.
pub(crate) fn segments(message: &[u8]) -> Result<Vec<Segment<'_>>, Malformed> {
    let mut all = Vec::new();
    for segment in outer_segments(message)? {
        if segment.name() == "HNVSD" {
            all.push(segment);
            let elements = segment.elements()?;
            for inner in elements.get(1).map(|data| binaries(data)).transpose()?.unwrap_or_default() {
                all.extend(outer_segments(inner)?);
            }
        } else {
            all.push(segment);
        }
    }
    Ok(all)
}

/// What one answer of the bank holds for the statement jobs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Statements {
    /// Booked CAMT documents (`HICAZ`, data element 3).
    pub(crate) camt_booked: Vec<Vec<u8>>,
    /// Pending CAMT documents (`HICAZ`, data element 4).
    pub(crate) camt_pending: Vec<Vec<u8>>,
    /// Booking lines (`:61:`) in the booked part of all `HIKAZ` segments.
    pub(crate) mt940_booked_lines: usize,
    /// Whether the answer carried a balance segment (`HISAL`).
    pub(crate) balance: bool,
}

/// Takes the statement data out of an answer.
pub(crate) fn statements(answer: &[u8]) -> Result<Statements, Malformed> {
    let mut found = Statements::default();
    for segment in segments(answer)? {
        match segment.name() {
            "HICAZ" => {
                let elements = segment.elements()?;
                let documents = |at: usize| -> Result<Vec<Vec<u8>>, Malformed> {
                    let element = elements.get(at).copied().unwrap_or_default();
                    Ok(binaries(element)?.into_iter().map(<[u8]>::to_vec).collect())
                };
                found.camt_booked.extend(documents(3)?);
                found.camt_pending.extend(documents(4)?);
            }
            "HIKAZ" => {
                let elements = segment.elements()?;
                for booked in binaries(elements.get(1).copied().unwrap_or_default())? {
                    found.mt940_booked_lines += mt940_booking_lines(booked);
                }
            }
            "HISAL" => found.balance = true,
            _ => {}
        }
    }
    Ok(found)
}

/// Counts the `:61:` lines of an MT940 text. Lines end with CR LF, or with `@@` at some banks.
fn mt940_booking_lines(text: &[u8]) -> usize {
    const TAG: &[u8] = b":61:";
    (0..text.len())
        .filter(|&at| text[at..].starts_with(TAG))
        .filter(|&at| at == 0 || matches!(text[at - 1], b'\n' | b'\r') || text[..at].ends_with(b"@@"))
        .count()
}

#[cfg(test)]
mod tests {
    use super::{Malformed, binaries, segments, statements};

    fn names(message: &[u8]) -> Vec<&str> {
        segments(message).unwrap().iter().map(super::Segment::name).collect()
    }

    /// `@len@data` for invented binary data.
    fn binary(data: &str) -> String {
        format!("@{}@{data}", data.len())
    }

    #[test]
    fn wire_splits_escaped_and_binary() {
        // An escaped terminator and separators inside text, and all three inside binary data.
        let data = binary("a'b+c:d@9@e");
        let message = format!("HNHBK:1:3+000000000100+300+0+1'HIRMG:2:2+0010::It?'s ?+fine?:ok'HIXXX:3:1+{data}+tail'");
        let message = message.as_bytes();
        assert_eq!(names(message), ["HNHBK", "HIRMG", "HIXXX"]);
        let all = segments(message).unwrap();
        let elements = all[2].elements().unwrap();
        assert_eq!(elements.len(), 3);
        assert_eq!(binaries(elements[1]).unwrap(), [b"a'b+c:d@9@e".as_slice()]);
        assert_eq!(elements[2], b"tail");
        assert_eq!(all[1].elements().unwrap().len(), 2);
    }

    #[test]
    fn wire_tolerates_a_line_break_after_the_last_segment() {
        assert_eq!(names(b"HNHBK:1:3+1'HNHBS:2:1+1'\r\n"), ["HNHBK", "HNHBS"]);
    }

    #[test]
    fn wire_rejects_broken_messages() {
        assert_eq!(segments(b"HNHBK:1:3+1'HIXXX:2:1+@99@short'").unwrap_err(), Malformed::Binary);
        assert_eq!(segments(b"HNHBK:1:3+1'HNHBS:2:1+1").unwrap_err(), Malformed::Unterminated);
        assert_eq!(segments(b"").unwrap_err(), Malformed::Unterminated);
        assert_eq!(segments(b"HNHBK:1:3+1'+x'").unwrap_err(), Malformed::Name);
    }

    #[test]
    fn at_sign_in_text_is_no_binary() {
        // Not at the start of an element, or without a length: plain text.
        let all = segments(b"HIXXX:1:1+mail?@example+a@5@b+@x@'").unwrap();
        assert_eq!(all[0].elements().unwrap().len(), 4);
    }

    #[test]
    fn wire_unwraps_hnvsd() {
        let inner = "HIRMS:3:2:4+0020::ok'HICAZ:4:1:4+x'";
        let message = format!("HNHBK:1:3+1'HNVSK:998:3+PIN:1'HNVSD:999:1+{}'HNHBS:5:1+1'", binary(inner));
        assert_eq!(names(message.as_bytes()), ["HNHBK", "HNVSK", "HNVSD", "HIRMS", "HICAZ", "HNHBS"]);
    }

    #[test]
    fn hicaz_booked_and_pending_documents() {
        let (first, second, pending) = ("<Document>one</Document>", "<Document>two's</Document>", "<Document/>");
        let account = "DE00123456780000000001:MUSTDEXXXXX:1:EUR:280:12345678";
        let descriptor = "urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.052.001.08";
        let hicaz =
            format!("HICAZ:4:1:3+{account}+{descriptor}+{}:{}+{}'", binary(first), binary(second), binary(pending));
        let inner = format!("HIRMS:3:2:3+0020::ok'{hicaz}");
        let message = format!("HNHBK:1:3+1'HNVSD:999:1+{}'HNHBS:5:1+1'", binary(&inner));
        let found = statements(message.as_bytes()).unwrap();
        assert_eq!(found.camt_booked, [first.as_bytes().to_vec(), second.as_bytes().to_vec()]);
        assert_eq!(found.camt_pending, [pending.as_bytes().to_vec()]);
        assert_eq!(found.mt940_booked_lines, 0);
        assert!(!found.balance);
    }

    #[test]
    fn hicaz_without_pending_part() {
        let message = format!("HICAZ:4:1:3+DE00:X+camt+{}'", binary("<Document/>"));
        let found = statements(message.as_bytes()).unwrap();
        assert_eq!(found.camt_booked.len(), 1);
        assert_eq!(found.camt_pending, Vec::<Vec<u8>>::new());
    }

    #[test]
    fn hikaz_booking_lines_are_counted_in_the_booked_part_only() {
        let booked = "\r\n:20:STARTUMS\r\n:61:2612150115DR85,00NDDTNONREF\r\n:86:105?00Text :61: im Text\r\n:61:2612150115CR12,00NTRFNONREF\r\n:62F:C261215EUR1,00\r\n-";
        let pending = "\r\n:61:2612160116DR3,20NDDTNONREF\r\n-";
        let message = format!("HIKAZ:4:7:3+{}+{}'HISAL:5:7:4+x'", binary(booked), binary(pending));
        let found = statements(message.as_bytes()).unwrap();
        assert_eq!(found.mt940_booked_lines, 2);
        assert!(found.balance);
        assert_eq!(found.camt_booked, Vec::<Vec<u8>>::new());
    }

    #[test]
    fn mt940_lines_separated_by_at_signs_are_counted() {
        assert_eq!(super::mt940_booking_lines(b":20:X@@:61:2612150115DR1,00N@@:61:2612150115DR2,00N@@-"), 2);
    }
}
