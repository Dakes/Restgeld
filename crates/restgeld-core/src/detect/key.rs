//! Series identity (recurrence-detection: Series identity, design D1 step 2).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{
    name::{normalise_name, remittance_merchant},
    processor::{is_payment_processor, processor_merchant},
};
use crate::Transaction;

/// Direction of the money: debits and credits of one counterparty are separate series.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sign {
    Debit,
    Credit,
}

/// Who is on the other side, in order of preference.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Party {
    /// SEPA direct debit: creditor ID and mandate reference (both trimmed, creditor ID uppercase).
    /// `via` is the normalised ultimate counterparty when it differs from the counterparty name,
    /// so purchases through one payment-processor mandate (e.g. `PayPal`) stay apart per merchant.
    Mandate { creditor_id: String, mandate_ref: String, via: Option<String> },
    /// Counterparty IBAN (uppercase, no spaces), `via` as for [`Party::Mandate`].
    Iban { iban: String, via: Option<String> },
    /// Normalised name (see [`normalise_name`]).
    Name(String),
}

/// Candidate-series identity: counterparty key plus sign. The account is not part of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SeriesKey {
    pub party: Party,
    pub sign: Sign,
    /// A part of the counterparty's bookings with one amount (recurrence-detection: Parts by
    /// amount): the typical magnitude in cents. `None` for the counterparty as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<i64>,
    /// ISO 4217 code of the bookings, set by [`key_for`]: what the user decided for a series in
    /// one currency (a typed amount, a merge) never applies to bookings in another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

/// Strength of a key for the confidence score (design D3, factor K).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStrength {
    Name,
    Iban,
    Mandate,
}

impl SeriesKey {
    pub fn name(name: impl Into<String>, sign: Sign) -> Self {
        Self { party: Party::Name(name.into()), sign, part: None, currency: None }
    }

    /// The same key for bookings in `code`.
    #[must_use]
    pub fn in_currency(self, code: &str) -> Self {
        Self { currency: Some(code.to_owned()), ..self }
    }

    /// The counterparty as a whole (`part` cleared).
    #[must_use]
    pub fn base(&self) -> Self {
        Self { part: None, ..self.clone() }
    }

    /// The part of this counterparty with the typical magnitude `cents`.
    #[must_use]
    pub fn with_part(&self, cents: i64) -> Self {
        Self { part: Some(cents), ..self.clone() }
    }

    pub fn strength(&self) -> KeyStrength {
        match self.party {
            Party::Mandate { .. } => KeyStrength::Mandate,
            Party::Iban { .. } => KeyStrength::Iban,
            Party::Name(_) => KeyStrength::Name,
        }
    }
}

/// Key of one transaction, or `None` for zero amounts and transactions without any usable party
/// (no mandate, no IBAN, no name left after normalisation).
///
/// Order: creditor ID + mandate > counterparty IBAN > normalised name. The name source is the
/// ultimate counterparty, else the counterparty name, else the merchant part of the remittance
/// text. On credit-card accounts (`card_account`) the remittance merchant comes before the
/// counterparty name, because card exports carry one constant party name on every debit, and the
/// IBAN key is not used.
pub fn key_for(tx: &Transaction, card_account: bool) -> Option<SeriesKey> {
    party_key(tx, card_account).map(|key| key.in_currency(&tx.data.currency))
}

/// [`key_for`] without the currency.
fn party_key(tx: &Transaction, card_account: bool) -> Option<SeriesKey> {
    let data = &tx.data;
    let sign = match data.amount.cents() {
        0 => return None,
        c if c < 0 => Sign::Debit,
        _ => Sign::Credit,
    };
    let processor = data.counterparty_name.as_deref().is_some_and(is_payment_processor);
    let via = || {
        let ultimate = normalised(data.ultimate_counterparty.as_deref())
            .filter(|u| normalised(data.counterparty_name.as_deref()).as_deref() != Some(u.as_str()));
        // Payment processors name the merchant in the remittance text when the field is empty.
        ultimate.or_else(|| {
            processor.then(|| normalised(data.remittance.as_deref().and_then(processor_merchant))).flatten()
        })
    };
    if let (Some(creditor_id), Some(mandate_ref)) =
        (non_empty(data.creditor_id.as_deref()), non_empty(data.mandate_ref.as_deref()))
    {
        let via = via();
        // A processor's mandate says nothing about the merchant (PayPal: one for everything,
        // Adyen: one per purchase); with a known merchant only creditor and merchant count.
        let mandate_ref = if processor && via.is_some() { String::new() } else { mandate_ref.to_owned() };
        let party = Party::Mandate { creditor_id: creditor_id.to_uppercase(), mandate_ref, via };
        return Some(SeriesKey { party, sign, part: None, currency: None });
    }
    if !card_account && let Some(iban) = non_empty(data.counterparty_iban.as_deref()) {
        let iban: String = iban.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_uppercase).collect();
        return Some(SeriesKey { party: Party::Iban { iban, via: via() }, sign, part: None, currency: None });
    }
    name_sources(tx, card_account).find_map(|raw| normalised(Some(raw))).map(|name| SeriesKey::name(name, sign))
}

/// Creditors that issue a new mandate for (nearly) every booking — girocard direct debits (ELV)
/// at EDEKA or Netto, Adyen, a bank's debit card — mapped to whether they collect for others.
/// There the mandate identifies one purchase, not a contract (recurrence-detection: Single-use
/// mandates). A creditor collects for others when it is a payment processor, or when its
/// ultimate creditors name two or more brands (the card issuer that debits NETTO and REWE);
/// a merchant's own creditor names one brand, also across its branches.
pub(crate) fn single_use_mandates(transactions: &[Transaction]) -> HashMap<String, bool> {
    #[derive(Default)]
    struct Seen<'a> {
        bookings: usize,
        mandates: HashSet<&'a str>,
        processors: usize,
        brands: HashSet<String>,
    }
    let mut seen: HashMap<String, Seen> = HashMap::new();
    for t in transactions {
        let d = &t.data;
        if let (Some(creditor), Some(mandate)) =
            (non_empty(d.creditor_id.as_deref()), non_empty(d.mandate_ref.as_deref()))
        {
            let entry = seen.entry(creditor.to_uppercase()).or_default();
            entry.bookings += 1;
            entry.mandates.insert(mandate);
            entry.processors += usize::from(d.counterparty_name.as_deref().is_some_and(is_payment_processor));
            if let Some(brand) =
                normalised(d.ultimate_counterparty.as_deref()).and_then(|n| n.split(' ').next().map(str::to_owned))
            {
                entry.brands.insert(brand);
            }
        }
    }
    seen.into_iter()
        .filter(|(_, s)| s.bookings >= 3 && s.mandates.len() * 5 >= s.bookings * 4)
        .map(|(creditor, s)| (creditor, s.processors * 2 > s.bookings || s.brands.len() >= 2))
        .collect()
}

/// For a creditor with single-use mandates: a merchant's own creditor ID names the merchant (one
/// key for all its purchases, whatever name or ultimate creditor the export shows); one that
/// collects for others (a payment processor, a card issuer) keeps the merchant (`via`) apart.
pub(crate) fn without_single_use_mandate(key: SeriesKey, single_use: &HashMap<String, bool>) -> SeriesKey {
    match key.party {
        Party::Mandate { creditor_id, via, .. } if single_use.contains_key(&creditor_id) => {
            let via = if single_use[&creditor_id] { via } else { None };
            SeriesKey { party: Party::Mandate { creditor_id, mandate_ref: String::new(), via }, ..key }
        }
        party => SeriesKey { party, ..key },
    }
}

/// Raw name candidates of a transaction in key order (see [`key_for`]); the first one is what the
/// UI shows as the counterparty.
pub(crate) fn name_sources(tx: &Transaction, card_account: bool) -> impl Iterator<Item = &str> {
    let data = &tx.data;
    let merchant = data.remittance.as_deref().map(remittance_merchant);
    let counterparty = data.counterparty_name.as_deref();
    // Behind a payment processor the merchant from the remittance text names the series.
    let processor_merchant =
        counterparty.filter(|c| is_payment_processor(c)).and(data.remittance.as_deref()).and_then(processor_merchant);
    let (second, third) = if card_account { (merchant, counterparty) } else { (counterparty, merchant) };
    [data.ultimate_counterparty.as_deref(), processor_merchant, second, third]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn non_empty(field: Option<&str>) -> Option<&str> {
    field.map(str::trim).filter(|s| !s.is_empty())
}

fn normalised(raw: Option<&str>) -> Option<String> {
    raw.map(normalise_name).filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::{AccountId, Money, TransactionData, TransactionId};

    fn tx(cents: i64) -> Transaction {
        Transaction {
            id: TransactionId(1),
            account_id: AccountId(1),
            data: TransactionData {
                booking_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                amount: Money::from_cents(cents),
                currency: "EUR".into(),
                ..TransactionData::default()
            },
            transfer_peer: None,
            is_transfer: false,
        }
    }

    /// The name key of a euro debit.
    fn debit(name: &str) -> SeriesKey {
        SeriesKey::name(name, Sign::Debit).in_currency("EUR")
    }

    #[test]
    fn prefers_mandate_over_iban_over_name() {
        let mut t = tx(-8500);
        t.data.counterparty_name = Some("Stadtwerke GmbH".into());
        assert_eq!(key_for(&t, false), Some(debit("stadtwerke")));
        t.data.counterparty_iban = Some("de02 1203 0000 0000 2020 51".into());
        assert_eq!(key_for(&t, false).unwrap().party, Party::Iban { iban: "DE02120300000000202051".into(), via: None });
        t.data.creditor_id = Some("de98zzz09999999999".into());
        t.data.mandate_ref = Some(" M-123 ".into());
        assert_eq!(
            key_for(&t, false).unwrap().party,
            Party::Mandate { creditor_id: "DE98ZZZ09999999999".into(), mandate_ref: "M-123".into(), via: None }
        );
        assert_eq!(key_for(&t, false).unwrap().strength(), KeyStrength::Mandate);
    }

    #[test]
    fn mandate_needs_both_parts() {
        let mut t = tx(-100);
        t.data.creditor_id = Some("DE98ZZZ09999999999".into());
        t.data.counterparty_name = Some("Verein".into());
        assert_eq!(key_for(&t, false), Some(debit("verein")));
    }

    // currency: Accounts in another currency (decisions stay with their currency)
    #[test]
    fn the_currency_is_part_of_the_key() {
        let mut t = tx(-1299);
        t.data.counterparty_name = Some("Streamingdienst".into());
        let euro = key_for(&t, false).unwrap();
        t.data.currency = "JPY".into();
        let yen = key_for(&t, false).unwrap();
        assert_ne!(euro, yen);
        assert_eq!((&euro.party, euro.sign), (&yen.party, yen.sign));
        assert_eq!(yen.with_part(1299).base().currency.as_deref(), Some("JPY"));
    }

    #[test]
    fn sign_splits_and_zero_has_no_key() {
        let mut t = tx(500);
        t.data.counterparty_name = Some("Shop".into());
        assert_eq!(key_for(&t, false).unwrap().sign, Sign::Credit);
        t.data.amount = Money::ZERO;
        assert_eq!(key_for(&t, false), None);
    }

    #[test]
    fn ultimate_counterparty_names_the_merchant() {
        let mut t = tx(-1299);
        t.data.counterparty_name = Some("PayPal Europe S.a.r.l. et Cie S.C.A".into());
        t.data.ultimate_counterparty = Some("Netflix International B.V.".into());
        assert_eq!(key_for(&t, false), Some(debit("netflix international")));
        t.data.creditor_id = Some("LU96ZZZ0000000000000000058".into());
        t.data.mandate_ref = Some("ABC".into());
        let Party::Mandate { via, .. } = key_for(&t, false).unwrap().party else { panic!("mandate key") };
        assert_eq!(via.as_deref(), Some("netflix international"));
    }

    #[test]
    fn card_entries_use_the_remittance_merchant() {
        let mut t = tx(-2350);
        t.data.counterparty_name = Some("GLS Kreditkarte".into());
        t.data.counterparty_iban = Some("DE00430609670000000000".into());
        t.data.remittance = Some("REWE Markt GmbH Filiale 1234//Berlin/DE".into());
        assert_eq!(key_for(&t, true), Some(debit("rewe markt")));
        t.data.counterparty_iban = None;
        assert_eq!(key_for(&t, false), Some(debit("gls kreditkarte")));
        t.data.counterparty_name = None;
        assert_eq!(key_for(&t, false), Some(debit("rewe markt")));
    }
}
