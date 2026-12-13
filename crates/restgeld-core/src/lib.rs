//! Domain types and engines of restgeld.
//!
//! This crate has no IO and no GUI so that every rule can be tested headless.

pub mod account;
pub mod currency;
pub mod detect;
pub mod forecast;
pub mod money;
pub mod transaction;

pub use account::{Account, AccountId, AccountKind, Balance, BalanceKind};
pub use currency::Currency;
pub use money::{Money, MoneyError};
pub use transaction::{Transaction, TransactionData, TransactionId};
