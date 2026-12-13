//! Everything derived from the stored data: detected series with the user's decisions, planned
//! entries with match suggestions, and the forecast (add-recurrence-detection D4, add-balance-
//! forecast D1–D4). [`Analysis::compute`] is a pure function of [`AnalysisInput`], so it is tested
//! without GPUI and runs again after every change.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use restgeld_core::{
    Account, AccountId, AccountKind, Balance, Currency, Money, Transaction, TransactionId,
    detect::{self, DetectOptions, DetectedSeries, DetectionMode, EstimateChoice, SeriesKey, SeriesKind, UserDecision},
    forecast::{
        self, DEFAULT_SETTLEMENT_DAY, Forecast, ForecastAccount, ForecastInput, ForecastSettings, Horizon, PlannedId,
        RecurringInput, ScenarioAmounts, UnassignedBaseline,
    },
};
use restgeld_store::{MemberOverrides, PlannedRecord, SeriesDecision, Store, StoreError};
use serde::{Deserialize, Serialize};

/// Forecast and detection settings (balance-forecast: Forecast settings, detection-review:
/// Detection settings). Stored in the settings file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForecastPrefs {
    pub buffer_cents: i64,
    pub horizon_months: u32,
    /// "Include unassigned spending", off by default: restgeld is about spending that
    /// is not routine, so an average of it should not quietly fill the forecast.
    pub unassigned: bool,
    /// Past range of the chart in months (3, 6 or 12).
    pub past_months: u32,
    pub detection_mode: DetectionMode,
    /// Confidence threshold for "Automatic" (0..=100, default 0).
    pub threshold: u8,
}

impl Default for ForecastPrefs {
    fn default() -> Self {
        Self {
            buffer_cents: forecast::DEFAULT_BUFFER.cents(),
            horizon_months: 12,
            unassigned: false,
            past_months: 6,
            detection_mode: DetectionMode::Automatic,
            threshold: 0,
        }
    }
}

impl ForecastPrefs {
    /// `buffer_cents` is in the smallest unit of `currency`; "Free to spend" rounds to 10 units.
    pub fn settings(&self, currency: Currency) -> ForecastSettings {
        ForecastSettings {
            buffer: Money::from_cents(self.buffer_cents.max(0)),
            horizon: Horizon::from_months(self.horizon_months).unwrap_or_default(),
            rounding: Money::from_cents(10 * currency.unit()),
        }
    }

    /// The buffer keeps the number the user sees when the currency changes (currency: Fixed
    /// amounts in currency units): 1,000 € become 1,000 ¥. Going to fewer decimals cuts the
    /// fraction.
    pub fn rescale_buffer(&mut self, from: Currency, to: Currency) {
        let (from, to) = (from.unit(), to.unit());
        self.buffer_cents =
            if to >= from { self.buffer_cents.saturating_mul(to / from) } else { self.buffer_cents / (from / to) };
    }
}

/// Where a series card is listed on "Detected" (design D4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// "To review": undecided and not certain.
    Review,
    /// "Detected with certainty": certain or confirmed.
    Sure,
    Rejected,
    Ended,
}

/// A detected series with what the user decided about it.
#[derive(Clone, Debug, PartialEq)]
pub struct SeriesView {
    pub detected: DetectedSeries,
    pub decision: SeriesDecision,
    /// User name, else the detected display name.
    pub name: String,
    /// Expected amount per occurrence or period (user amount, else the fixed amount or the chosen
    /// group estimate); negative for spending.
    pub amount: Money,
    pub counts: bool,
    pub section: Section,
    /// Amounts of the latest (up to 8) members, oldest first, for the mini bar chart.
    pub recent: Vec<Money>,
    /// The user created it from a transaction ("Make recurring"); deleting replaces rejecting.
    pub manual: bool,
}

impl SeriesView {
    pub fn key(&self) -> &SeriesKey {
        &self.detected.key
    }

    pub fn is_group(&self) -> bool {
        matches!(self.detected.kind, SeriesKind::Group { .. })
    }

    /// The series with the user's cadence and anchor edits applied.
    pub fn effective(&self) -> DetectedSeries {
        let mut s = self.detected.clone();
        if let Some(c) = self.decision.user_cadence {
            s.cadence = c;
        }
        if let Some(a) = self.decision.user_anchor {
            s.anchor = a;
        }
        s
    }

    /// Per-scenario amounts for the forecast (design D2).
    pub fn scenario_amounts(&self) -> ScenarioAmounts {
        match self.detected.kind {
            SeriesKind::Group { cautious, optimistic, .. } if self.decision.user_amount.is_none() => {
                ScenarioAmounts { expected: self.amount, cautious, optimistic }
            }
            _ => ScenarioAmounts::fixed(self.amount),
        }
    }
}

/// What [`Analysis::compute`] needs, read from the store in one go.
#[derive(Clone, Debug, Default)]
pub struct AnalysisInput {
    pub accounts: Vec<Account>,
    pub balances: Vec<(AccountId, Option<Balance>)>,
    /// Newest first, as the store returns them.
    pub transactions: Vec<Transaction>,
    pub decisions: HashMap<SeriesKey, SeriesDecision>,
    pub merges: HashMap<SeriesKey, SeriesKey>,
    pub overrides: MemberOverrides,
    /// The user's own series ("Make recurring") with their rule.
    pub rules: HashMap<SeriesKey, detect::SeriesRule>,
    pub planned: Vec<PlannedRecord>,
    pub rejections: HashSet<(PlannedId, TransactionId)>,
    /// Real end-of-day balances per account for the last 12 months up to its balance date.
    pub history: Vec<(AccountId, Vec<(NaiveDate, Money)>)>,
    pub prefs: ForecastPrefs,
    /// The app's currency: `accounts` are the ones in it.
    pub currency: Currency,
    pub today: NaiveDate,
}

impl AnalysisInput {
    /// `accounts` are the counted ones (in `currency`); planned entries of other accounts are
    /// left out (currency: Accounts in another currency).
    pub fn load(
        store: &Store,
        accounts: &[Account],
        balances: &[(AccountId, Option<Balance>)],
        transactions: &[Transaction],
        prefs: ForecastPrefs,
        currency: Currency,
        today: NaiveDate,
    ) -> Result<Self, StoreError> {
        let mut planned = store.planned_entries()?;
        planned.retain(|r| accounts.iter().any(|a| a.id == r.entry.account));
        Ok(Self {
            accounts: accounts.to_vec(),
            balances: balances.to_vec(),
            transactions: transactions.to_vec(),
            decisions: store.series_decisions()?,
            merges: store.series_merges()?,
            overrides: store.member_overrides()?,
            rules: store.series_rules()?,
            planned,
            rejections: store.planned_rejections()?,
            history: accounts
                .iter()
                .map(|a| Ok((a.id, store.daily_history(a.id, today - Months::new(12))?)))
                .collect::<Result<_, StoreError>>()?,
            prefs,
            currency,
            today,
        })
    }
}

/// Derived state shown by "Overview", "Detected", "Planned" and the series tags in "Transactions".
#[derive(Clone, Debug, Default)]
pub struct Analysis {
    /// Sorted: by section, then confidence (highest first), then name.
    pub series: Vec<SeriesView>,
    /// Transaction → index into `series`.
    pub tx_series: HashMap<TransactionId, usize>,
    pub planned: Vec<PlannedRecord>,
    /// Suggested `(entry, transaction)` pairs.
    pub suggestions: Vec<(PlannedId, TransactionId)>,
    /// `None` until there is at least one account.
    pub forecast: Option<Forecast>,
    /// The unassigned-spending estimate the forecast uses (also when switched off, for display).
    pub unassigned: Option<UnassignedBaseline>,
    /// Newest booking date over all accounts (detection's data date).
    pub data_date: Option<NaiveDate>,
    /// Restored series whose stored restore date can be cleared (a newer booking arrived).
    pub restore_done: Vec<SeriesKey>,
    /// Real past balances per account (see [`AnalysisInput::history`]), for the chart.
    pub history: Vec<(AccountId, Vec<(NaiveDate, Money)>)>,
    /// What detection ran with, for [`detect::counterparty_key`] ("Make recurring").
    pub detect_options: DetectOptions,
}

fn section(d: &DetectedSeries, decision: &SeriesDecision) -> Section {
    if decision.decision == UserDecision::Rejected {
        Section::Rejected
    } else if d.ended {
        Section::Ended
    } else if d.certain || decision.decision == UserDecision::Confirmed {
        Section::Sure
    } else {
        Section::Review
    }
}

fn expected_amount(d: &DetectedSeries, decision: &SeriesDecision) -> Money {
    if let Some(a) = decision.user_amount {
        return a;
    }
    match d.kind {
        SeriesKind::Fixed { amount } => amount,
        SeriesKind::Group { average, cautious, .. } => match decision.estimate {
            EstimateChoice::Average => average,
            EstimateChoice::Cautious => cautious,
        },
    }
}

/// First day of the month `n` months before `d`'s month.
fn month_start_back(d: NaiveDate, n: u32) -> NaiveDate {
    d.with_day(1).expect("day 1 exists").checked_sub_months(Months::new(n)).expect("date in range")
}

/// Most common day of month among the last three settlements received by the card, else 2.
fn settlement_day(card: AccountId, transactions: &[Transaction]) -> u32 {
    let days: Vec<u32> = transactions
        .iter()
        .filter(|t| t.account_id == card && t.is_transfer && t.data.amount > Money::ZERO)
        .take(3)
        .map(|t| t.data.booking_date.day())
        .collect();
    let mut best = (0, DEFAULT_SETTLEMENT_DAY);
    for &d in &days {
        let n = days.iter().filter(|&&x| x == d).count();
        if n > best.0 {
            best = (n, d);
        }
    }
    best.1
}

impl Analysis {
    #[allow(clippy::too_many_lines)] // one pipeline, easier to follow in one place
    pub fn compute(input: &AnalysisInput) -> Self {
        let prefs = input.prefs;
        let Some(data_date) = input.transactions.iter().map(|t| t.data.booking_date).max() else {
            return Self::empty_forecast(input);
        };

        // Planned entries and suggestions first: matched transactions leave detection.
        let matched: HashSet<TransactionId> = input.planned.iter().filter_map(|r| r.entry.matched_tx).collect();
        let since = input.planned.iter().filter(|r| r.entry.is_open()).map(|r| r.created_at - Days::new(30)).min();
        let recent: Vec<Transaction> = since.map_or_else(Vec::new, |since| {
            input.transactions.iter().filter(|t| t.data.booking_date >= since && !t.is_transfer).cloned().collect()
        });
        let entries: Vec<_> = input.planned.iter().map(|r| r.entry.clone()).collect();
        let suggestions = forecast::match_candidates(&entries, &recent, &input.rejections);
        // Accounts are exported at different times: each series is judged by its own account.
        let mut account_data_dates: HashMap<AccountId, NaiveDate> = HashMap::new();
        for t in &input.transactions {
            let newest = account_data_dates.entry(t.account_id).or_insert(t.data.booking_date);
            *newest = (*newest).max(t.data.booking_date);
        }

        let options = DetectOptions {
            excluded: input.overrides.excluded.iter().chain(&matched).copied().collect(),
            reassigned: input.overrides.reassigned.clone(),
            merges: input.merges.clone(),
            card_accounts: input.accounts.iter().filter(|a| a.kind == AccountKind::CreditCard).map(|a| a.id).collect(),
            restored: input.decisions.iter().filter_map(|(k, d)| d.restored_at.map(|r| (k.clone(), r))).collect(),
            // A rhythm edited in "Detected" replaces the rule's (also "Auto"), so it also decides
            // when a user series has ended.
            rules: input
                .rules
                .iter()
                .map(|(k, rule)| {
                    let mut rule = rule.clone();
                    if let Some(c) = input.decisions.get(k).and_then(|d| d.user_cadence) {
                        (rule.cadence, rule.auto) = (c, false);
                    }
                    (k.clone(), rule)
                })
                .collect(),
            rhythms: input
                .decisions
                .iter()
                .filter(|(k, d)| !input.rules.contains_key(*k) && (d.user_cadence.is_some() || d.user_anchor.is_some()))
                .map(|(k, d)| (k.clone(), (d.user_cadence, d.user_anchor)))
                .collect(),
            account_data_dates: account_data_dates.clone(),
        };
        let detected = detect::detect(&input.transactions, &options, data_date);
        let detect_options = options;
        let by_id: HashMap<TransactionId, &Transaction> = input.transactions.iter().map(|t| (t.id, t)).collect();
        let mut series: Vec<SeriesView> = detected
            .into_iter()
            .map(|d| {
                let decision = input.decisions.get(&d.key).cloned().unwrap_or_default();
                let counts = d.counts(decision.decision, prefs.detection_mode, prefs.threshold);
                let recent = d
                    .members
                    .iter()
                    .rev()
                    .take(8)
                    .rev()
                    .filter_map(|id| by_id.get(id).map(|t| t.data.amount))
                    .collect();
                SeriesView {
                    manual: input.rules.contains_key(&d.key),
                    name: decision.user_name.clone().unwrap_or_else(|| d.display_name.clone()),
                    amount: expected_amount(&d, &decision),
                    section: section(&d, &decision),
                    counts,
                    recent,
                    decision,
                    detected: d,
                }
            })
            .collect();
        series.sort_by(|a, b| {
            (a.section as u8, std::cmp::Reverse(a.detected.confidence), a.name.to_lowercase()).cmp(&(
                b.section as u8,
                std::cmp::Reverse(b.detected.confidence),
                b.name.to_lowercase(),
            ))
        });
        let restore_done = series
            .iter()
            .filter(|s| s.decision.restored_at.is_some_and(|r| s.detected.last_date > r))
            .map(|s| s.key().clone())
            .collect();
        let mut tx_series = HashMap::new();
        for (i, s) in series.iter().enumerate() {
            for id in &s.detected.members {
                tx_series.insert(*id, i);
            }
        }

        // Unassigned spending: debits in no counting series, no transfer, no matched entry, over
        // the last 6 full months before the oldest data date.
        let accounts = forecast_accounts(input);
        let oldest = accounts.iter().map(|a| a.data_date).min().unwrap_or(data_date);
        let window_end = oldest.with_day(1).expect("day 1 exists");
        let window_start = month_start_back(oldest, 6);
        let counted: HashSet<TransactionId> =
            series.iter().filter(|s| s.counts).flat_map(|s| s.detected.members.iter().copied()).collect();
        let mut monthly: HashMap<(i32, u32), i64> = HashMap::new();
        let mut per_account: HashMap<AccountId, i64> = HashMap::new();
        for t in &input.transactions {
            let d = t.data.booking_date;
            if d < window_start
                || d >= window_end
                || t.data.amount >= Money::ZERO
                || t.is_transfer
                || counted.contains(&t.id)
                || matched.contains(&t.id)
            {
                continue;
            }
            *monthly.entry((d.year(), d.month())).or_default() += t.data.amount.cents();
            *per_account.entry(t.account_id).or_default() += t.data.amount.cents();
        }
        // Months that ended before the first booking are no evidence of spending nothing.
        let first = input.transactions.iter().map(|t| t.data.booking_date).min().unwrap_or(data_date);
        let sums: Vec<Money> = (1..=6)
            .map(|n| month_start_back(oldest, n))
            .filter(|&m| m + Months::new(1) > first)
            .map(|m| Money::from_cents(monthly.get(&(m.year(), m.month())).copied().unwrap_or(0)))
            .collect();
        let mut weights: Vec<(AccountId, Money)> =
            per_account.into_iter().map(|(a, c)| (a, Money::from_cents(c))).collect();
        weights.sort_by_key(|(a, _)| *a);
        let baseline = forecast::unassigned_baseline(&sums, &weights);

        let settings = prefs.settings(input.currency);
        let end = forecast::horizon_end(input.today, settings.horizon);
        let recurring = series
            .iter()
            .filter(|s| s.counts)
            .map(|s| RecurringInput {
                name: s.name.clone(),
                account: s.detected.account,
                occurrences: occurrences(s, &account_data_dates, data_date, end),
                amounts: s.scenario_amounts(),
            })
            .collect();
        let fc_input = ForecastInput {
            accounts,
            recurring,
            planned: entries,
            unassigned: prefs.unassigned.then(|| baseline.clone()),
        };
        let forecast = forecast::forecast(&fc_input, &settings, input.today);

        Self {
            series,
            tx_series,
            planned: input.planned.clone(),
            suggestions,
            forecast: Some(forecast),
            unassigned: Some(baseline),
            data_date: Some(data_date),
            restore_done,
            history: input.history.clone(),
            detect_options,
        }
    }

    /// No transactions yet: a forecast of the bare balances (accounts may carry a manual one).
    fn empty_forecast(input: &AnalysisInput) -> Self {
        let accounts = forecast_accounts(input);
        let forecast = (!accounts.is_empty()).then(|| {
            let entries = input.planned.iter().map(|r| r.entry.clone()).collect();
            forecast::forecast(
                &ForecastInput { accounts, recurring: vec![], planned: entries, unassigned: None },
                &input.prefs.settings(input.currency),
                input.today,
            )
        });
        Self { planned: input.planned.clone(), forecast, history: input.history.clone(), ..Self::default() }
    }

    /// Number of cards under "To review" (rail badge).
    pub fn review_count(&self) -> usize {
        self.series.iter().filter(|s| s.section == Section::Review).count()
    }

    pub fn series_of(&self, tx: TransactionId) -> Option<&SeriesView> {
        self.tx_series.get(&tx).map(|&i| &self.series[i])
    }

    pub fn series_by_key(&self, key: &SeriesKey) -> Option<&SeriesView> {
        self.series.iter().find(|s| s.key() == key)
    }
}

/// Dates a series books until `end`, judged by the newest booking of its own account: a booking
/// due after that account's export is still expected, even when another account's data is newer.
fn occurrences(
    s: &SeriesView,
    account_data_dates: &HashMap<AccountId, NaiveDate>,
    data_date: NaiveDate,
    end: NaiveDate,
) -> Vec<NaiveDate> {
    let own = account_data_dates.get(&s.detected.account).copied().unwrap_or(data_date);
    detect::upcoming(&s.effective(), own, end, own)
}

/// Start points of every account (balance-forecast: Forecast start).
fn forecast_accounts(input: &AnalysisInput) -> Vec<ForecastAccount> {
    let mut accounts: Vec<ForecastAccount> = input
        .accounts
        .iter()
        .map(|a| {
            let balance = input.balances.iter().find(|(id, _)| *id == a.id).and_then(|(_, b)| *b);
            let own: Vec<(NaiveDate, Money)> = input
                .transactions
                .iter()
                .filter(|t| t.account_id == a.id)
                .map(|t| (t.data.booking_date, t.data.amount))
                .collect();
            // No balance at all: start from zero at the newest booking (or today).
            let (data_date, start_balance) = balance.map_or_else(
                || (own.iter().map(|(d, _)| *d).max().unwrap_or(input.today), Money::ZERO),
                |b| forecast::start_point(b.amount, b.date, &own),
            );
            ForecastAccount {
                id: a.id,
                name: a.name.clone(),
                kind: a.kind,
                start_balance,
                data_date,
                settlement_account: a.settlement_account,
                settlement_day: settlement_day(a.id, &input.transactions),
                unseen_settlements: vec![],
            }
        })
        .collect();
    let data_dates: HashMap<AccountId, NaiveDate> = accounts.iter().map(|a| (a.id, a.data_date)).collect();
    for card in accounts.iter_mut().filter(|a| a.kind == AccountKind::CreditCard) {
        let Some(&target_date) = card.settlement_account.and_then(|s| data_dates.get(&s)) else { continue };
        card.unseen_settlements = unseen_settlements(card, target_date, &input.transactions);
    }
    accounts
}

/// Money the card received after its settlement account's data ends: a settlement that account
/// will show with its next export. Credits marked as transfers, or on the card's settlement day.
fn unseen_settlements(
    card: &ForecastAccount,
    target_date: NaiveDate,
    transactions: &[Transaction],
) -> Vec<(NaiveDate, Money)> {
    transactions
        .iter()
        .filter(|t| t.account_id == card.id && t.data.amount > Money::ZERO)
        .filter(|t| t.data.booking_date > target_date && t.data.booking_date <= card.data_date)
        .filter(|t| t.is_transfer || t.data.booking_date.day() == card.settlement_day)
        .map(|t| (t.data.booking_date, t.data.amount))
        .collect()
}

#[cfg(test)]
mod tests;
