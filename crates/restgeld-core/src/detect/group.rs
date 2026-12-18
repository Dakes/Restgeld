//! Spending groups (recurrence-detection: Spending groups, design D5).

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};

use super::cadence::{Anchor, Cadence, month_anchor};
use super::key::{KeyStrength, SeriesKey, Sign};
use super::name::normalise_name;
use super::{DetectedSeries, Member, SeriesKind, confidence, series_name, stats};
use crate::Money;

/// A purchase above this many times the group's median purchase is a one-off.
const ONE_OFF_FACTOR: i64 = 5;
/// Days that decide between a weekly and a monthly rate.
const RECENT_DAYS: u64 = 90;
/// At least this many months of history in the window.
const MIN_HISTORY_MONTHS: usize = 3;
/// Window: 26 weeks or 6 months before the data date.
const WEEKS_IN_WINDOW: u64 = 26;
const MONTHS_IN_WINDOW: u32 = 6;
const CAUTIOUS_PERCENTILE: usize = 80;
const OPTIMISTIC_PERCENTILE: usize = 20;
/// A group ends this many empty periods plus tolerance after its last purchase: a habit may skip
/// half its months, so two empty months in a row are no end yet.
const ENDED_AFTER_PERIODS: u32 = 3;

/// A habit rather than sporadic purchases (recurrence-detection: Spending groups): over the last
/// 6 rolling months (those since the first purchase, at least 3), purchases in at least half of
/// them and on average at least one and a half per month with purchases. Months off (holiday,
/// another shop for a while) do not matter; one random purchase a month never qualifies. Whether
/// a habit stopped is the ended rule's job.
fn is_habit(members: &[Member], data_date: NaiveDate) -> bool {
    let Some(first) = members.first().map(Member::date) else { return false };
    let everyday = members.iter().filter_map(|m| m.name).any(is_everyday_chain);
    let months: Vec<usize> = (0..MONTHS_IN_WINDOW)
        .map(|k| bounds(Cadence::Monthly, data_date, k))
        .filter(|&(_, end)| end >= first)
        .map(|(start, end)| members.iter().filter(|m| m.date() > start && m.date() <= end).count())
        .collect();
    let active = months.iter().filter(|&&n| n > 0).count();
    let total: usize = months.iter().sum();
    // Groceries, drugstores and fuel are everyday needs: one purchase a month already is a habit.
    let often_enough = if everyday { total >= active } else { total * 2 >= active * 3 };
    months.len() >= MIN_HISTORY_MONTHS && active * 2 >= months.len() && often_enough
}

/// Normalised name words of chains for everyday needs (groceries, drugstores, fuel) in Germany.
/// Generic words that are also surnames or plain words (Müller, Real, Star, Total) are left out.
const EVERYDAY_CHAINS: &[&str] = &[
    "edeka",
    "rewe",
    "lidl",
    "aldi",
    "netto",
    "penny",
    "kaufland",
    "norma",
    "tegut",
    "globus",
    "marktkauf",
    "famila",
    "alnatura",
    "denns",
    "dm",
    "rossmann",
    "budnikowsky",
    "aral",
    "shell",
    "esso",
];

/// Whether a raw counterparty name belongs to an everyday chain (whole words, after
/// normalisation, so "NETTO Marken-Discount 4711" and "EDEKA Markt" match, "Nettokredit" not).
pub(super) fn is_everyday_chain(raw: &str) -> bool {
    normalise_name(raw).split(' ').any(|w| EVERYDAY_CHAINS.contains(&w))
}

/// A spending group from a debit candidate that is a habit ([`is_habit`], one-offs not counted).
/// The rate
/// is per week when those 90 days average at least one debit per week, else per month. Periods
/// are rolling and end at the data date (week k = the 7 days ending `data_date − 7k`), so the
/// current period is never partial; periods ending before the first purchase are left out, empty
/// ones after it count as zero.
/// `period` is the user's choice ([`DetectOptions::rhythms`](super::DetectOptions::rhythms)):
/// day cadences sum per week, the others per month.
pub(super) fn group_series(
    key: &SeriesKey,
    all: &[Member],
    data_date: NaiveDate,
    period: Option<Cadence>,
) -> Option<DetectedSeries> {
    if key.sign != Sign::Debit {
        return None;
    }
    // One-off purchases (a laptop at the marketplace where you otherwise buy small things) are
    // not routine spending: above ONE_OFF_FACTOR times the median purchase they stay unassigned.
    if all.is_empty() {
        return None;
    }
    let median = stats::median(&all.iter().map(Member::magnitude).collect::<Vec<_>>());
    let (members, one_offs): (Vec<Member>, Vec<Member>) =
        all.iter().copied().partition(|m| m.magnitude() <= median.saturating_mul(ONE_OFF_FACTOR));
    let members = members.as_slice();
    if !is_habit(members, data_date) {
        return None;
    }
    let recent_start = data_date - Days::new(RECENT_DAYS);
    let recent = members.iter().filter(|m| m.date() > recent_start && m.date() <= data_date).count();
    let weekly = period.map_or(recent as u64 * 7 >= RECENT_DAYS, |c| c.days().is_some());
    let (cadence, period_count) =
        if weekly { (Cadence::Weekly, WEEKS_IN_WINDOW) } else { (Cadence::Monthly, u64::from(MONTHS_IN_WINDOW)) };

    let first = members.first()?.date();
    let periods: Vec<(NaiveDate, NaiveDate)> =
        (0..period_count).map(|k| bounds(cadence, data_date, k as u32)).filter(|&(_, end)| end >= first).collect();
    let window_start = periods.last()?.0;
    let in_window: Vec<&Member> = members.iter().filter(|m| m.date() > window_start && m.date() <= data_date).collect();
    let sums: Vec<i64> = periods
        .iter()
        .map(|&(start, end)| {
            in_window.iter().filter(|m| m.date() > start && m.date() <= end).map(|m| m.magnitude()).sum()
        })
        .collect();

    let anchor = if weekly {
        typical_weekday(in_window.iter().map(|m| m.date().weekday()))
    } else {
        month_anchor(&in_window.iter().map(|m| m.date()).collect::<Vec<_>>())
    };
    let regularity = sums.iter().filter(|&&s| s > 0).count() as f64 / sums.len() as f64;
    // A mandate or IBAN proves a contract with fixed payments, not a spending habit: groups
    // count like name keys, so their confidence stays below that of fixed series.
    let strength = KeyStrength::Name;
    let latest = members.last()?;
    let last_date = latest.date();
    let due = cadence.add_periods(last_date, ENDED_AFTER_PERIODS) + Days::new(cadence.tolerance_days() as u64);
    // With skewed spending (many small months, one large) the 80th percentile can lie below the
    // mean; cautious must never be the smaller estimate, nor optimistic the larger one.
    let mean = stats::mean(&sums);
    let cautious = stats::percentile(&sums, CAUTIOUS_PERCENTILE).max(mean);
    let optimistic = stats::percentile(&sums, OPTIMISTIC_PERCENTILE).min(mean);
    Some(DetectedSeries {
        key: key.clone(),
        kind: SeriesKind::Group {
            average: Money::from_cents(-mean),
            cautious: Money::from_cents(-cautious),
            optimistic: Money::from_cents(-optimistic),
        },
        cadence,
        anchor,
        members: members.iter().map(|m| m.tx.id).collect(),
        outliers: one_offs.iter().map(|m| m.tx.id).collect(),
        account: latest.tx.account_id,
        confidence: confidence(strength, regularity, stats::coefficient_of_variation(&sums), in_window.len(), false),
        certain: false,
        ended: data_date > due,
        last_date,
        display_name: series_name(members),
    })
}

/// Period `k` before the data date as (exclusive start, inclusive end).
fn bounds(cadence: Cadence, data_date: NaiveDate, k: u32) -> (NaiveDate, NaiveDate) {
    match cadence {
        Cadence::Weekly => {
            let end = data_date - Days::new(7 * u64::from(k));
            (end - Days::new(7), end)
        }
        _ => (data_date - Months::new(k + 1), data_date - Months::new(k)),
    }
}

/// Most common weekday; ties go to the earlier weekday (Monday first).
fn typical_weekday(days: impl Iterator<Item = Weekday>) -> Anchor {
    let mut counts = [0usize; 7];
    for day in days {
        counts[day.num_days_from_monday() as usize] += 1;
    }
    let best = (0..7).rev().max_by_key(|&i| counts[i]).unwrap_or(0);
    Anchor::Weekday(Weekday::try_from(best as u8).unwrap_or(Weekday::Mon))
}
