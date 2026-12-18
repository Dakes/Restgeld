//! Recurrence detection (add-recurrence-detection).
//!
//! Pure and deterministic: [`detect`] takes transactions plus the stored user decisions that change
//! grouping ([`DetectOptions`]) and returns candidate series with statistics, confidence and
//! detector status. The user decision itself ([`UserDecision`]) is applied by [`counts`], and
//! [`upcoming`] lists future occurrences of a series. Persistence and UI wrap this module.
//!
//! Pipeline (design D1): drop transfers and excluded transactions → key by mandate / IBAN / name
//! and sign, apply merges → split each counterparty into the user's series and parts by amount
//! ([`parts`]) → per candidate: set outliers aside and try the fixed-series fit on every cadence
//! (else a monthly fit with gaps); else build a spending group (debits only); else discard →
//! confidence, certain rule and ended state relative to the data date.

mod cadence;
mod group;
mod key;
mod name;
mod parts;
mod processor;
mod rule;
mod state;
mod stats;
mod upcoming;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_income;

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

pub use cadence::{Anchor, Cadence};
pub use key::{KeyStrength, Party, SeriesKey, Sign, key_for};
pub use name::{display_name, normalise_name, remittance_merchant};
pub use processor::{is_payment_processor, processor_merchant};
pub use rule::{RuleAmount, SeriesRule, purpose_matches, rhythm, rule_amount};
pub use state::{DetectionMode, EstimateChoice, UserDecision, counts};
pub use stats::{confidence, weights};
pub use upcoming::upcoming;

use crate::{AccountId, Money, Transaction, TransactionId};

/// What a series is and how much it moves. Amounts are signed like the transactions
/// (negative = debit).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesKind {
    /// Same (or nearly the same) amount on a cadence. `amount` is the latest amount; for a user
    /// series the one its rule asks for ([`RuleAmount`]).
    Fixed { amount: Money },
    /// Spending group: statistics over period sums (per week or per month, see
    /// [`DetectedSeries::cadence`]) in the last 26 weeks or 6 months. `average` is the mean,
    /// `cautious` the 80th and `optimistic` the 20th percentile of the spent magnitudes.
    Group { average: Money, cautious: Money, optimistic: Money },
}

/// One detected series.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedSeries {
    /// Identity; for merged series the merge target key.
    pub key: SeriesKey,
    pub kind: SeriesKind,
    /// Fixed: the fitted cadence. Group: its period, [`Cadence::Weekly`] or [`Cadence::Monthly`].
    pub cadence: Cadence,
    /// Fixed: weekday of the latest occurrence (day cadences) or the day-of-month anchor.
    /// Group: the typical posting day (most common weekday, or median day of month).
    pub anchor: Anchor,
    /// Member transactions, oldest first.
    pub members: Vec<TransactionId>,
    /// Transactions of the candidate set aside as outliers (they stay unassigned).
    pub outliers: Vec<TransactionId>,
    /// Account of the latest member: future occurrences book here.
    pub account: AccountId,
    /// 0..=100; 100 only when `certain`.
    pub confidence: u8,
    /// Certain rule met (fixed series only).
    pub certain: bool,
    /// Last occurrence more than two periods plus tolerance before the data date (suppressed
    /// while restored, see [`DetectOptions::restored`]).
    pub ended: bool,
    /// Booking date of the latest member.
    pub last_date: NaiveDate,
    /// Most frequent raw counterparty name, legal forms trimmed (see [`display_name`]).
    pub display_name: String,
}

impl DetectedSeries {
    /// Counting rule for this series (see [`counts`]).
    pub fn counts(&self, decision: UserDecision, mode: DetectionMode, threshold: u8) -> bool {
        counts(self.certain, self.ended, decision, self.confidence, mode, threshold)
    }

    /// The user's rhythm edit. A fixed series with another cadence ends two of the new periods
    /// plus tolerance after its last booking; a group was already summed per the edited period.
    fn apply_rhythm(&mut self, cadence: Option<Cadence>, anchor: Option<Anchor>, data_date: NaiveDate) {
        // A group's period was already chosen while summing it.
        let fixed = matches!(self.kind, SeriesKind::Fixed { .. });
        let cadence = cadence.filter(|_| fixed).unwrap_or(self.cadence);
        let anchor = match (cadence.days().is_some(), anchor.unwrap_or(self.anchor)) {
            (true, a @ Anchor::Weekday(_)) | (false, a @ (Anchor::Day(_) | Anchor::EndOfMonth)) => a,
            // An anchor of the other kind (a weekday for a monthly rhythm): from the last booking.
            (true, _) => Anchor::Weekday(self.last_date.weekday()),
            (false, _) => Anchor::Day(self.last_date.day()),
        };
        if cadence != self.cadence {
            let due =
                cadence::nth_after(cadence, anchor, self.last_date, 2) + Days::new(cadence.tolerance_days() as u64);
            self.ended = data_date > due;
        }
        (self.cadence, self.anchor) = (cadence, anchor);
    }
}

/// Stored user decisions and account facts that change grouping.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DetectOptions {
    /// Ignored entirely: transactions the user removed from a series and transactions matched to
    /// a planned entry.
    pub excluded: HashSet<TransactionId>,
    /// Transactions the user moved into another series: their key is replaced by this one.
    pub reassigned: HashMap<TransactionId, SeriesKey>,
    /// User merges: source key → target key (chains are followed). Emitted series carry the
    /// target key.
    pub merges: HashMap<SeriesKey, SeriesKey>,
    /// Credit-card accounts: keyed by the remittance merchant, not the constant party name.
    pub card_accounts: HashSet<AccountId>,
    /// Series the user restored from ended, with the stored restore date (the date of the
    /// series' latest booking at the time of the restore, so that the next booking counts as newer
    /// even when it is dated before the day of the restore).
    /// While no member is booked after that date, the series is not marked ended. Once one is,
    /// the normal ended rule applies again and the caller can clear the stored date
    /// (`series.last_date > restored_at`).
    pub restored: HashMap<SeriesKey, NaiveDate>,
    /// The user's own series ("Make recurring"): keys with a part and their rule. A booking
    /// of the counterparty the rule takes belongs to it, whatever its rhythm.
    pub rules: HashMap<SeriesKey, SeriesRule>,
    /// Newest booking per account. A series is judged as of the data of the account of its latest
    /// booking, so an older export of one account neither ends its series nor skips their dates.
    /// Accounts missing here use the overall data date.
    pub account_data_dates: HashMap<AccountId, NaiveDate>,
    /// Rhythms the user edited on automatic series (cadence, anchor). They replace the detected
    /// ones, also for the ended rule; a group is then summed per week or per month accordingly.
    pub rhythms: HashMap<SeriesKey, (Option<Cadence>, Option<Anchor>)>,
}

/// One transaction of a candidate.
#[derive(Clone, Copy, Debug)]
struct Member<'a> {
    tx: &'a Transaction,
    strength: KeyStrength,
    name: Option<&'a str>,
}

impl Member<'_> {
    fn date(&self) -> NaiveDate {
        self.tx.data.booking_date
    }

    fn magnitude(&self) -> i64 {
        self.tx.data.amount.cents().abs()
    }
}

/// Detects series in `transactions` as of `data_date` (the newest booking date, not the wall
/// clock, so stale imports do not end everything). Output is sorted by key.
pub fn detect(transactions: &[Transaction], options: &DetectOptions, data_date: NaiveDate) -> Vec<DetectedSeries> {
    let single_use = key::single_use_mandates(transactions);
    let mut candidates: BTreeMap<SeriesKey, Vec<Member>> = BTreeMap::new();
    for tx in transactions {
        if tx.is_transfer || tx.transfer_peer.is_some() || options.excluded.contains(&tx.id) {
            continue;
        }
        let card = options.card_accounts.contains(&tx.account_id);
        let Some(original) = options.reassigned.get(&tx.id).cloned().or_else(|| key_for(tx, card)) else {
            continue;
        };
        let original = key::without_single_use_mandate(original, &single_use);
        let member = Member { tx, strength: original.strength(), name: key::name_sources(tx, card).next() };
        candidates.entry(resolve_merge(&options.merges, original)).or_default().push(member);
    }
    let date_of = |members: &[Member]| {
        members
            .iter()
            .max_by_key(|m| (m.date(), m.tx.id))
            .and_then(|m| options.account_data_dates.get(&m.tx.account_id).copied())
            .unwrap_or(data_date)
    };
    // Counterparties split into the user's series and parts by amount; merges of parts apply here.
    let mut keyed: BTreeMap<SeriesKey, Vec<Member>> = BTreeMap::new();
    for (key, members) in candidates {
        if key.part.is_some() {
            keyed.entry(key).or_default().extend(members);
            continue;
        }
        let date = date_of(&members);
        for (k, ms) in parts::split(&key, members, &options.rules, date) {
            keyed.entry(resolve_merge(&options.merges, k)).or_default().extend(ms);
        }
    }
    keyed
        .into_iter()
        .filter(|(_, members)| !members.is_empty())
        .filter_map(|(key, mut members)| {
            members.sort_by_key(|m| (m.date(), m.tx.id));
            let date = date_of(&members);
            let rhythm = options.rhythms.get(&key).copied().filter(|_| !options.rules.contains_key(&key));
            let mut series = match options.rules.get(&key) {
                Some(rule) => parts::user_series(&key, rule, &members, date)?,
                None if key.part.is_some() => fixed_series(&key, &members, date)?,
                None => fixed_series(&key, &members, date)
                    .or_else(|| group::group_series(&key, &members, date, rhythm.and_then(|r| r.0)))
                    .or_else(|| recent_series(&key, &members, date, rhythm.and_then(|r| r.0)))?,
            };
            if let Some((cadence, anchor)) = rhythm {
                series.apply_rhythm(cadence, anchor, date);
            }
            if options.restored.get(&key).is_some_and(|&at| series.last_date <= at) {
                series.ended = false;
            }
            Some(series)
        })
        .collect()
}

/// The counterparty key [`detect`] files `tx` under (reassignment, single-use mandates and merges
/// applied, part cleared): the base of a user series made from it. `None` for what detection
/// ignores (transfers, zero amounts, no usable party).
pub fn counterparty_key(tx: &Transaction, transactions: &[Transaction], options: &DetectOptions) -> Option<SeriesKey> {
    counterparty_key_with(tx, &key::single_use_mandates(transactions), options)
}

/// [`counterparty_key`] of every transaction that has one.
pub fn counterparty_keys(transactions: &[Transaction], options: &DetectOptions) -> HashMap<TransactionId, SeriesKey> {
    let single_use = key::single_use_mandates(transactions);
    transactions.iter().filter_map(|tx| Some((tx.id, counterparty_key_with(tx, &single_use, options)?))).collect()
}

fn counterparty_key_with(
    tx: &Transaction,
    single_use: &HashMap<String, bool>,
    options: &DetectOptions,
) -> Option<SeriesKey> {
    if tx.is_transfer || tx.transfer_peer.is_some() {
        return None;
    }
    let card = options.card_accounts.contains(&tx.account_id);
    let original = options.reassigned.get(&tx.id).cloned().or_else(|| key_for(tx, card))?;
    let original = key::without_single_use_mandate(original, single_use);
    Some(resolve_merge(&options.merges, original).base())
}

fn resolve_merge(merges: &HashMap<SeriesKey, SeriesKey>, key: SeriesKey) -> SeriesKey {
    let mut current = key;
    for _ in 0..=merges.len() {
        match merges.get(&current) {
            Some(target) if *target != current => current = target.clone(),
            _ => break,
        }
    }
    current
}

/// Months a counterparty's bookings are judged alone when its whole history is no series
/// (recurrence-detection: Long histories).
const RECENT_MONTHS: u32 = 12;

/// The series of a counterparty's last [`RECENT_MONTHS`] months, when its whole history is none:
/// an earlier pay level, payday or long gap must not hide what recurs now. Older bookings stay
/// unassigned. `None` when the history is no longer than that, or the recent months are no
/// series either. `members` sorted by date.
fn recent_series(
    key: &SeriesKey,
    members: &[Member],
    data_date: NaiveDate,
    period: Option<Cadence>,
) -> Option<DetectedSeries> {
    let from = data_date.checked_sub_months(Months::new(RECENT_MONTHS))?;
    let recent: Vec<Member> = members.iter().copied().filter(|m| m.date() > from).collect();
    if recent.len() == members.len() || recent.is_empty() {
        return None;
    }
    fixed_series(key, &recent, data_date).or_else(|| group::group_series(key, &recent, data_date, period))
}

/// Indices of members kept for the fixed fit and of outliers (design D5a): a member deviating
/// more than 50 % from the median magnitude is an outlier unless it belongs to the trailing run
/// of at least two members within 5 % of the latest one (a level change).
fn split_outliers(magnitudes: &[i64]) -> (Vec<usize>, Vec<usize>) {
    let median = stats::median(magnitudes);
    let last = *magnitudes.last().expect("non-empty candidate");
    let mut run_start = magnitudes.len() - 1;
    while run_start > 0 && stats::within_five_percent(&[magnitudes[run_start - 1], last]) {
        run_start -= 1;
    }
    let level_change = magnitudes.len() - run_start >= 2;
    (0..magnitudes.len()).partition(|&i| {
        let deviates = (magnitudes[i] - median).abs() * 2 > median;
        !deviates || (level_change && i >= run_start)
    })
}

/// Amount level of a fixed series.
#[derive(Clone, Copy, Debug)]
struct Level {
    /// First member of the current level (after the last level change).
    start: usize,
    /// Identical amounts, or one change with at least two identical after it (certain rule).
    exact: bool,
}

/// Amount rule of fixed series: identical, within 5 %, or changed once with at least two members
/// at the new level (both sides within 5 %). `None` when the amounts are not fixed.
fn amount_level(magnitudes: &[i64]) -> Option<Level> {
    let n = magnitudes.len();
    let changes: Vec<usize> = (1..n).filter(|&i| magnitudes[i] != magnitudes[i - 1]).collect();
    match changes.as_slice() {
        [] => return Some(Level { start: 0, exact: true }),
        [k] if n - k >= 2 => return Some(Level { start: *k, exact: true }),
        _ => {}
    }
    if stats::within_five_percent(magnitudes) {
        return Some(Level { start: 0, exact: false });
    }
    (1..n.saturating_sub(1))
        .find(|&k| stats::within_five_percent(&magnitudes[..k]) && stats::within_five_percent(&magnitudes[k..]))
        .map(|start| Level { start, exact: false })
        .or_else(|| occasional_deviations(magnitudes))
}

/// Occasional deviating amounts (recurrence-detection: Occasional deviations): a bonus month or
/// a raise paid with arrears must not break a salary. The current level holds when the last two
/// members lie within 5 % of each other and at least 3/4 of all members lie within 10 % of the
/// median of the last three. The level window is the trailing run within 5 % of the latest.
fn occasional_deviations(magnitudes: &[i64]) -> Option<Level> {
    let n = magnitudes.len();
    if n < 4 || !stats::within_five_percent(&magnitudes[n - 2..]) {
        return None;
    }
    let level = stats::median(&magnitudes[n - 3..]);
    let close = magnitudes.iter().filter(|&&m| (m - level).abs() * 10 <= level).count();
    if close * 4 < n * 3 {
        return None;
    }
    let last = magnitudes[n - 1];
    let mut start = n - 1;
    while start > 0 && stats::within_five_percent(&[magnitudes[start - 1], last]) {
        start -= 1;
    }
    Some(Level { start, exact: false })
}

fn fixed_series(key: &SeriesKey, members: &[Member], data_date: NaiveDate) -> Option<DetectedSeries> {
    let magnitudes: Vec<i64> = members.iter().map(Member::magnitude).collect();
    let (kept_idx, outlier_idx) = split_outliers(&magnitudes);
    let kept: Vec<Member> = kept_idx.iter().map(|&i| members[i]).collect();
    let kept_magnitudes: Vec<i64> = kept.iter().map(Member::magnitude).collect();
    let level = amount_level(&kept_magnitudes)?;
    let dates: Vec<NaiveDate> = kept.iter().map(Member::date).collect();
    // Regular cadence, else a monthly series with gaps: then regularity is the share of months
    // with a booking, and the series ends only after its longest gap plus one month.
    let (cadence, anchor, regularity, perfect, periods_until_ended) = if let Some(fit) = cadence::best_fit(&dates) {
        (fit.cadence, fit.anchor, fit.fitting as f64 / fit.intervals() as f64, fit.perfect(), 2)
    } else {
        let sparse = cadence::sparse_monthly_fit(&dates)?;
        (Cadence::Monthly, sparse.anchor, sparse.coverage, false, sparse.max_gap + 1)
    };

    let strength = kept.iter().map(|m| m.strength).min().expect("fit has members");
    // Two quarterly or half-yearly bookings are a series only with a mandate or IBAN and the same
    // amount (broadcasting fee, insurance); two equal transfers to a name are no evidence.
    if kept.len() < 3
        && matches!(cadence, Cadence::Quarterly | Cadence::HalfYearly)
        && (strength < KeyStrength::Iban || !stats::within_five_percent(&kept_magnitudes))
    {
        return None;
    }
    let certain = strength >= KeyStrength::Iban && perfect && kept.len() >= 3 && level.exact;
    let cv = stats::coefficient_of_variation(&kept_magnitudes[level.start..]);
    let latest = kept.last().expect("fit has members");
    let last_date = latest.date();
    let due = cadence::nth_after(cadence, anchor, last_date, periods_until_ended)
        + Days::new(cadence.tolerance_days() as u64);
    Some(DetectedSeries {
        key: key.clone(),
        kind: SeriesKind::Fixed { amount: latest.tx.data.amount },
        cadence,
        anchor,
        members: kept.iter().map(|m| m.tx.id).collect(),
        outliers: outlier_idx.iter().map(|&i| members[i].tx.id).collect(),
        account: latest.tx.account_id,
        confidence: confidence(strength, regularity, cv, kept.len(), certain),
        certain,
        ended: data_date > due,
        last_date,
        display_name: series_name(&kept),
    })
}

/// Most frequent raw name (ties: the most recent), legal forms trimmed; empty when no member
/// has a name.
fn series_name(members: &[Member]) -> String {
    let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
    for (i, name) in members.iter().enumerate().filter_map(|(i, m)| m.name.map(|n| (i, n))) {
        let entry = counts.entry(name).or_insert((0, i));
        entry.0 += 1;
        entry.1 = i;
    }
    counts.into_iter().max_by_key(|&(_, rank)| rank).map_or_else(String::new, |(name, _)| display_name(name))
}
