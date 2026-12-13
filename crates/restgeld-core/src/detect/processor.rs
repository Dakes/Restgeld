//! Payment processors (recurrence-detection: Payment processors). `PayPal`, Klarna, Adyen and the
//! like collect for many merchants under one creditor: `PayPal` uses one mandate for everything,
//! Adyen a new mandate per purchase. The merchant is in the ultimate creditor field, or in the
//! remittance text ("…, Ihr Einkauf bei Spotify AB EREF: …"), and that is what tells series apart.

/// Lowercase fragments of counterparty names that belong to payment processors.
const PROCESSORS: &[&str] = &[
    "paypal",
    "klarna",
    "adyen",
    "stripe",
    "mollie",
    "unzer",
    "sofort",
    "amazon payments",
    "payone",
    "ratepay",
    "riverty",
    "afterpay",
    "computop",
];

/// Phrases after which the remittance names the merchant.
const MERCHANT_INTROS: &[&str] = &[
    "ihr einkauf bei ",
    "ihre bestellung bei ",
    "einkauf bei ",
    "bestellung bei ",
    "your purchase at ",
    "purchase at ",
    "your order at ",
];

/// SEPA field tags some banks append to the remittance text; the merchant ends before them.
const SEPA_TAGS: &[&str] = &[" EREF:", " MREF:", " CRED:", " IBAN:", " BIC:", " KREF:", " SVWZ", " ABWA", " ABWE"];

/// Whether `counterparty` (the creditor's name) is a payment processor.
pub fn is_payment_processor(counterparty: &str) -> bool {
    let lower = counterparty.to_lowercase();
    PROCESSORS.iter().any(|p| lower.contains(p))
}

/// The merchant named in a processor's remittance text, as written there.
///
/// `"1234… PP.1234.PP . Spotify AB, Ihr Einkauf bei Spotify AB EREF: 1234…"` → `"Spotify AB"`.
pub fn processor_merchant(remittance: &str) -> Option<&str> {
    // ASCII lowercasing keeps every byte offset, so positions found in `lower` fit `remittance`.
    let lower = remittance.to_ascii_lowercase();
    let start = MERCHANT_INTROS.iter().filter_map(|i| lower.find(i).map(|at| at + i.len())).min()?;
    let tail = &remittance[start..];
    let end = SEPA_TAGS.iter().filter_map(|t| tail.find(t)).min().unwrap_or(tail.len());
    let merchant = tail[..end].trim().trim_end_matches([',', '.', '-', ';', ':', '/']).trim();
    (!merchant.is_empty()).then_some(merchant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processors_are_recognised_by_name() {
        assert!(is_payment_processor("PayPal Europe S.a.r.l. et Cie S.C.A"));
        assert!(is_payment_processor("Klarna Bank AB"));
        assert!(is_payment_processor("ADYEN N.V."));
        assert!(!is_payment_processor("Stadtwerke Musterstadt GmbH"));
    }

    #[test]
    fn merchant_from_paypal_remittance() {
        let r = "1234567890123 PP.1234.PP . Spotify AB, Ihr Einkauf bei Spotify AB EREF: 1234567890123 \
                 PP.1234.PP MREF: ABCDEF1234567 CRED: LU96ZZZ0000000000000000058 IBAN: DE88500700100175526303 \
                 BIC: DEUTDEFFXXX";
        assert_eq!(processor_merchant(r), Some("Spotify AB"));
    }

    #[test]
    fn merchant_with_comma_and_trailing_dash() {
        let r = "1234567890123 . eBay S.a r.l., Ihr Einkauf bei eBay S.a r.l., Kleinanzeigen- EREF: 1";
        assert_eq!(processor_merchant(r), Some("eBay S.a r.l., Kleinanzeigen"));
        let r = "1234 . Netflix, Inc., Ihr Einkauf bei Netflix, Inc. EREF: 1234";
        assert_eq!(processor_merchant(r), Some("Netflix, Inc"));
        // Letters whose lowercase has another byte length must not shift the merchant's start.
        assert_eq!(processor_merchant("ẞẞ Ihr Einkauf bei ȺȺ Shop EREF: 1"), Some("ȺȺ Shop"));
    }

    #[test]
    fn merchant_from_klarna_and_english_texts() {
        assert_eq!(
            processor_merchant("Ihre Bestellung bei Zalando SE, Rechnung 4711"),
            Some("Zalando SE, Rechnung 4711")
        );
        assert_eq!(processor_merchant("Your purchase at Steam Games"), Some("Steam Games"));
        assert_eq!(processor_merchant("Gutschrift 12345"), None);
    }
}
