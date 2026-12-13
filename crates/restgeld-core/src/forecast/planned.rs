//! Planned entries (planned-entries spec): what restgeld cannot know from the history.
//!
//! Kinds, validation, the overdue rule and match suggestions against imported transactions.
//! Amounts are signed: expenses are negative, income is positive.

use std::{collections::HashSet, hash::BuildHasher};

use chrono::{Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::{AccountId, Money, Transaction, TransactionId};

/// Database id of a planned entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PlannedId(pub i64);

/// Rhythm of a recurring entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl Cadence {
    pub fn as_str(self) -> &'static str {
        match self {
            Cadence::Weekly => "weekly",
            Cadence::Monthly => "monthly",
            Cadence::Quarterly => "quarterly",
            Cadence::Yearly => "yearly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "weekly" => Some(Cadence::Weekly),
            "monthly" => Some(Cadence::Monthly),
            "quarterly" => Some(Cadence::Quarterly),
            "yearly" => Some(Cadence::Yearly),
            _ => None,
        }
    }

    /// The `n`-th date of a series starting at `first` (`n = 0` is `first`).
    ///
    /// Months are counted from `first`, so a series from 31 Jan gives 28 Feb, then 31 Mar.
    pub fn nth(self, first: NaiveDate, n: u32) -> Option<NaiveDate> {
        match self {
            Cadence::Weekly => first.checked_add_days(Days::new(7 * u64::from(n))),
            Cadence::Monthly => first.checked_add_months(Months::new(n)),
            Cadence::Quarterly => first.checked_add_months(Months::new(n.checked_mul(3)?)),
            Cadence::Yearly => first.checked_add_months(Months::new(n.checked_mul(12)?)),
        }
    }
}

/// What an entry books and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlannedKind {
    /// One-off.
    Once { amount: Money, date: NaiveDate },
    /// Recurring; `end` is inclusive.
    Recurring { amount: Money, cadence: Cadence, first: NaiveDate, end: Option<NaiveDate> },
    /// Range: an uncertain amount within a date window (both inclusive).
    ///
    /// Both bounds carry the entry's sign; `min` is the bound with the smaller magnitude ("from"),
    /// `max` the one with the larger magnitude ("to"). An expense of 200 to 600 EUR is
    /// `min = −200 €`, `max = −600 €`. `min` may be zero (income 0 to 900 EUR).
    Range { min: Money, max: Money, from: NaiveDate, to: NaiveDate },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlannedStatus {
    Open,
    Done,
}

/// A planned income or expense on one account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedEntry {
    pub id: PlannedId,
    pub name: String,
    pub note: String,
    pub account: AccountId,
    pub kind: PlannedKind,
    pub status: PlannedStatus,
    /// The transaction confirmed as this entry's real booking.
    pub matched_tx: Option<TransactionId>,
}

/// Why an entry cannot be saved (Entry validation). Each variant belongs to one field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EntryError {
    #[error("the name is empty")]
    EmptyName,
    #[error("the amount is zero")]
    ZeroAmount,
    #[error("\"from\" must not exceed \"to\"")]
    RangeSwapped,
    #[error("both range amounts must be income or both expense")]
    RangeMixedSigns,
    #[error("the end date lies before the start date")]
    EndBeforeStart,
}

impl PlannedEntry {
    pub fn is_open(&self) -> bool {
        self.status == PlannedStatus::Open
    }

    /// Income (positive amounts) rather than expense.
    pub fn is_income(&self) -> bool {
        match self.kind {
            PlannedKind::Once { amount, .. } | PlannedKind::Recurring { amount, .. } => amount > Money::ZERO,
            PlannedKind::Range { min, max, .. } => min > Money::ZERO || max > Money::ZERO,
        }
    }

    /// The first validation error, if any.
    pub fn validate(&self) -> Result<(), EntryError> {
        match self.validation_errors().first() {
            Some(&e) => Err(e),
            None => Ok(()),
        }
    }

    /// All validation errors, so the panel can show each at its field.
    pub fn validation_errors(&self) -> Vec<EntryError> {
        let mut errors = Vec::new();
        if self.name.trim().is_empty() {
            errors.push(EntryError::EmptyName);
        }
        match self.kind {
            PlannedKind::Once { amount, .. } => {
                if amount == Money::ZERO {
                    errors.push(EntryError::ZeroAmount);
                }
            }
            PlannedKind::Recurring { amount, first, end, .. } => {
                if amount == Money::ZERO {
                    errors.push(EntryError::ZeroAmount);
                }
                if end.is_some_and(|end| end < first) {
                    errors.push(EntryError::EndBeforeStart);
                }
            }
            PlannedKind::Range { min, max, from, to } => {
                if (min.is_negative() && max > Money::ZERO) || (min > Money::ZERO && max.is_negative()) {
                    errors.push(EntryError::RangeMixedSigns);
                } else if min.abs() > max.abs() {
                    errors.push(EntryError::RangeSwapped);
                } else if max == Money::ZERO {
                    errors.push(EntryError::ZeroAmount);
                }
                if to < from {
                    errors.push(EntryError::EndBeforeStart);
                }
            }
        }
        errors
    }
}

/// Dates of a recurring series that lie in `(after, until]`, stopping at `end` (inclusive).
pub fn recurring_dates(
    first: NaiveDate,
    cadence: Cadence,
    end: Option<NaiveDate>,
    after: NaiveDate,
    until: NaiveDate,
) -> Vec<NaiveDate> {
    let last = end.map_or(until, |end| end.min(until));
    let mut dates = Vec::new();
    for n in 0.. {
        let Some(date) = cadence.nth(first, n) else { break };
        if date > last {
            break;
        }
        if date > after {
            dates.push(date);
        }
    }
    dates
}

/// Days after an entry's date (one-off) or window end (range) before it counts as overdue.
pub const OVERDUE_AFTER_DAYS: u64 = 14;

/// An open one-off or range entry is overdue when its date or window end plus
/// 14 days lies before the data date of its account.
pub fn is_overdue(entry: &PlannedEntry, data_date: NaiveDate) -> bool {
    if !entry.is_open() {
        return false;
    }
    let last = match entry.kind {
        PlannedKind::Once { date, .. } => date,
        PlannedKind::Range { from, to, .. } => from.max(to),
        PlannedKind::Recurring { .. } => return false,
    };
    last.checked_add_days(Days::new(OVERDUE_AFTER_DAYS)).is_some_and(|limit| limit < data_date)
}

/// Bounds of a range ordered by magnitude: `(smaller, larger)`.
pub(crate) fn range_bounds(min: Money, max: Money) -> (Money, Money) {
    if min.abs() <= max.abs() { (min, max) } else { (max, min) }
}

/// Mid amount of a range, truncated towards zero to whole cents.
pub(crate) fn range_mid_amount(min: Money, max: Money) -> Money {
    Money::from_cents(min.cents().midpoint(max.cents()))
}

/// Window midpoint, rounded down to a whole day.
pub(crate) fn range_mid_date(from: NaiveDate, to: NaiveDate) -> NaiveDate {
    let (from, to) = (from.min(to), from.max(to));
    from + chrono::Duration::days((to - from).num_days() / 2)
}

/// How well a transaction fits an entry: `(amount distance in cents, date distance in days)`,
/// or `None` when it does not fit at all (Match suggestion).
fn fit(entry: &PlannedEntry, tx: &Transaction) -> Option<(i64, i64)> {
    let amount = tx.data.amount;
    let date = tx.data.booking_date;
    if entry.account != tx.account_id || amount == Money::ZERO || amount.is_negative() == entry.is_income() {
        return None;
    }
    match entry.kind {
        PlannedKind::Once { amount: planned, date: planned_date } => {
            let amount_distance = (amount - planned).abs().cents();
            let days = (date - planned_date).num_days().abs();
            // Within ±20 % of the planned amount and ±14 days.
            (amount_distance * 5 <= planned.abs().cents() && days <= 14).then_some((amount_distance, days))
        }
        PlannedKind::Range { min, max, from, to } => {
            let (small, large) = range_bounds(min, max);
            let (from, to) = (from.min(to), from.max(to));
            let in_amount = small.abs() <= amount.abs() && amount.abs() <= large.abs();
            let in_window = from - chrono::Duration::days(7) <= date && date <= to + chrono::Duration::days(14);
            if !(in_amount && in_window) {
                return None;
            }
            let amount_distance = (amount - range_mid_amount(min, max)).abs().cents();
            let days = if date < from {
                (from - date).num_days()
            } else if date > to {
                (date - to).num_days()
            } else {
                0
            };
            Some((amount_distance, days))
        }
        PlannedKind::Recurring { .. } => None,
    }
}

/// Suggested `(entry, transaction)` pairs (Match suggestion).
///
/// Only open one-off and range entries take part, and only transactions that are not already
/// matched to an entry. A transaction fits an entry of the same account and sign: one-off within
/// ±20 % of the amount and ±14 days of the date; range within the amount range and from 7 days
/// before to 14 days after the window. Rejected pairs are never suggested. Each transaction is
/// suggested for at most one entry, the best fit by amount distance, then date distance (range:
/// distance to the mid amount and to the window). An entry may receive several suggestions.
/// The result is sorted by entry id, then transaction id.
///
/// The caller limits `transactions` to the relevant period (design D4: from the entry's creation
/// date minus 30 days).
pub fn match_candidates<S: BuildHasher>(
    entries: &[PlannedEntry],
    transactions: &[Transaction],
    rejections: &HashSet<(PlannedId, TransactionId), S>,
) -> Vec<(PlannedId, TransactionId)> {
    let matched: HashSet<TransactionId> = entries.iter().filter_map(|e| e.matched_tx).collect();
    let open: Vec<&PlannedEntry> = entries
        .iter()
        .filter(|e| e.is_open() && matches!(e.kind, PlannedKind::Once { .. } | PlannedKind::Range { .. }))
        .collect();
    let mut pairs: Vec<(PlannedId, TransactionId)> = transactions
        .iter()
        .filter(|tx| !matched.contains(&tx.id))
        .filter_map(|tx| {
            open.iter()
                .filter(|e| !rejections.contains(&(e.id, tx.id)))
                .filter_map(|e| fit(e, tx).map(|(amount, days)| (amount, days, e.id)))
                .min()
                .map(|(_, _, id)| (id, tx.id))
        })
        .collect();
    pairs.sort_unstable();
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TransactionData;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    const CHECKING: AccountId = AccountId(1);
    const CARD: AccountId = AccountId(2);

    fn entry(id: i64, name: &str, kind: PlannedKind) -> PlannedEntry {
        PlannedEntry {
            id: PlannedId(id),
            name: name.into(),
            note: String::new(),
            account: CHECKING,
            kind,
            status: PlannedStatus::Open,
            matched_tx: None,
        }
    }

    fn back_payment() -> PlannedEntry {
        entry(
            1,
            "Stromnachzahlung",
            PlannedKind::Range {
                min: Money::euros(-200),
                max: Money::euros(-600),
                from: d(2027, 3, 1),
                to: d(2027, 5, 31),
            },
        )
    }

    fn tx(id: i64, account: AccountId, date: NaiveDate, cents: i64) -> Transaction {
        Transaction {
            id: TransactionId(id),
            account_id: account,
            data: TransactionData {
                booking_date: date,
                amount: Money::from_cents(cents),
                currency: "EUR".into(),
                counterparty_name: Some("Stadtwerke".into()),
                ..TransactionData::default()
            },
            transfer_peer: None,
            is_transfer: false,
        }
    }

    // Entry kinds / Range entry
    #[test]
    fn range_entry_keeps_its_bounds() {
        let e = back_payment();
        assert_eq!(e.validate(), Ok(()));
        assert!(!e.is_income());
        let PlannedKind::Range { min, max, from, to } = e.kind else { panic!("not a range") };
        assert_eq!((min, max, from, to), (Money::euros(-200), Money::euros(-600), d(2027, 3, 1), d(2027, 5, 31)));
    }

    // Entry kinds / Recurring entry (dates; the engine test checks the bookings)
    #[test]
    fn yearly_entry_repeats_on_the_same_day() {
        let dates = recurring_dates(d(2026, 12, 12), Cadence::Yearly, None, d(2026, 12, 5), d(2027, 12, 31));
        assert_eq!(dates, vec![d(2026, 12, 12), d(2027, 12, 12)]);
    }

    #[test]
    fn cadences_count_from_the_first_date() {
        let first = d(2027, 1, 31);
        let monthly = recurring_dates(first, Cadence::Monthly, None, d(2027, 1, 1), d(2027, 4, 30));
        assert_eq!(monthly, vec![d(2027, 1, 31), d(2027, 2, 28), d(2027, 3, 31), d(2027, 4, 30)]);
        let quarterly = recurring_dates(first, Cadence::Quarterly, Some(d(2027, 8, 1)), d(2027, 1, 31), d(2028, 1, 1));
        assert_eq!(quarterly, vec![d(2027, 4, 30), d(2027, 7, 31)]);
        let weekly = recurring_dates(d(2027, 1, 4), Cadence::Weekly, None, d(2027, 1, 4), d(2027, 1, 25));
        assert_eq!(weekly, vec![d(2027, 1, 11), d(2027, 1, 18), d(2027, 1, 25)]);
        for c in [Cadence::Weekly, Cadence::Monthly, Cadence::Quarterly, Cadence::Yearly] {
            assert_eq!(Cadence::parse(c.as_str()), Some(c));
        }
    }

    // Entry validation / Swapped range
    #[test]
    fn swapped_range_is_refused() {
        let mut e = back_payment();
        e.kind = PlannedKind::Range {
            min: Money::euros(-600),
            max: Money::euros(-200),
            from: d(2027, 3, 1),
            to: d(2027, 5, 31),
        };
        assert_eq!(e.validate(), Err(EntryError::RangeSwapped));
        assert_eq!(EntryError::RangeSwapped.to_string(), "\"from\" must not exceed \"to\"");
    }

    #[test]
    fn empty_name_and_zero_amount_are_refused() {
        let mut e = entry(1, "  ", PlannedKind::Once { amount: Money::ZERO, date: d(2027, 1, 1) });
        assert_eq!(e.validation_errors(), vec![EntryError::EmptyName, EntryError::ZeroAmount]);
        assert_eq!(e.validate(), Err(EntryError::EmptyName));
        e.name = "Urlaub".into();
        e.kind =
            PlannedKind::Recurring { amount: Money::ZERO, cadence: Cadence::Monthly, first: d(2027, 1, 1), end: None };
        assert_eq!(e.validate(), Err(EntryError::ZeroAmount));
        e.kind = PlannedKind::Range { min: Money::ZERO, max: Money::ZERO, from: d(2027, 1, 1), to: d(2027, 2, 1) };
        assert_eq!(e.validate(), Err(EntryError::ZeroAmount));
        // An income range may start at zero (balance-forecast: Income range).
        e.kind =
            PlannedKind::Range { min: Money::ZERO, max: Money::euros(900), from: d(2027, 6, 1), to: d(2027, 9, 30) };
        assert_eq!(e.validate(), Ok(()));
        assert!(e.is_income());
        e.kind = PlannedKind::Range {
            min: Money::euros(-100),
            max: Money::euros(900),
            from: d(2027, 6, 1),
            to: d(2027, 9, 30),
        };
        assert_eq!(e.validate(), Err(EntryError::RangeMixedSigns));
    }

    #[test]
    fn end_before_start_is_refused() {
        let mut e = entry(
            1,
            "Miete Garage",
            PlannedKind::Recurring {
                amount: Money::euros(-50),
                cadence: Cadence::Monthly,
                first: d(2027, 3, 1),
                end: Some(d(2027, 2, 28)),
            },
        );
        assert_eq!(e.validate(), Err(EntryError::EndBeforeStart));
        e.kind =
            PlannedKind::Range { min: Money::euros(-1), max: Money::euros(-2), from: d(2027, 3, 2), to: d(2027, 3, 1) };
        assert_eq!(e.validate(), Err(EntryError::EndBeforeStart));
        e.kind =
            PlannedKind::Range { min: Money::euros(-1), max: Money::euros(-2), from: d(2027, 3, 1), to: d(2027, 3, 1) };
        assert_eq!(e.validate(), Ok(()));
    }

    // Match suggestion / Back-payment arrives
    #[test]
    fn back_payment_is_suggested_for_the_range() {
        let txs = [tx(10, CHECKING, d(2027, 4, 18), -41_250)];
        let got = match_candidates(&[back_payment()], &txs, &HashSet::new());
        assert_eq!(got, vec![(PlannedId(1), TransactionId(10))]);
    }

    // Match decision / Reject
    #[test]
    fn rejected_pair_is_not_suggested_again() {
        let txs = [tx(10, CHECKING, d(2027, 4, 18), -41_250)];
        let rejections = HashSet::from([(PlannedId(1), TransactionId(10))]);
        assert_eq!(match_candidates(&[back_payment()], &txs, &rejections), vec![]);
        // Another transaction can still be suggested for the entry.
        let txs = [tx(10, CHECKING, d(2027, 4, 18), -41_250), tx(11, CHECKING, d(2027, 5, 2), -30_000)];
        assert_eq!(match_candidates(&[back_payment()], &txs, &rejections), vec![(PlannedId(1), TransactionId(11))]);
    }

    #[test]
    fn range_fit_uses_amount_bounds_and_extended_window() {
        let e = [back_payment()];
        let fits = |date, cents| !match_candidates(&e, &[tx(1, CHECKING, date, cents)], &HashSet::new()).is_empty();
        assert!(fits(d(2027, 2, 22), -20_000), "7 days before the window, lower bound");
        assert!(!fits(d(2027, 2, 21), -20_000), "8 days before");
        assert!(fits(d(2027, 6, 14), -60_000), "14 days after, upper bound");
        assert!(!fits(d(2027, 6, 15), -60_000), "15 days after");
        assert!(!fits(d(2027, 4, 1), -19_999), "below the range");
        assert!(!fits(d(2027, 4, 1), -60_001), "above the range");
        assert!(!fits(d(2027, 4, 1), 40_000), "income does not fit an expense");
        assert_eq!(match_candidates(&e, &[tx(1, CARD, d(2027, 4, 1), -40_000)], &HashSet::new()), vec![]);
    }

    #[test]
    fn once_fit_is_twenty_percent_and_fourteen_days() {
        let e = [entry(1, "Zahnarzt", PlannedKind::Once { amount: Money::euros(-500), date: d(2027, 2, 15) })];
        let fits = |date, cents| !match_candidates(&e, &[tx(1, CHECKING, date, cents)], &HashSet::new()).is_empty();
        assert!(fits(d(2027, 2, 15), -60_000));
        assert!(fits(d(2027, 2, 15), -40_000));
        assert!(!fits(d(2027, 2, 15), -60_001));
        assert!(!fits(d(2027, 2, 15), -39_999));
        assert!(fits(d(2027, 3, 1), -50_000));
        assert!(fits(d(2027, 2, 1), -50_000));
        assert!(!fits(d(2027, 3, 2), -50_000));
        assert!(!fits(d(2027, 1, 31), -50_000));
    }

    #[test]
    fn one_transaction_goes_to_the_best_entry_only() {
        let a = entry(1, "Werkstatt", PlannedKind::Once { amount: Money::euros(-400), date: d(2027, 4, 10) });
        let b = entry(2, "Reifen", PlannedKind::Once { amount: Money::euros(-420), date: d(2027, 4, 20) });
        let c = entry(3, "Reifen 2", PlannedKind::Once { amount: Money::euros(-420), date: d(2027, 4, 16) });
        let txs = [tx(10, CHECKING, d(2027, 4, 18), -42_000)];
        // b and c fit the amount exactly and are both 2 days away: the lower id wins; a is further off.
        assert_eq!(
            match_candidates(&[a.clone(), b.clone(), c.clone()], &txs, &HashSet::new()),
            vec![(PlannedId(2), TransactionId(10))]
        );
        let txs = [tx(10, CHECKING, d(2027, 4, 17), -42_000)];
        assert_eq!(match_candidates(&[a, b, c], &txs, &HashSet::new()), vec![(PlannedId(3), TransactionId(10))]);
    }

    #[test]
    fn matched_transactions_and_done_entries_are_skipped() {
        let mut done = back_payment();
        done.status = PlannedStatus::Done;
        done.matched_tx = Some(TransactionId(10));
        let mut open = back_payment();
        open.id = PlannedId(2);
        let txs = [tx(10, CHECKING, d(2027, 4, 18), -41_250), tx(11, CHECKING, d(2027, 4, 19), -41_250)];
        assert_eq!(match_candidates(&[done, open], &txs, &HashSet::new()), vec![(PlannedId(2), TransactionId(11))]);
        let recurring = entry(
            3,
            "Abo",
            PlannedKind::Recurring {
                amount: Money::euros(-400),
                cadence: Cadence::Monthly,
                first: d(2027, 4, 18),
                end: None,
            },
        );
        assert_eq!(match_candidates(&[recurring], &txs, &HashSet::new()), vec![]);
    }

    // Overdue entries / Missed back-payment (tag; the engine test checks the booking)
    #[test]
    fn range_is_overdue_fourteen_days_after_its_window() {
        let e = back_payment();
        assert!(is_overdue(&e, d(2027, 6, 20)));
        assert!(!is_overdue(&e, d(2027, 6, 14)));
        assert!(is_overdue(&e, d(2027, 6, 15)));
        let once = entry(2, "Zahnarzt", PlannedKind::Once { amount: Money::euros(-500), date: d(2027, 2, 15) });
        assert!(!is_overdue(&once, d(2027, 3, 1)));
        assert!(is_overdue(&once, d(2027, 3, 2)));
        let mut done = e;
        done.status = PlannedStatus::Done;
        assert!(!is_overdue(&done, d(2027, 6, 20)));
        let recurring = entry(
            3,
            "Abo",
            PlannedKind::Recurring {
                amount: Money::euros(-4),
                cadence: Cadence::Monthly,
                first: d(2020, 1, 1),
                end: None,
            },
        );
        assert!(!is_overdue(&recurring, d(2027, 6, 20)));
    }
}
