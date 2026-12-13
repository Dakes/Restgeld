//! Cadences, anchors and the cadence fit (recurrence-detection: Cadence tolerance, design D2).

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

/// Rhythm of a series. Declared from shortest to longest, so `Ord` breaks ties towards the
/// longer cadence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Weekly,
    Biweekly,
    Monthly,
    Quarterly,
    HalfYearly,
    Yearly,
}

/// Where in the period a series lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    /// Weekly and every-2-weeks series, and weekly groups (most common weekday).
    Weekday(Weekday),
    /// Day of month 1..=31, clamped to shorter months (`Day(30)` is 28 Feb).
    Day(u32),
    /// Last day of the month.
    EndOfMonth,
}

impl Cadence {
    pub const ALL: [Cadence; 6] = [
        Cadence::Weekly,
        Cadence::Biweekly,
        Cadence::Monthly,
        Cadence::Quarterly,
        Cadence::HalfYearly,
        Cadence::Yearly,
    ];

    /// Allowed deviation of one occurrence (spec table).
    pub const fn tolerance_days(self) -> i64 {
        match self {
            Cadence::Weekly => 1,
            Cadence::Biweekly => 2,
            Cadence::Monthly => 4,
            Cadence::Quarterly | Cadence::HalfYearly => 7,
            Cadence::Yearly => 10,
        }
    }

    /// Occurrences needed for a fixed series: 3, or 2 for the long cadences, where a year of data
    /// holds few (quarterly and half-yearly with 2 also need a strong key and equal amounts, see
    /// `fixed_series`).
    pub const fn min_occurrences(self) -> usize {
        match self {
            Cadence::Quarterly | Cadence::HalfYearly | Cadence::Yearly => 2,
            _ => 3,
        }
    }

    /// Period length in days for the day-based cadences.
    pub const fn days(self) -> Option<u64> {
        match self {
            Cadence::Weekly => Some(7),
            Cadence::Biweekly => Some(14),
            _ => None,
        }
    }

    /// Period length in calendar months for the month-based cadences.
    pub const fn months(self) -> Option<u32> {
        match self {
            Cadence::Monthly => Some(1),
            Cadence::Quarterly => Some(3),
            Cadence::HalfYearly => Some(6),
            Cadence::Yearly => Some(12),
            Cadence::Weekly | Cadence::Biweekly => None,
        }
    }

    /// `date` plus `periods` whole periods, without anchor (month ends clamp).
    pub fn add_periods(self, date: NaiveDate, periods: u32) -> NaiveDate {
        match (self.days(), self.months()) {
            (Some(days), _) => date + Days::new(days * u64::from(periods)),
            (_, Some(months)) => date + Months::new(months * periods),
            _ => unreachable!("every cadence has days or months"),
        }
    }
}

/// Day anchor of month-based series: the median day of month, where days ≥ 28 collapse into one
/// "late" value (design D2). A late median becomes [`Anchor::EndOfMonth`] when more than half of
/// the late occurrences are on their month's last day (31 Jan, 28 Feb, 31 Mar); otherwise it is
/// the median of the late raw days, so a salary on the 28th of every month stays `Day(28)`.
pub(crate) fn month_anchor(dates: &[NaiveDate]) -> Anchor {
    assert!(!dates.is_empty(), "anchor of no dates");
    let mut collapsed: Vec<u32> = dates.iter().map(|d| d.day().min(28)).collect();
    collapsed.sort_unstable();
    let median = collapsed[(collapsed.len() - 1) / 2];
    if median < 28 {
        return Anchor::Day(median);
    }
    let late: Vec<NaiveDate> = dates.iter().copied().filter(|d| d.day() >= 28).collect();
    let at_end = late.iter().filter(|d| d.day() == last_day(d.year(), d.month())).count();
    if at_end * 2 > late.len() {
        return Anchor::EndOfMonth;
    }
    let mut days: Vec<u32> = late.iter().map(Datelike::day).collect();
    days.sort_unstable();
    Anchor::Day(days[(days.len() - 1) / 2])
}

/// Months since year 0, for calendar-month arithmetic.
pub(crate) fn month_index(date: NaiveDate) -> i32 {
    date.year() * 12 + date.month0() as i32
}

fn last_day(year: i32, month: u32) -> u32 {
    let first_next =
        if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1) } else { NaiveDate::from_ymd_opt(year, month + 1, 1) };
    first_next.and_then(|d| d.pred_opt()).expect("valid month").day()
}

/// The anchor's date in the month with the given [`month_index`].
pub(crate) fn anchor_date(index: i32, anchor: Anchor) -> NaiveDate {
    let year = index.div_euclid(12);
    let month = index.rem_euclid(12) as u32 + 1;
    let last = last_day(year, month);
    let day = match anchor {
        Anchor::Day(d) => d.clamp(1, last),
        Anchor::EndOfMonth => last,
        Anchor::Weekday(_) => 1,
    };
    NaiveDate::from_ymd_opt(year, month, day).expect("clamped day is valid")
}

/// The month slot a date belongs to (the month whose anchor date is nearest, own month on ties)
/// and its deviation in days.
pub(crate) fn slot(date: NaiveDate, anchor: Anchor) -> (i32, i64) {
    let own = month_index(date);
    [own, own - 1, own + 1]
        .into_iter()
        .map(|i| (i, (date - anchor_date(i, anchor)).num_days().abs()))
        .min_by_key(|&(_, deviation)| deviation)
        .expect("three candidates")
}

/// The `k`-th expected date after `last` on the cadence: anchor-based for month cadences,
/// `last + k·period` for day cadences.
pub(crate) fn nth_after(cadence: Cadence, anchor: Anchor, last: NaiveDate, k: u32) -> NaiveDate {
    match cadence.months() {
        Some(step) => anchor_date(slot(last, anchor).0 + (step * k) as i32, anchor),
        None => cadence.add_periods(last, k),
    }
}

/// How one cadence fits a date sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fit {
    pub cadence: Cadence,
    pub anchor: Anchor,
    /// Intervals of exactly one period, both ends within tolerance.
    pub fitting: usize,
    /// Intervals of exactly two periods (one missed occurrence), both ends within tolerance.
    pub missed: usize,
    /// All other intervals.
    pub bad: usize,
}

/// Share of intervals that must fit (one period, or two with a missed occurrence) for detection.
const MIN_FIT_SHARE_NUM: usize = 3;
const MIN_FIT_SHARE_DEN: usize = 4;

impl Fit {
    pub fn intervals(&self) -> usize {
        self.fitting + self.missed + self.bad
    }

    /// Detection rule: enough occurrences, at most one missed period, and at least 3/4 of the
    /// intervals fitting (missed counted as fitting here, not for the certain rule).
    pub fn accepted(&self) -> bool {
        let n = self.intervals() + 1;
        n >= self.cadence.min_occurrences()
            && self.fitting >= 1
            && self.missed <= 1
            && (self.fitting + self.missed) * MIN_FIT_SHARE_DEN >= self.intervals() * MIN_FIT_SHARE_NUM
    }

    /// Every interval is one period within tolerance.
    pub fn perfect(&self) -> bool {
        self.missed == 0 && self.bad == 0
    }
}

/// Fits `dates` (sorted ascending, at least one) to `cadence`. Day cadences compare intervals
/// with the period; month cadences compare each date with the anchor day of its month slot and
/// the slot distance with the period (so a late booking does not shift the next expected date).
pub(crate) fn fit(dates: &[NaiveDate], cadence: Cadence) -> Fit {
    let tol = cadence.tolerance_days();
    let last = *dates.last().expect("fit of no dates");
    let (mut fitting, mut missed, mut bad) = (0, 0, 0);
    let anchor;
    if let Some(step) = cadence.months() {
        anchor = month_anchor(dates);
        let slots: Vec<(i32, i64)> = dates.iter().map(|&d| slot(d, anchor)).collect();
        let step = step as i32;
        for (i, pair) in slots.windows(2).enumerate() {
            let ((a, dev_a), (b, dev_b)) = (pair[0], pair[1]);
            // An interval is judged by its later occurrence, so one late booking spoils one
            // interval; the first occurrence is judged with the first interval.
            let in_tol = dev_b <= tol && (i > 0 || dev_a <= tol);
            match b - a {
                d if in_tol && d == step => fitting += 1,
                d if in_tol && d == 2 * step => missed += 1,
                _ => bad += 1,
            }
        }
    } else {
        anchor = Anchor::Weekday(last.weekday());
        let period = cadence.days().expect("day cadence") as i64;
        for pair in dates.windows(2) {
            let interval = (pair[1] - pair[0]).num_days();
            if (interval - period).abs() <= tol {
                fitting += 1;
            } else if (interval - 2 * period).abs() <= tol {
                missed += 1;
            } else {
                bad += 1;
            }
        }
    }
    Fit { cadence, anchor, fitting, missed, bad }
}

/// Occurrences a monthly series with gaps needs.
pub(crate) const SPARSE_MIN_OCCURRENCES: usize = 4;
/// Longest gap of a monthly series with gaps, in months.
const SPARSE_MAX_GAP: i32 = 3;

/// How a monthly series with gaps fits (recurrence-detection: Monthly series with gaps).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SparseFit {
    pub anchor: Anchor,
    /// Months with an occurrence / months from the first to the last occurrence.
    pub coverage: f64,
    /// Longest distance between two occurrences, in months.
    pub max_gap: u32,
}

/// A monthly series that skips months, like a subscription paid now from the bank account, now
/// from a wallet balance: at least [`SPARSE_MIN_OCCURRENCES`], every one within the monthly
/// tolerance of the anchor day, at most one per month, no gap over [`SPARSE_MAX_GAP`] months, and
/// at least half of the months from the first to the last occupied. `dates` sorted ascending.
pub(crate) fn sparse_monthly_fit(dates: &[NaiveDate]) -> Option<SparseFit> {
    if dates.len() < SPARSE_MIN_OCCURRENCES {
        return None;
    }
    let anchor = month_anchor(dates);
    let tolerance = Cadence::Monthly.tolerance_days();
    let slots: Vec<(i32, i64)> = dates.iter().map(|&d| slot(d, anchor)).collect();
    if slots.iter().any(|&(_, deviation)| deviation > tolerance) {
        return None;
    }
    let mut max_gap = 0;
    for pair in slots.windows(2) {
        let gap = pair[1].0 - pair[0].0;
        if !(1..=SPARSE_MAX_GAP).contains(&gap) {
            return None;
        }
        max_gap = max_gap.max(gap);
    }
    let span = slots[slots.len() - 1].0 - slots[0].0 + 1;
    let coverage = dates.len() as f64 / f64::from(span);
    (coverage * 2.0 >= 1.0).then_some(SparseFit { anchor, coverage, max_gap: max_gap.unsigned_abs() })
}

/// The best accepted cadence: most fitting intervals, ties to the longer cadence.
pub(crate) fn best_fit(dates: &[NaiveDate]) -> Option<Fit> {
    if dates.len() < 2 {
        return None;
    }
    Cadence::ALL.into_iter().map(|c| fit(dates, c)).filter(Fit::accepted).max_by_key(|f| (f.fitting, f.cadence))
}

/// The rhythm of bookings the user says recur (no minimum count): the cadence most intervals fit
/// when at least 3/4 of them fit (one missed occurrence allowed), ties to the longer one; else a
/// monthly series with gaps. `None` for fewer than two dates. `dates` sorted ascending.
pub(crate) fn loose_fit(dates: &[NaiveDate]) -> Option<Cadence> {
    if dates.len() < 2 {
        return None;
    }
    Cadence::ALL
        .into_iter()
        .map(|c| fit(dates, c))
        .filter(|f| {
            f.fitting >= 1
                && f.missed <= 1
                && (f.fitting + f.missed) * MIN_FIT_SHARE_DEN >= f.intervals() * MIN_FIT_SHARE_NUM
        })
        .max_by_key(|f| (f.fitting, f.cadence))
        .map(|f| f.cadence)
        .or_else(|| sparse_monthly_fit(dates).map(|_| Cadence::Monthly))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn weekly_and_biweekly_within_tolerance() {
        let weekly = [d(2026, 1, 5), d(2026, 1, 12), d(2026, 1, 20), d(2026, 1, 26)];
        let f = best_fit(&weekly).unwrap();
        assert_eq!((f.cadence, f.fitting, f.bad), (Cadence::Weekly, 3, 0));
        let off = [d(2026, 1, 5), d(2026, 1, 12), d(2026, 1, 21), d(2026, 1, 28)];
        assert_eq!(fit(&off, Cadence::Weekly).bad, 1, "2 days late is outside the weekly tolerance");

        let biweekly = [d(2026, 1, 2), d(2026, 1, 16), d(2026, 2, 1), d(2026, 2, 13)];
        assert_eq!(best_fit(&biweekly).unwrap().cadence, Cadence::Biweekly);
    }

    #[test]
    fn monthly_type_cadences() {
        let quarterly = [d(2025, 1, 15), d(2025, 4, 14), d(2025, 7, 21), d(2025, 10, 15)];
        let f = best_fit(&quarterly).unwrap();
        assert_eq!((f.cadence, f.anchor, f.fitting), (Cadence::Quarterly, Anchor::Day(15), 3));

        let half = [d(2024, 3, 1), d(2024, 9, 2), d(2025, 3, 3)];
        assert_eq!(best_fit(&half).unwrap().cadence, Cadence::HalfYearly);

        let yearly = [d(2024, 11, 20), d(2025, 11, 28)];
        let f = best_fit(&yearly).unwrap();
        assert_eq!((f.cadence, f.fitting), (Cadence::Yearly, 1));
        assert!(best_fit(&[d(2024, 11, 20), d(2025, 12, 5)]).is_none(), "15 days off is outside 10");
    }

    #[test]
    fn monthly_tolerance_is_four_days() {
        let dates = [d(2026, 1, 10), d(2026, 2, 14), d(2026, 3, 10), d(2026, 4, 6)];
        let f = fit(&dates, Cadence::Monthly);
        assert_eq!((f.anchor, f.fitting, f.bad), (Anchor::Day(10), 3, 0));
        let late = [d(2026, 1, 10), d(2026, 2, 15), d(2026, 3, 10), d(2026, 4, 10)];
        assert_eq!(fit(&late, Cadence::Monthly).bad, 1, "5 days late breaks the interval ending there");
        let late_first = [d(2026, 1, 16), d(2026, 2, 10), d(2026, 3, 10), d(2026, 4, 10)];
        assert_eq!(fit(&late_first, Cadence::Monthly).bad, 1);
    }

    #[test]
    fn end_of_month_anchor() {
        let dates = [d(2026, 1, 31), d(2026, 2, 28), d(2026, 3, 31)];
        let f = best_fit(&dates).unwrap();
        assert_eq!((f.cadence, f.anchor, f.fitting), (Cadence::Monthly, Anchor::EndOfMonth, 2));
        assert_eq!(nth_after(Cadence::Monthly, Anchor::EndOfMonth, d(2026, 3, 31), 1), d(2026, 4, 30));
    }

    #[test]
    fn day_28_salary_is_not_end_of_month() {
        let dates = [d(2026, 1, 28), d(2026, 2, 27), d(2026, 3, 28), d(2026, 4, 28)];
        assert_eq!(month_anchor(&dates), Anchor::Day(28));
        assert_eq!(month_anchor(&[d(2026, 1, 30), d(2026, 2, 28), d(2026, 3, 30)]), Anchor::Day(30));
        assert_eq!(anchor_date(month_index(d(2026, 2, 1)), Anchor::Day(30)), d(2026, 2, 28));
    }

    #[test]
    fn early_payment_belongs_to_next_month_slot() {
        // Rent due on the 1st, paid on 30 Apr because 1 May is a holiday.
        assert_eq!(slot(d(2026, 4, 30), Anchor::Day(1)), (month_index(d(2026, 5, 1)), 1));
    }

    #[test]
    fn one_missed_period_is_allowed_for_detection() {
        let dates = [d(2026, 1, 5), d(2026, 2, 5), d(2026, 4, 6), d(2026, 5, 5), d(2026, 6, 5)];
        let f = best_fit(&dates).unwrap();
        assert_eq!((f.cadence, f.fitting, f.missed), (Cadence::Monthly, 3, 1));
        assert!(!f.perfect());
        let two_gaps = [d(2026, 1, 5), d(2026, 3, 5), d(2026, 5, 5), d(2026, 6, 5)];
        assert!(!fit(&two_gaps, Cadence::Monthly).accepted());
    }

    #[test]
    fn ties_go_to_the_longer_cadence() {
        // Two dates a year apart fit nothing but yearly; three monthly dates fit only monthly.
        let dates = [d(2026, 1, 5), d(2026, 2, 5), d(2026, 3, 5)];
        assert_eq!(best_fit(&dates).unwrap().cadence, Cadence::Monthly);
        assert!(Cadence::Yearly > Cadence::Monthly);
    }
}
