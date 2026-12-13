//! Accounts and balances (accounts spec).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::Money;

/// Database id of an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AccountId(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    /// Checking account.
    Checking,
    /// Credit card, settled monthly from a checking account.
    CreditCard,
    /// Any other account (savings, …).
    Other,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AccountKind::Checking => "checking",
            AccountKind::CreditCard => "credit_card",
            AccountKind::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "checking" => Some(AccountKind::Checking),
            "credit_card" => Some(AccountKind::CreditCard),
            "other" => Some(AccountKind::Other),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    /// IBAN, or the bank's other account id when there is no IBAN.
    pub identifier: String,
    pub name: String,
    pub kind: AccountKind,
    /// For credit cards: the account that settles them.
    pub settlement_account: Option<AccountId>,
    /// For credit cards: the remembered settlement counterparty (IBAN or normalised name).
    pub settlement_counterparty: Option<String>,
    /// ISO 4217 code of the account's currency, from the file that created it. Kept as stored
    /// text, so an account still loads should its currency ever leave the list.
    pub currency: String,
}

impl Account {
    /// `DE00 4306 0967 •••• •••• 00` style: country, check digits and bank code, last 2 digits.
    pub fn masked_identifier(&self) -> String {
        mask_identifier(&self.identifier)
    }
}

pub fn mask_identifier(id: &str) -> String {
    // Characters, not bytes: other account ids (`Othr/Id`) may hold non-ASCII.
    let chars: Vec<char> = id.chars().filter(|c| !c.is_whitespace()).collect();
    let n = chars.len();
    if n < 10 {
        return format!("•••• {}", chars[n.saturating_sub(4)..].iter().collect::<String>());
    }
    let tail: String = chars[n - 2..].iter().collect();
    let grouped: Vec<String> = chars[..12.min(n - 2)].chunks(4).map(|c| c.iter().collect()).collect();
    format!("{} •••• •••• {tail}", grouped.join(" "))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceKind {
    /// CLBD
    ClosingBooked,
    /// ITBD
    InterimBooked,
    /// OPBD / PRCD
    Opening,
    /// Entered by the user.
    Manual,
}

impl BalanceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BalanceKind::ClosingBooked => "closing",
            BalanceKind::InterimBooked => "interim",
            BalanceKind::Opening => "opening",
            BalanceKind::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "closing" => Some(BalanceKind::ClosingBooked),
            "interim" => Some(BalanceKind::InterimBooked),
            "opening" => Some(BalanceKind::Opening),
            "manual" => Some(BalanceKind::Manual),
            _ => None,
        }
    }
}

/// A known balance at the end of a day (closing/interim/manual) or its start (opening).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Balance {
    pub date: NaiveDate,
    pub amount: Money,
    pub kind: BalanceKind,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_ibans() {
        assert_eq!(mask_identifier("DE00430609670000000000"), "DE00 4306 0967 •••• •••• 00");
        assert_eq!(mask_identifier("DE00 4306 0967 1234 5678 90"), "DE00 4306 0967 •••• •••• 90");
        assert_eq!(mask_identifier("12345"), "•••• 2345");
        // Other account ids may hold any characters.
        assert_eq!(mask_identifier("Kónto"), "•••• ónto");
        assert_eq!(mask_identifier("Kärtchen-Nr-0042"), "Kärt chen -Nr- •••• •••• 42");
    }

    #[test]
    fn kinds_round_trip() {
        for k in [AccountKind::Checking, AccountKind::CreditCard, AccountKind::Other] {
            assert_eq!(AccountKind::parse(k.as_str()), Some(k));
        }
        for k in [BalanceKind::ClosingBooked, BalanceKind::InterimBooked, BalanceKind::Opening, BalanceKind::Manual] {
            assert_eq!(BalanceKind::parse(k.as_str()), Some(k));
        }
    }
}
