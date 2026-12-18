//! Parts of one counterparty (recurrence-detection: Parts by amount, User series).
//!
//! One merchant can carry several subscriptions (several creators on one platform, an app store,
//! a shop with a membership). When the bookings of a counterparty are no fixed series as a whole,
//! each amount that recurs on its own becomes a part with its own key. The user's own series
//! ("Make recurring") take their bookings first.

use std::collections::{BTreeMap, HashMap};

use chrono::{Days, NaiveDate};

use super::{
    DetectedSeries, Member, SeriesKind, cadence, fixed_series, group, recent_series, series_name,
    stats::{self, confidence},
};
use super::{SeriesKey, SeriesRule, rule_amount};

/// Bookings an automatic part needs.
const MIN_PART_MEMBERS: usize = 3;

/// Splits the bookings of the counterparty `key` (no part) into keyed groups: the user's series of
/// this counterparty, automatic parts, and the rest under `key` itself.
pub(super) fn split<'a>(
    key: &SeriesKey,
    members: Vec<Member<'a>>,
    rules: &HashMap<SeriesKey, SeriesRule>,
    data_date: NaiveDate,
) -> Vec<(SeriesKey, Vec<Member<'a>>)> {
    let mut out = Vec::new();
    // A booking several user series take goes to one with a purpose text, then to the one whose
    // amount range it is nearest the middle of.
    let own: Vec<(&SeriesKey, &SeriesRule)> =
        rules.iter().filter(|(k, _)| k.part.is_some() && k.base() == *key).collect();
    let mut by_rule: BTreeMap<&SeriesKey, Vec<Member>> = BTreeMap::new();
    let mut rest = Vec::new();
    for m in members {
        let best = own
            .iter()
            .filter(|(_, r)| r.takes(m.tx))
            .min_by_key(|(k, r)| (r.purpose.is_none(), (m.magnitude() - r.centre()).abs(), *k));
        match best {
            Some((k, _)) => by_rule.entry(k).or_default().push(m),
            None => rest.push(m),
        }
    }
    let user_parts = by_rule.len();
    out.extend(by_rule.into_iter().map(|(k, ms)| (k.clone(), ms)));
    rest.sort_by_key(|m| (m.date(), m.tx.id));
    if rest.len() < MIN_PART_MEMBERS {
        out.push((key.clone(), rest));
        return out;
    }
    // Amounts that are a fixed series on their own, without outliers.
    let mut left = Vec::new();
    let mut found = Vec::new();
    for cluster in amount_clusters(&rest) {
        let own = cluster.len() >= MIN_PART_MEMBERS
            && same_price(&cluster)
            && fixed_series(key, &cluster, data_date).is_some_and(|s| s.outliers.is_empty());
        if own { found.push(cluster) } else { left.extend(cluster) }
    }
    let mut found = join_price_changes(key, found, data_date);
    // User series count as subscriptions here: the others stay parts when the user splits one off.
    let several = found.len() + user_parts >= 2;
    match found.len() {
        0 => out.push((key.clone(), rest)),
        // Several subscriptions: one part each, the rest stays with the counterparty.
        _ if several => {
            out.extend(found.into_iter().map(|(price, c)| (key.with_part(price), c)));
            left.sort_by_key(|m| (m.date(), m.tx.id));
            out.push((key.clone(), left));
        }
        // One subscription among other bookings is the counterparty's series, unless the
        // counterparty is one as a whole (outliers set aside), a spending group, or it is `superseded`.
        _ if fixed_series(key, &rest, data_date).is_none()
            && group::group_series(key, &rest, data_date, None).is_none()
            && !superseded(key, &found[0].1, &rest, data_date) =>
        {
            out.push((key.clone(), found.pop().expect("one found").1));
        }
        _ => out.push((key.clone(), rest)),
    }
    out
}

/// Whether the single amount group `part` of a counterparty has ended while the counterparty's
/// last months are a current series (recurrence-detection: Long histories): an old level paid to
/// the cent must not hide a salary or rent whose amounts now differ a little. An ended group
/// with nothing current after it stays the counterparty's series, so it is still shown as ended.
fn superseded(key: &SeriesKey, part: &[Member], rest: &[Member], data_date: NaiveDate) -> bool {
    fixed_series(key, part, data_date).is_some_and(|s| s.ended)
        && recent_series(key, rest, data_date, None).is_some_and(|s| !s.ended)
}

/// One subscription whose price changed is two amount groups, one after the other: joined when
/// together they are still a fixed series without outliers. Each result carries the first price,
/// the part's identity: user decisions are stored under it, so later prices must not change it.
fn join_price_changes<'a>(
    key: &SeriesKey,
    mut found: Vec<Vec<Member<'a>>>,
    data_date: NaiveDate,
) -> Vec<(i64, Vec<Member<'a>>)> {
    found.sort_by_key(|c| c[0].date());
    let mut out: Vec<(i64, Vec<Member>)> = Vec::new();
    for cluster in found {
        if let Some((_, prev)) = out.last_mut()
            && prev.last().is_some_and(|m| m.date() < cluster[0].date())
        {
            let joined: Vec<Member> = prev.iter().chain(&cluster).copied().collect();
            if fixed_series(key, &joined, data_date).is_some_and(|s| s.outliers.is_empty()) {
                *prev = joined;
                continue;
            }
        }
        out.push((typical(&cluster), cluster));
    }
    out
}

/// Members grouped by magnitude: sorted by amount, a new group starts more than 5 % above the
/// first amount of the current one. Each group keeps date order.
fn amount_clusters<'a>(members: &[Member<'a>]) -> Vec<Vec<Member<'a>>> {
    let mut sorted = members.to_vec();
    sorted.sort_by_key(Member::magnitude);
    let mut clusters: Vec<Vec<Member>> = Vec::new();
    let mut start = 0;
    for m in sorted {
        if clusters.is_empty() || (m.magnitude() - start) * 100 > 5 * start {
            start = m.magnitude();
            clusters.push(Vec::new());
        }
        clusters.last_mut().expect("pushed above").push(m);
    }
    for c in &mut clusters {
        c.sort_by_key(|m| (m.date(), m.tx.id));
    }
    clusters
}

/// A subscription costs the same to the cent; purchases that happen to cost about the same rarely
/// do. At least [`MIN_PART_MEMBERS`] and 3/4 of the members carry the typical amount exactly.
fn same_price(members: &[Member]) -> bool {
    let price = typical(members);
    let exact = members.iter().filter(|m| m.magnitude() == price).count();
    exact >= MIN_PART_MEMBERS && exact * 4 >= members.len() * 3
}

/// The most frequent magnitude of one amount group (ties: the latest).
fn typical(members: &[Member]) -> i64 {
    let mut counts: HashMap<i64, (usize, usize)> = HashMap::new();
    for (i, m) in members.iter().enumerate() {
        let entry = counts.entry(m.magnitude()).or_insert((0, i));
        entry.0 += 1;
        entry.1 = i;
    }
    counts.into_iter().max_by_key(|&(_, rank)| rank).map_or(0, |(cents, _)| cents)
}

/// A user series: the rule's cadence (with "Auto" the one its bookings fit, else the stored one),
/// the anchor of its bookings, the rule's amount, no acceptance rule and no outliers. `None`
/// without bookings. `members` sorted by date.
pub(super) fn user_series(
    key: &SeriesKey,
    rule: &SeriesRule,
    members: &[Member],
    data_date: NaiveDate,
) -> Option<DetectedSeries> {
    let latest = members.last()?;
    let dates: Vec<NaiveDate> = members.iter().map(Member::date).collect();
    let cadence = if rule.auto { cadence::loose_fit(&dates).unwrap_or(rule.cadence) } else { rule.cadence };
    let amounts: Vec<(NaiveDate, crate::Money)> = members.iter().map(|m| (m.date(), m.tx.data.amount)).collect();
    let fit = cadence::fit(&dates, cadence);
    let regularity = if fit.intervals() == 0 { 1.0 } else { fit.fitting as f64 / fit.intervals() as f64 };
    let magnitudes: Vec<i64> = members.iter().map(Member::magnitude).collect();
    let strength = members.iter().map(|m| m.strength).min().expect("members checked above");
    let last_date = latest.date();
    let due = cadence::nth_after(cadence, fit.anchor, last_date, 2) + Days::new(cadence.tolerance_days() as u64);
    Some(DetectedSeries {
        key: key.clone(),
        kind: SeriesKind::Fixed { amount: rule_amount(&amounts, rule.amount)? },
        cadence,
        anchor: fit.anchor,
        members: members.iter().map(|m| m.tx.id).collect(),
        outliers: Vec::new(),
        account: latest.tx.account_id,
        confidence: confidence(
            strength,
            regularity,
            stats::coefficient_of_variation(&magnitudes),
            members.len(),
            false,
        ),
        certain: false,
        ended: data_date > due,
        last_date,
        display_name: series_name(members),
    })
}
