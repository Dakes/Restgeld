//! The user's own series (recurrence-detection: User series, User series membership, User series
//! rhythm and amount).
//!
//! "Make recurring" turns bookings the user picked into a rule: which bookings of the
//! counterparty belong (an amount range, optionally a text in the remittance), the rhythm (chosen,
//! or fitted to the bookings) and which amount the forecast books.

use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{Cadence, cadence};
use crate::{Money, Transaction};

/// Which amount a user series books.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleAmount {
    /// Mean of the bookings of the 12 months up to the latest one.
    #[default]
    Mean,
    /// The latest booking.
    Latest,
    /// The largest booking of the 12 months up to the latest one.
    Highest,
}

impl RuleAmount {
    pub const ALL: [Self; 3] = [Self::Mean, Self::Latest, Self::Highest];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mean => "mean",
            Self::Latest => "latest",
            Self::Highest => "highest",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }
}

/// A user series: which bookings of its counterparty belong to it, its rhythm and its amount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeriesRule {
    /// The chosen rhythm; with `auto` the one found when the series was made, used while the
    /// bookings fit none.
    pub cadence: Cadence,
    /// Fit the rhythm to the bookings on every run.
    pub auto: bool,
    /// Smallest and largest amount that belongs (magnitudes in cents, both included).
    pub min_cents: i64,
    pub max_cents: i64,
    /// Text the remittance must contain, case and spacing ignored.
    pub purpose: Option<String>,
    pub amount: RuleAmount,
}

impl SeriesRule {
    /// The amount range bookings of `magnitudes` (cents) make: smallest to largest, 10 % margin on
    /// each side. `None` without amounts.
    pub fn range(magnitudes: &[i64]) -> Option<(i64, i64)> {
        let (min, max) = (*magnitudes.iter().min()?, *magnitudes.iter().max()?);
        // 90 % rounded up, 110 % rounded down: the range never grows past 10 %.
        Some(((min.abs() * 9 + 9) / 10, max.abs() * 11 / 10))
    }

    /// Whether a booking of the series' counterparty belongs to it.
    pub fn takes(&self, tx: &Transaction) -> bool {
        let magnitude = tx.data.amount.cents().abs();
        (self.min_cents..=self.max_cents).contains(&magnitude)
            && self.purpose.as_deref().is_none_or(|p| purpose_matches(tx.data.remittance.as_deref(), p))
    }

    /// Middle of the amount range: a booking several user series take goes to the nearest one.
    pub(super) fn centre(&self) -> i64 {
        i64::midpoint(self.min_cents, self.max_cents)
    }
}

/// Whether `remittance` contains `purpose`, case and spacing ignored. An empty purpose matches
/// every booking, a missing remittance none.
pub fn purpose_matches(remittance: Option<&str>, purpose: &str) -> bool {
    let needle = normalise(purpose);
    needle.is_empty() || remittance.is_some_and(|r| normalise(r).contains(&needle))
}

fn normalise(s: &str) -> String {
    s.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// The rhythm of bookings the user says recur ("Auto"): the cadence at least 3/4 of the intervals
/// fit, else a monthly series with gaps. `None` for fewer than two bookings or no rhythm. `dates`
/// sorted ascending.
pub fn rhythm(dates: &[NaiveDate]) -> Option<Cadence> {
    cadence::loose_fit(dates)
}

/// The amount a user series books: `amounts` (booking date, signed amount) sorted by date. `None`
/// without amounts. The mean rounds half away from zero to the cent.
pub fn rule_amount(amounts: &[(NaiveDate, Money)], mode: RuleAmount) -> Option<Money> {
    let &(last_date, latest) = amounts.last()?;
    let since = last_date.checked_sub_months(Months::new(12)).unwrap_or(NaiveDate::MIN);
    let recent: Vec<i64> = amounts.iter().filter(|(d, _)| *d > since).map(|(_, a)| a.cents()).collect();
    Some(match mode {
        RuleAmount::Latest => latest,
        RuleAmount::Highest => Money::from_cents(recent.iter().copied().max_by_key(|c| c.abs()).unwrap_or(0)),
        RuleAmount::Mean => {
            let sum: i128 = recent.iter().map(|&c| i128::from(c)).sum();
            let n = recent.len() as i128;
            Money::from_cents(((sum * 2 + sum.signum() * n) / (n * 2)) as i64)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn range_adds_ten_percent_and_stays_inside_it() {
        // 90 % of 42.15 is 37.935 (up to 37.94), 110 % of 56.45 is 62.095 (down to 62.09).
        assert_eq!(SeriesRule::range(&[4_215, 5_335, 4_875, 5_645]), Some((3_794, 6_209)));
        assert_eq!(SeriesRule::range(&[685]), Some((617, 753)));
        assert_eq!(SeriesRule::range(&[]), None);
    }

    #[test]
    fn purpose_ignores_case_and_spacing() {
        let r = Some("Festnetz  Vertragskonto 4711\nRechnung 12.2026");
        assert!(purpose_matches(r, "festnetz vertragskonto 4711"));
        assert!(purpose_matches(r, "  "));
        assert!(!purpose_matches(r, "Mobilfunk"));
        assert!(!purpose_matches(None, "Festnetz"));
    }

    #[test]
    fn amount_modes() {
        let a = |m: u32, c: i64| (d(2026, m, 6), Money::from_cents(c));
        let amounts = [a(1, -4_215), a(2, -5_335), a(3, -4_875), a(4, -5_645)];
        let at = |mode| rule_amount(&amounts, mode).unwrap().cents();
        // The mean 50.175 rounds away from zero.
        assert_eq!((at(RuleAmount::Mean), at(RuleAmount::Latest), at(RuleAmount::Highest)), (-5_018, -5_645, -5_645));
        // Only the 12 months up to the latest booking count for mean and highest.
        let old = [(d(2025, 1, 6), Money::from_cents(-9_000)), a(2, -5_000), a(3, -5_001)];
        assert_eq!(rule_amount(&old, RuleAmount::Mean).unwrap().cents(), -5_001);
        assert_eq!(rule_amount(&old, RuleAmount::Highest).unwrap().cents(), -5_001);
        assert_eq!(rule_amount(&[], RuleAmount::Mean), None);
    }

    #[test]
    fn rhythm_of_a_selection() {
        let monthly = [d(2026, 8, 6), d(2026, 9, 7), d(2026, 10, 6), d(2026, 11, 7)];
        assert_eq!(rhythm(&monthly), Some(Cadence::Monthly));
        assert_eq!(rhythm(&[d(2026, 8, 6), d(2026, 9, 7)]), Some(Cadence::Monthly), "two bookings are enough");
        assert_eq!(rhythm(&[d(2025, 3, 15), d(2026, 3, 14)]), Some(Cadence::Yearly));
        assert_eq!(rhythm(&[d(2026, 8, 6)]), None);
        assert_eq!(rhythm(&[d(2026, 1, 3), d(2026, 1, 20), d(2026, 4, 2)]), None);
    }
}
