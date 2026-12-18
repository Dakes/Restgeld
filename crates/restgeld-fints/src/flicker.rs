//! The flicker code of chipTAN optical (add-fints-sync, design D10): the bank's challenge turned
//! into the frames of the five blinking bars a TAN generator reads from the screen.
//!
//! The rules are those of the HHD specification (versions 1.3 and 1.4) as implemented by
//! hbci4java's `FlickerCode` (LGPL); its tests, among them the example of the specification, are
//! the tests here. A challenge is parsed into its start code and up to three data elements, then
//! rendered with lengths, a Luhn and an XOR checksum. The animation sends `0FFF` first, then each
//! byte low half first; every half byte shows twice, with the clock bar on and then off.

use std::fmt::Write as _;

/// One frame of the five bars: the clock bar first, then the data bars for bit 0 to bit 3.
pub type Frame = [bool; 5];

/// The frames of one pass of the animation, which repeats endlessly; `None` when the challenge is
/// no flicker code restgeld can read.
pub fn frames(challenge: &str) -> Option<Vec<Frame>> {
    let rendered = render(challenge)?;
    let code = format!("0FFF{rendered}");
    let digits: Vec<u8> = code.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    let mut frames = Vec::with_capacity(digits.len() * 2);
    for byte in digits.chunks(2) {
        let [high, low] = byte else { return None };
        for half in [low, high] {
            let bits = [half & 1 != 0, half & 2 != 0, half & 4 != 0, half & 8 != 0];
            frames.push([true, bits[0], bits[1], bits[2], bits[3]]);
            frames.push([false, bits[0], bits[1], bits[2], bits[3]]);
        }
    }
    Some(frames)
}

/// The code as the bars send it (without the leading `0FFF`): lengths, data and both checksums
/// in hexadecimal digits.
pub fn render(challenge: &str) -> Option<String> {
    parse(&clean(challenge)?).map(|code| code.render())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Version {
    Hhd13,
    Hhd14,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Code {
    version: Version,
    control: Vec<u8>,
    start: String,
    elements: Vec<String>,
}

/// Bit 6 of a length byte: the data is ASCII. Bit 7 of the start code's: control bytes follow.
const ASCII: u32 = 0x40;
const CONTROL: u32 = 0x80;
const LENGTH: u32 = 0x3F;

/// Without whitespace; from a free-text challenge only the part between `CHLGUC` and its four
/// length digits and `CHLGTEXT`, with the leading zero its three-digit length lacks there.
/// `None` when the four length digits end inside a character: no flicker code has one there.
fn clean(challenge: &str) -> Option<String> {
    let code: String = challenge.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(start) = code.find("CHLGUC")
        && let Some(end) = code[start..].find("CHLGTEXT").map(|end| start + end)
        && start + 10 <= end
    {
        return code.get(start + 10..end).map(|inner| format!("0{inner}"));
    }
    Some(code)
}

/// Tries the forms in hbci4java's order: version 1.4 with two-digit lengths of the data
/// elements, then with three (some cooperative banks), then version 1.3.
fn parse(code: &str) -> Option<Code> {
    parse_as(code, 3, 2).or_else(|| parse_as(code, 3, 3)).or_else(|| parse_as(code, 2, 2))
}

fn parse_as(code: &str, lc_digits: usize, lde_digits: usize) -> Option<Code> {
    let mut rest = code;
    let mut take = |n: usize| -> Option<&str> {
        let (head, tail) = (rest.get(..n)?, rest.get(n..)?);
        rest = tail;
        Some(head)
    };
    let decimal = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok()).flatten();
    let hex = |s: &str| u32::from_str_radix(s, 16).ok().filter(|_| s.bytes().all(|b| b.is_ascii_hexdigit()));

    let lc = decimal(take(lc_digits)?)? as usize;
    let lde = hex(take(2)?)?;
    let mut control = Vec::new();
    if lde & CONTROL != 0 {
        loop {
            let byte = hex(take(2)?)?;
            control.push(byte as u8);
            if byte & CONTROL == 0 {
                break;
            }
            // The specification allows nine.
            if control.len() == 9 {
                return None;
            }
        }
    }
    let start = take((lde & LENGTH) as usize)?.to_owned();
    let mut elements = Vec::new();
    while elements.len() < 3 {
        let Some(length) = take(lde_digits) else { break };
        let length = decimal(length)? & LENGTH;
        elements.push(take(length as usize)?.to_owned());
    }
    // The length counts every character after it; nothing may be left over.
    let consumed = code.len() - lc_digits - rest.len();
    if lc != consumed || !rest.is_empty() {
        return None;
    }
    let version = if control.is_empty() { Version::Hhd13 } else { Version::Hhd14 };
    Some(Code { version, control, start, elements })
}

/// Digits only go as BCD, anything else as ASCII.
fn is_bcd(data: &str) -> bool {
    !data.is_empty() && data.bytes().all(|b| b.is_ascii_digit())
}

fn data(field: &str) -> String {
    if is_bcd(field) {
        if field.len() % 2 == 1 { format!("{field}F") } else { field.to_owned() }
    } else {
        field.bytes().fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02X}");
            hex
        })
    }
}

fn length(field: &str, version: Version, control: bool) -> String {
    let bytes = (data(field).len() / 2) as u32;
    match (version, is_bcd(field)) {
        (Version::Hhd14, bcd) => {
            let flags = if bcd { 0 } else { ASCII } | if control { CONTROL } else { 0 };
            format!("{:02X}", bytes | flags)
        }
        (Version::Hhd13, true) => format!("{bytes:02X}"),
        (Version::Hhd13, false) => format!("1{bytes:X}"),
    }
}

impl Code {
    fn render(&self) -> String {
        let mut payload = length(&self.start, self.version, !self.control.is_empty());
        let mut checked = String::new();
        for byte in &self.control {
            let _ = write!(checked, "{byte:02X}");
        }
        checked.push_str(&data(&self.start));
        payload.push_str(&checked);
        for element in &self.elements {
            payload.push_str(&length(element, self.version, false));
            payload.push_str(&data(element));
            checked.push_str(&data(element));
        }
        // The length counts the bytes after it, the byte of the two checksum digits included.
        let mut code = format!("{:02X}", payload.len() / 2 + 1);
        code.push_str(&payload);
        // Over the length and the payload, not the Luhn digit.
        let xor = code.chars().filter_map(|c| c.to_digit(16)).fold(0, |sum, digit| sum ^ digit);
        code.push_str(&luhn(&checked));
        let _ = write!(code, "{xor:X}");
        code
    }
}

/// The Luhn digit over the data: each high half byte as it is, each low one doubled with the
/// digits of the result added up.
fn luhn(hex: &str) -> String {
    let digits: Vec<u32> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
    let sum: u32 =
        digits.chunks(2).map(|pair| pair[0] + pair.get(1).map_or(0, |low| (2 * low) / 10 + (2 * low) % 10)).sum();
    format!("{:X}", (10 - sum % 10) % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The examples of hbci4java's `FlickerTest` (LGPL), the third from the HHD 1.4 specification.
    #[test]
    fn flicker_frames_match_the_specification_examples() {
        let cases = [
            ("039870110490631098765432100812345678041,00", "1784011049063F059876543210041234567844312C303019"),
            ("039870110418751012345678900812030000040,20", "1784011041875F051234567890041203000044302C323015"),
            ("0248A0120452019980812345678", "0D85012045201998041234567855"),
            (
                "...TAN-Nummer: CHLGUC 002624088715131306389726041,00CHLGTEXT0244 Sie h...",
                "0F04871513130338972614312C30303B",
            ),
            ("0248A01204520199808123F5678", "118501204520199848313233463536373875"),
            (
                "044880120932160022DE125001051706484898900041,00",
                "23840120932160564445313235303031303531373036343834383938393044312C303005",
            ),
            ("2908881904551000000039990515,00", "1204881904550500000039991531352C30308A"),
        ];
        for (challenge, expected) in cases {
            assert_eq!(render(challenge).as_deref(), Some(expected), "{challenge}");
        }

        let spec = parse(&clean("0248A0120452019980812345678").unwrap()).unwrap();
        assert_eq!(spec.version, Version::Hhd14);
        assert_eq!(spec.control, [1]);
        assert_eq!((spec.start.as_str(), spec.elements.as_slice()), ("2045201998", ["12345678".to_owned()].as_slice()));
        // A code of version 1.3, from a savings bank.
        let old = parse(&clean("190277071234567041,00").unwrap()).unwrap();
        assert_eq!((old.version, old.start.as_str()), (Version::Hhd13, "77"));
        assert_eq!(old.elements, ["1234567", "1,00"]);
        assert_eq!(parse(&clean("250891715637071234567041,00").unwrap()).unwrap().control, Vec::<u8>::new());

        // The Luhn sum ends on 0 here, a special case of the check digit.
        let by_hand = Code {
            version: Version::Hhd14,
            control: vec![1],
            start: "1120492".to_owned(),
            elements: vec!["30084403".to_owned(), "450,00".to_owned(), "2".to_owned()],
        };
        assert_eq!(by_hand.render(), "1584011120492F0430084403463435302C3030012F05");

        // One pass of the bars for the specification's example, as hbci4java's renderer paints it.
        let expected = "11111 01111 10000 00000 11111 01111 11111 01111 11011 01011 10000 00000 11010 01010 10001 \
            00001 11000 01000 10000 00000 10000 00000 10100 00100 11010 01010 10010 00010 10000 00000 10100 00100 \
            11001 01001 11000 01000 10001 00001 11001 01001 10010 00010 10000 00000 10100 00100 11000 01000 10010 \
            00010 11100 01100 10110 00110 11010 01010 10001 00001 11110 01110 11010 01010 11010 01010 ";
        let painted: String = frames("0248A0120452019980812345678")
            .unwrap()
            .iter()
            .map(|frame| frame.iter().map(|&bar| if bar { '1' } else { '0' }).collect::<String>() + " ")
            .collect();
        assert_eq!(painted, expected);
    }

    #[test]
    fn unreadable_challenges_have_no_frames() {
        assert_eq!(frames(""), None);
        assert_eq!(frames("not a flicker code"), None);
        // One character short of what the length says.
        assert_eq!(frames("0248A012045201998081234567"), None);
    }

    #[test]
    fn character_of_several_bytes_among_the_length_digits_is_unreadable() {
        // The `€` spans bytes 9 to 11, so the code after the four length digits starts inside it.
        assert_eq!(frames("CHLGUC123€45CHLGTEXT0000"), None);
        assert_eq!(frames("Text CHLGUC 12€CHLGTEXT"), None);
    }
}
