// Shared by `build.rs` (through `include!`) and the crate: what a FinTS product registration
// number looks like, where a build takes it from, and how it is hidden in the binary.

/// The build variable that carries the number. An empty value counts as unset.
pub(crate) const VARIABLE: &str = "RESTGELD_FINTS_PRODUCT_ID";

/// The message for a malformed number. It never repeats the value.
pub(crate) const MALFORMED: &str =
    "the FinTS product number must be 1 to 25 letters and digits (the value is not shown)";

// Obfuscation, not protection: it keeps `strings` and scrapers away (design D6).
const PAD: [u8; 32] = [
    0x9c, 0x3e, 0xd1, 0x47, 0xa8, 0x15, 0x6b, 0xf2, 0x80, 0x5d, 0xc9, 0x34, 0xe7, 0x1a, 0x72, 0xbb, 0x06, 0xaf, 0x58,
    0xe3, 0x91, 0x2c, 0xd6, 0x4f, 0xb5, 0x0a, 0x7e, 0xc3, 0x69, 0xf8, 0x13, 0x8d,
];

/// 1 to 25 ASCII letters and digits: the length of the field "Produktbezeichnung" in HKVVB.
pub(crate) fn is_valid(number: &str) -> bool {
    (1..=25).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The number a build uses: the variable first, then the file; blank values count as absent.
pub(crate) fn resolve(variable: Option<&str>, file: Option<&str>) -> Result<Option<String>, &'static str> {
    let given = |text: Option<&str>| text.map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    match given(variable).or_else(|| given(file)) {
        Some(number) if is_valid(&number) => Ok(Some(number)),
        Some(_) => Err(MALFORMED),
        None => Ok(None),
    }
}

/// Hides and reveals the number (XOR is its own inverse).
pub(crate) fn mask(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().zip(PAD.iter().cycle()).map(|(byte, pad)| byte ^ pad).collect()
}
