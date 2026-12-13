//! Booked transactions (statement-import: Transaction fields).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::{AccountId, Money};

/// Database id of a transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TransactionId(pub i64);

/// Everything a bank file tells us about one booked transaction. Empty fields are `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionData {
    pub booking_date: NaiveDate,
    pub value_date: Option<NaiveDate>,
    /// Signed: negative = debit.
    pub amount: Money,
    pub currency: String,
    /// Creditor for debits, debtor for credits.
    pub counterparty_name: Option<String>,
    pub counterparty_iban: Option<String>,
    /// The party actually paid/paying (e.g. the shop behind a payment processor).
    pub ultimate_counterparty: Option<String>,
    pub creditor_id: Option<String>,
    pub mandate_ref: Option<String>,
    pub end_to_end_id: Option<String>,
    pub bank_ref: Option<String>,
    /// Unstructured remittance lines, joined with a space.
    pub remittance: Option<String>,
    /// Booking type text from the bank (e.g. "Lastschrift").
    pub entry_info: Option<String>,
    pub bank_tx_code: Option<String>,
    pub purpose_code: Option<String>,
}

/// A stored transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: TransactionId,
    pub account_id: AccountId,
    pub data: TransactionData,
    /// Set when linked as a transfer between own accounts.
    pub transfer_peer: Option<TransactionId>,
    /// Marked as transfer (own IBAN) even without a linked counterpart.
    pub is_transfer: bool,
}

impl TransactionData {
    /// Normalised remittance used for fingerprints: whitespace collapsed.
    pub fn normalised_remittance(&self) -> String {
        self.remittance.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ")
    }
}
