//! The balance forecast engine (balance-forecast spec, design D1 to D3).
//!
//! Pure and deterministic: the caller gathers accounts, series occurrences, planned entries and
//! the unassigned baseline; [`forecast`] simulates every day per account and scenario and derives
//! the numbers on the overview.

use std::collections::HashMap;

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use super::planned::{
    PlannedEntry, PlannedId, PlannedKind, range_bounds, range_mid_amount, range_mid_date, recurring_dates,
};
use crate::{AccountId, AccountKind, Money};

/// One of the three daily scenarios. `index()` is the position in every `[Money; 3]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scenario {
    Expected,
    Cautious,
    Optimistic,
}

impl Scenario {
    pub const ALL: [Scenario; 3] = [Scenario::Expected, Scenario::Cautious, Scenario::Optimistic];

    pub const fn index(self) -> usize {
        match self {
            Scenario::Expected => 0,
            Scenario::Cautious => 1,
            Scenario::Optimistic => 2,
        }
    }
}

/// Signed amounts per scenario (expenses negative).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioAmounts {
    pub expected: Money,
    pub cautious: Money,
    pub optimistic: Money,
}

impl ScenarioAmounts {
    /// The same amount in every scenario (fixed series, planned one-off and recurring entries).
    pub const fn fixed(amount: Money) -> Self {
        Self { expected: amount, cautious: amount, optimistic: amount }
    }

    pub const fn get(self, scenario: Scenario) -> Money {
        match scenario {
            Scenario::Expected => self.expected,
            Scenario::Cautious => self.cautious,
            Scenario::Optimistic => self.optimistic,
        }
    }

    pub const fn as_array(self) -> [Money; 3] {
        [self.expected, self.cautious, self.optimistic]
    }
}

/// Default settlement day of a credit card when past settlements show none.
pub const DEFAULT_SETTLEMENT_DAY: u32 = 2;

/// An account as the forecast sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForecastAccount {
    pub id: AccountId,
    /// Shown as the name of the card's settlement events.
    pub name: String,
    pub kind: AccountKind,
    /// Balance at the end of `data_date` (see [`start_point`]).
    pub start_balance: Money,
    /// Last day the bank data covers; the simulation books from the day after.
    pub data_date: NaiveDate,
    /// For a credit card: the account that settles it.
    pub settlement_account: Option<AccountId>,
    /// For a credit card: day of month of the settlement, clamped to the month's last day.
    pub settlement_day: u32,
    /// For a credit card exported later than its settlement account: settlements the card data
    /// already shows (date, amount received) that the settlement account's data does not yet.
    /// They are debited there.
    pub unseen_settlements: Vec<(NaiveDate, Money)>,
}

/// Upcoming occurrences of one counting series (fixed series or group).
///
/// The caller passes only occurrences not yet booked: upcoming ones and pending (late) ones.
/// Pending occurrences on or before the account's data date book on the day after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecurringInput {
    pub name: String,
    /// The account of the series' latest occurrence.
    pub account: AccountId,
    pub occurrences: Vec<NaiveDate>,
    /// Fixed series pass the same amount thrice; groups their estimate, p80 and p20.
    pub amounts: ScenarioAmounts,
}

/// Estimated monthly spending that belongs to no counting series, transfer or matched entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnassignedBaseline {
    /// Monthly amount per scenario (negative).
    pub per_month: ScenarioAmounts,
    /// Unassigned debits per account over the same months; the estimate is split by these
    /// weights (only their magnitude counts). With no usable weight the whole estimate books on
    /// the first checking account, else the first account.
    pub account_weights: Vec<(AccountId, Money)>,
}

/// Computes the unassigned baseline from monthly sums of unassigned debits (last 6 full months)
/// and the same debits summed per account.
///
/// Only magnitudes count, so sums may be given positive or negative. Expected is the median
/// (mean of the two middle months for an even count, truncated to cents), cautious the 80th and
/// optimistic the 20th percentile (nearest rank). The returned amounts are negative.
pub fn unassigned_baseline(monthly_sums: &[Money], per_account: &[(AccountId, Money)]) -> UnassignedBaseline {
    let mut sums: Vec<i64> = monthly_sums.iter().map(|m| m.cents().abs()).collect();
    sums.sort_unstable();
    let per_month = if sums.is_empty() {
        ScenarioAmounts::default()
    } else {
        let n = sums.len();
        let median = if n % 2 == 1 { sums[n / 2] } else { sums[n / 2 - 1].midpoint(sums[n / 2]) };
        let rank = |p: usize| sums[(p * n).div_ceil(100).clamp(1, n) - 1];
        ScenarioAmounts {
            expected: Money::from_cents(-median),
            cautious: Money::from_cents(-rank(80)),
            optimistic: Money::from_cents(-rank(20)),
        }
    };
    UnassignedBaseline { per_month, account_weights: per_account.to_vec() }
}

/// Everything the engine books.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForecastInput {
    pub accounts: Vec<ForecastAccount>,
    /// Counting series only (rejected and ended series are left out by the caller).
    pub recurring: Vec<RecurringInput>,
    /// Planned entries; done entries are ignored.
    pub planned: Vec<PlannedEntry>,
    /// `None` when "Include unassigned spending" is off.
    pub unassigned: Option<UnassignedBaseline>,
}

/// Forecast length (setting "Horizon").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Horizon {
    Six,
    #[default]
    Twelve,
    TwentyFour,
}

impl Horizon {
    pub const fn months(self) -> u32 {
        match self {
            Horizon::Six => 6,
            Horizon::Twelve => 12,
            Horizon::TwentyFour => 24,
        }
    }

    pub const fn from_months(months: u32) -> Option<Self> {
        match months {
            6 => Some(Horizon::Six),
            12 => Some(Horizon::Twelve),
            24 => Some(Horizon::TwentyFour),
            _ => None,
        }
    }
}

/// Default buffer: 1,000 units of the default currency, the euro.
pub const DEFAULT_BUFFER: Money = Money::euros(1000);

/// Data older than this many days before today is stale.
pub const STALE_AFTER_DAYS: i64 = 7;

/// Days ahead of today listed in [`Forecast::next_events`].
pub const NEXT_EVENTS_DAYS: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastSettings {
    pub buffer: Money,
    pub horizon: Horizon,
    /// "Free to spend" is rounded down to a multiple of this: 10 units of the currency.
    pub rounding: Money,
}

impl Default for ForecastSettings {
    /// For the euro: a buffer of 1,000 €, rounded to whole 10 €.
    fn default() -> Self {
        Self { buffer: DEFAULT_BUFFER, horizon: Horizon::default(), rounding: Money::euros(10) }
    }
}

/// Balances at the end of one day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayPoint {
    pub date: NaiveDate,
    /// In the order of [`ForecastInput::accounts`], indexed by [`Scenario::index`].
    pub per_account: Vec<[Money; 3]>,
    pub total: [Money; 3],
}

/// Where a forecast event comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventKind {
    Series,
    Planned(PlannedId),
    /// The card's balance is settled from the event's account.
    Settlement {
        card: AccountId,
    },
}

/// A booking within the next 30 days, as seen in the expected scenario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForecastEvent {
    pub date: NaiveDate,
    /// Series or entry name; the card's name for a settlement.
    pub name: String,
    /// Expected amount; for a settlement the amount leaving the settlement account.
    pub amount: Money,
    pub account: AccountId,
    pub kind: EventKind,
    /// Its own date had passed (pending occurrence, overdue entry), so it books on the day after
    /// the data date.
    pub late: bool,
}

impl ForecastEvent {
    pub fn is_settlement(&self) -> bool {
        matches!(self.kind, EventKind::Settlement { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forecast {
    pub today: NaiveDate,
    pub horizon_end: NaiveDate,
    /// Every day from the oldest data date to the horizon end.
    pub days: Vec<DayPoint>,
    /// "Free to spend": the lowest cautious total minus the buffer, floored to
    /// [`ForecastSettings::rounding`], at least 0.
    pub free_to_spend: Money,
    /// Lowest cautious total from today to the horizon end (first such day).
    pub lowest: (NaiveDate, Money),
    /// Totals on the horizon end.
    pub end: [Money; 3],
    /// First day from today on with a cautious total below the buffer, and the shortfall.
    pub tight: Option<(NaiveDate, Money)>,
    pub oldest_data_date: NaiveDate,
    /// The oldest data date is more than 7 days before today.
    pub stale: bool,
    /// Bookings from today to today + 30 days, sorted by date, account and name. The daily
    /// unassigned estimate is not listed.
    pub next_events: Vec<ForecastEvent>,
}

impl Forecast {
    pub fn day(&self, date: NaiveDate) -> Option<&DayPoint> {
        let first = self.days.first()?.date;
        let index = usize::try_from((date - first).num_days()).ok()?;
        self.days.get(index)
    }
}

/// Data date and start balance of an account (Forecast start).
///
/// The data date is the later of the balance date and the newest booking; the start balance is
/// the balance plus the bookings after the balance date (bookings on or before it are already in
/// the balance and are ignored).
pub fn start_point(
    balance: Money,
    balance_date: NaiveDate,
    later_bookings: &[(NaiveDate, Money)],
) -> (NaiveDate, Money) {
    later_bookings
        .iter()
        .filter(|(date, _)| *date > balance_date)
        .fold((balance_date, balance), |(data_date, amount), &(date, booking)| (data_date.max(date), amount + booking))
}

/// Last day of the month that lies `horizon` months after `today`.
pub fn horizon_end(today: NaiveDate, horizon: Horizon) -> NaiveDate {
    first_of_month(today)
        .checked_add_months(Months::new(horizon.months() + 1))
        .and_then(|d| d.pred_opt())
        .expect("horizon end within the date range")
}

fn first_of_month(date: NaiveDate) -> NaiveDate {
    date.with_day(1).expect("every month has a first day")
}

fn days_in_month(date: NaiveDate) -> u32 {
    let first = first_of_month(date);
    let next = first.checked_add_months(Months::new(1)).expect("date within range");
    (next - first).num_days() as u32
}

fn next_day(date: NaiveDate) -> NaiveDate {
    date.succ_opt().expect("date within range")
}

/// Share of `monthly` booked on day `day` of a month with `days` days, so that the month's
/// bookings add up to exactly `monthly`.
fn spread(monthly: i64, day: u32, days: u32) -> i64 {
    let cumulative = |k: u32| (i128::from(monthly) * i128::from(k)).div_euclid(i128::from(days));
    (cumulative(day) - cumulative(day - 1)) as i64
}

/// Splits `total` cents by weights (largest remainder), so the parts add up to `total` exactly.
fn split(total: i64, weights: &[(usize, i64)]) -> Vec<(usize, i64)> {
    let sum: i128 = weights.iter().map(|&(_, w)| i128::from(w)).sum();
    if sum == 0 {
        return Vec::new();
    }
    let magnitude = i128::from(total.abs());
    let mut parts: Vec<(usize, i128, i128)> =
        weights.iter().map(|&(a, w)| (a, magnitude * i128::from(w) / sum, magnitude * i128::from(w) % sum)).collect();
    let rest = magnitude - parts.iter().map(|p| p.1).sum::<i128>();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|&i, &j| parts[j].2.cmp(&parts[i].2).then(i.cmp(&j)));
    for &i in order.iter().take(rest as usize) {
        parts[i].1 += 1;
    }
    parts.into_iter().map(|(a, part, _)| (a, part as i64 * total.signum())).collect()
}

/// Per-day, per-account deltas of the simulation.
struct Ledger {
    start: NaiveDate,
    end: NaiveDate,
    accounts: usize,
    deltas: Vec<[i64; 3]>,
}

impl Ledger {
    fn book(&mut self, account: usize, scenario: Scenario, date: NaiveDate, amount: Money) {
        if date < self.start || date > self.end {
            return;
        }
        let day = (date - self.start).num_days() as usize;
        self.deltas[day * self.accounts + account][scenario.index()] += amount.cents();
    }
}

/// Bookings of one source per scenario: `(date, amount)` indexed by [`Scenario::index`].
type Bookings = [(NaiveDate, Money); 3];

/// Planned range per scenario (design D2): expected at mid amount on mid date; cautious at the
/// larger magnitude on the first day for expenses, the smaller one on the last day for income;
/// optimistic the opposite.
fn range_bookings(min: Money, max: Money, from: NaiveDate, to: NaiveDate) -> Bookings {
    let (small, large) = range_bounds(min, max);
    let (from, to) = (from.min(to), from.max(to));
    let expected = (range_mid_date(from, to), range_mid_amount(min, max));
    if large > Money::ZERO { [expected, (to, small), (from, large)] } else { [expected, (from, large), (to, small)] }
}

/// Simulates every day from the oldest data date to the horizon end and derives the overview
/// numbers (design D1 to D3).
///
/// Bookings on or before an account's data date are already in its start balance; pending
/// series occurrences and open one-off and range entries whose date has passed book on the day
/// after the data date instead. Recurring entries book their occurrences after the data
/// date. A card settlement moves the card's balance at the start of its settlement day (before
/// that day's bookings) to the settlement account; when the settlement account's data already
/// covers that day, the money only leaves the card.
pub fn forecast(input: &ForecastInput, settings: &ForecastSettings, today: NaiveDate) -> Forecast {
    let accounts = &input.accounts;
    let n_acc = accounts.len();
    let start = accounts.iter().map(|a| a.data_date).min().unwrap_or(today);
    let end = horizon_end(today, settings.horizon).max(start);
    let n_days = (end - start).num_days() as usize + 1;
    let index: HashMap<AccountId, usize> = accounts.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
    let next_until = today.checked_add_days(Days::new(NEXT_EVENTS_DAYS)).unwrap_or(end);
    let listed = |date: NaiveDate| today <= date && date <= next_until;

    let mut ledger = Ledger { start, end, accounts: n_acc, deltas: vec![[0; 3]; n_days * n_acc] };
    let mut events = Vec::new();

    // Books one source on an account, moving passed dates to the day after the data date.
    let mut book = |ledger: &mut Ledger, acc: usize, bookings: Bookings, name: &str, kind: EventKind| {
        let first_open = next_day(accounts[acc].data_date);
        for scenario in Scenario::ALL {
            let (date, amount) = bookings[scenario.index()];
            ledger.book(acc, scenario, date.max(first_open), amount);
        }
        let (date, amount) = bookings[Scenario::Expected.index()];
        let late = date < first_open;
        let date = date.max(first_open);
        if listed(date) && date <= end {
            events.push(ForecastEvent { date, name: name.to_owned(), amount, account: accounts[acc].id, kind, late });
        }
    };

    for series in &input.recurring {
        let Some(&acc) = index.get(&series.account) else { continue };
        let amounts = series.amounts.as_array();
        for &date in &series.occurrences {
            let bookings = [(date, amounts[0]), (date, amounts[1]), (date, amounts[2])];
            book(&mut ledger, acc, bookings, &series.name, EventKind::Series);
        }
    }

    for entry in input.planned.iter().filter(|e| e.is_open()) {
        let Some(&acc) = index.get(&entry.account) else { continue };
        let kind = EventKind::Planned(entry.id);
        match entry.kind {
            PlannedKind::Once { amount, date } => book(&mut ledger, acc, [(date, amount); 3], &entry.name, kind),
            PlannedKind::Recurring { amount, cadence, first, end: last } => {
                for date in recurring_dates(first, cadence, last, accounts[acc].data_date, end) {
                    book(&mut ledger, acc, [(date, amount); 3], &entry.name, kind);
                }
            }
            PlannedKind::Range { min, max, from, to } => {
                book(&mut ledger, acc, range_bookings(min, max, from, to), &entry.name, kind);
            }
        }
    }

    if let Some(baseline) = &input.unassigned {
        book_unassigned(&mut ledger, accounts, &index, baseline);
    }

    // Card settlements: (card, settlement account).
    let settlements: Vec<(usize, usize)> = accounts
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind == AccountKind::CreditCard)
        .filter_map(|(card, a)| Some((card, *index.get(&a.settlement_account?)?)))
        .filter(|&(card, target)| card != target)
        .collect();
    // Settlements inside the card's data: the card was already emptied, the settlement account
    // pays them when its own data does not show them yet.
    for &(card, target) in &settlements {
        for &(date, received) in &accounts[card].unseen_settlements {
            if date > accounts[target].data_date {
                let kind = EventKind::Settlement { card: accounts[card].id };
                book(&mut ledger, target, [(date, -received); 3], &accounts[card].name, kind);
            }
        }
    }

    let mut balances: Vec<[i64; 3]> = accounts.iter().map(|a| [a.start_balance.cents(); 3]).collect();
    let mut days = Vec::with_capacity(n_days);
    let mut date = start;
    for day in 0..n_days {
        for &(card, target) in &settlements {
            let account = &accounts[card];
            if date <= account.data_date || date.day() != account.settlement_day.clamp(1, days_in_month(date)) {
                continue;
            }
            let moved = std::mem::take(&mut balances[card]);
            if date > accounts[target].data_date {
                for s in 0..3 {
                    balances[target][s] += moved[s];
                }
                if moved[0] != 0 && listed(date) {
                    events.push(ForecastEvent {
                        date,
                        name: account.name.clone(),
                        amount: Money::from_cents(moved[0]),
                        account: accounts[target].id,
                        kind: EventKind::Settlement { card: account.id },
                        late: false,
                    });
                }
            }
        }
        let mut total = [Money::ZERO; 3];
        let mut per_account = Vec::with_capacity(n_acc);
        for (acc, balance) in balances.iter_mut().enumerate() {
            let delta = ledger.deltas[day * n_acc + acc];
            let mut point = [Money::ZERO; 3];
            for s in 0..3 {
                balance[s] += delta[s];
                point[s] = Money::from_cents(balance[s]);
                total[s] += point[s];
            }
            per_account.push(point);
        }
        days.push(DayPoint { date, per_account, total });
        date = next_day(date);
    }

    derive(days, events, settings, today, start, end)
}

/// Books the unassigned baseline daily from each account's data date on.
fn book_unassigned(
    ledger: &mut Ledger,
    accounts: &[ForecastAccount],
    index: &HashMap<AccountId, usize>,
    baseline: &UnassignedBaseline,
) {
    let mut weights: Vec<(usize, i64)> = Vec::new();
    for &(id, weight) in &baseline.account_weights {
        let Some(&acc) = index.get(&id) else { continue };
        if weight.cents() == 0 {
            continue;
        }
        match weights.iter_mut().find(|(a, _)| *a == acc) {
            Some(w) => w.1 += weight.cents().abs(),
            None => weights.push((acc, weight.cents().abs())),
        }
    }
    if weights.is_empty() {
        let fallback = accounts.iter().position(|a| a.kind == AccountKind::Checking);
        let Some(acc) = fallback.or((!accounts.is_empty()).then_some(0)) else { return };
        weights.push((acc, 1));
    }
    for scenario in Scenario::ALL {
        for (acc, monthly) in split(baseline.per_month.get(scenario).cents(), &weights) {
            if monthly == 0 {
                continue;
            }
            let mut date = next_day(accounts[acc].data_date);
            while date <= ledger.end {
                let amount = spread(monthly, date.day(), days_in_month(date));
                ledger.book(acc, scenario, date, Money::from_cents(amount));
                date = next_day(date);
            }
        }
    }
}

/// Free to spend, lowest point, warnings and staleness (design D3).
fn derive(
    days: Vec<DayPoint>,
    mut next_events: Vec<ForecastEvent>,
    settings: &ForecastSettings,
    today: NaiveDate,
    start: NaiveDate,
    end: NaiveDate,
) -> Forecast {
    let cautious = Scenario::Cautious.index();
    // Days before today are already history in reality and do not count.
    let from = usize::try_from((today - start).num_days()).unwrap_or(0).min(days.len() - 1);
    let window = &days[from..];
    let mut lowest = (window[0].date, window[0].total[cautious]);
    for day in window {
        if day.total[cautious] < lowest.1 {
            lowest = (day.date, day.total[cautious]);
        }
    }
    let free_to_spend = (lowest.1 - settings.buffer).floor_to(settings.rounding.cents()).max(Money::ZERO);
    let tight = window
        .iter()
        .find(|day| day.total[cautious] < settings.buffer)
        .map(|day| (day.date, settings.buffer - day.total[cautious]));
    next_events.sort_by(|a, b| (a.date, a.account, &a.name).cmp(&(b.date, b.account, &b.name)));
    Forecast {
        today,
        horizon_end: end,
        end: days[days.len() - 1].total,
        days,
        free_to_spend,
        lowest,
        tight,
        oldest_data_date: start,
        stale: (today - start).num_days() > STALE_AFTER_DAYS,
        next_events,
    }
}

#[cfg(test)]
mod tests;
