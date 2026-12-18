//! Integration tests of [`Analysis::compute`] on stored data, without GPUI.
//!
//! The demo household goes through the store like a real import (accounts, files, transfer links,
//! stored decisions), then through detection, the unassigned estimate and the forecast. The app
//! runs exactly this computation synchronously in `RestgeldApp::after_data_change` after every
//! import, decision, entry change and settings change. Covered: the series detected in the demo,
//! the unassigned-spending estimate, recomputation on settings changes, re-detection that keeps
//! user decisions, and a full-recompute benchmark.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use restgeld_core::{
    Account, AccountId, AccountKind, Balance, BalanceKind, Money, Transaction, TransactionData, TransactionId,
    detect::{Cadence, DetectionMode, EstimateChoice, SeriesKey, SeriesKind, Sign, UserDecision},
    forecast::{self, Horizon, PlannedEntry, PlannedId, PlannedKind, PlannedStatus},
};
use restgeld_store::{ImportBatch, PlannedRecord, SeriesDecision, Store};

use super::{Analysis, AnalysisInput, ForecastPrefs, Section, SeriesView, month_start_back};

// ------------------------------------------------------------------ helpers

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

/// The demo's "today" (a Thursday); its newest booking is on 8 Dec 2026.
fn today() -> NaiveDate {
    d(2026, 12, 10)
}

/// A store holding the demo household: (store, checking account, credit card).
fn demo() -> (Store, AccountId, AccountId) {
    let mut store = Store::open_in_memory().unwrap();
    let (checking, card) = crate::demo::seed(&mut store, today()).unwrap();
    (store, checking, card)
}

/// What the app computes after a data change.
fn analyse(store: &Store, prefs: ForecastPrefs, today: NaiveDate) -> Analysis {
    let accounts = store.accounts().unwrap();
    let balances: Vec<_> = accounts.iter().map(|a| (a.id, store.current_balance(a.id).unwrap())).collect();
    let txs = store.transactions(None).unwrap();
    Analysis::compute(
        &AnalysisInput::load(store, &accounts, &balances, &txs, prefs, restgeld_core::Currency::EUR, today).unwrap(),
    )
}

fn analyse_default(store: &Store, today: NaiveDate) -> Analysis {
    analyse(store, ForecastPrefs::default(), today)
}

/// The series whose name starts with `name`.
fn series<'a>(a: &'a Analysis, name: &str) -> &'a SeriesView {
    a.series.iter().find(|s| s.name.starts_with(name)).unwrap_or_else(|| panic!("no series {name}"))
}

fn latest_member(a: &Analysis, name: &str) -> TransactionId {
    *series(a, name).detected.members.last().unwrap()
}

/// Changes the stored decision about a series, as the "Detected" screen does.
fn decide(store: &Store, key: &SeriesKey, change: impl FnOnce(&mut SeriesDecision)) {
    let mut d = store.series_decision(key).unwrap();
    change(&mut d);
    store.set_series_decision(key, &d).unwrap();
}

/// Imports `data` as one new file for `account`; returns the ids of the new transactions.
fn import(store: &mut Store, account: AccountId, data: &[TransactionData], file: &str) -> Vec<TransactionId> {
    let ids = |s: &Store| s.transactions(Some(account)).unwrap().into_iter().map(|t| t.id).collect::<HashSet<_>>();
    let before = ids(store);
    let batch = ImportBatch { file_name: file, file_sha256: file, transactions: data, ..ImportBatch::default() };
    let counts = store.import_batch(account, &batch).unwrap();
    let mut new: Vec<_> = ids(store).difference(&before).copied().collect();
    new.sort_unstable();
    assert_eq!(new.len(), counts.new);
    new
}

/// Imports a copy of transaction `tx` booked on `date` (the next occurrence of what it paid);
/// returns the new transaction's id.
fn rebook(store: &mut Store, tx: TransactionId, date: NaiveDate) -> TransactionId {
    let t = store.transaction(tx).unwrap().unwrap();
    let moved = TransactionData { booking_date: date, value_date: Some(date), ..t.data };
    let new = import(store, t.account_id, &[moved], &format!("rebook-{}-{date}.xml", tx.0));
    assert_eq!(new.len(), 1, "one new transaction");
    new[0]
}

/// Weight of `account` in the unassigned estimate: its unassigned debits in the window.
fn weight(a: &Analysis, account: AccountId) -> Money {
    let weights = &a.unassigned.as_ref().unwrap().account_weights;
    weights.iter().find(|(id, _)| *id == account).map_or(Money::ZERO, |(_, w)| *w)
}

fn per_month(a: &Analysis) -> forecast::ScenarioAmounts {
    a.unassigned.as_ref().unwrap().per_month
}

/// Debits among `ids` within the unassigned estimate's window (the 6 full months before the
/// oldest data date), summed per account.
fn window_debits(a: &Analysis, txs: &[Transaction], ids: &HashSet<TransactionId>) -> HashMap<AccountId, Money> {
    let oldest = a.forecast.as_ref().unwrap().oldest_data_date;
    let (start, end) = (month_start_back(oldest, 6), oldest.with_day(1).unwrap());
    let mut out: HashMap<AccountId, Money> = HashMap::new();
    for t in txs.iter().filter(|t| ids.contains(&t.id)) {
        let date = t.data.booking_date;
        if date >= start && date < end && t.data.amount < Money::ZERO && !t.is_transfer {
            *out.entry(t.account_id).or_default() += t.data.amount;
        }
    }
    out
}

/// Whether the forecast books something named `name` within the next 30 days.
fn books(a: &Analysis, name: &str) -> bool {
    a.forecast.as_ref().unwrap().next_events.iter().any(|e| e.name == name)
}

// ------------------------------------------------------------------ detection on the demo data

/// The demo household yields exactly the series its story tells. Fuel shows as two groups: Shell
/// twice a month, ARAL every other month (an everyday chain in half the months); one-off spending
/// forms no series.
#[test]
fn demo_yields_the_expected_series() {
    let (store, checking, card) = demo();
    let a = analyse_default(&store, today());
    // Name, account, cadence, fixed amount (None: spending group), section.
    let expected = [
        ("Muster Software", checking, Cadence::Monthly, Some(362_000), Section::Sure),
        ("Hausverwaltung Berger", checking, Cadence::Monthly, Some(-115_000), Section::Sure),
        ("Musterbank Depot", checking, Cadence::Monthly, Some(-120_000), Section::Sure),
        ("Stadtwerke Musterstadt", checking, Cadence::Monthly, Some(-8_500), Section::Sure),
        ("Telefonica Germany", checking, Cadence::Monthly, Some(-2_999), Section::Sure),
        ("TSV Musterstadt", checking, Cadence::Quarterly, Some(-4_500), Section::Sure),
        ("SPOTIFY AB", card, Cadence::Monthly, Some(-1_099), Section::Review),
        ("REWE Markt", card, Cadence::Monthly, None, Section::Review),
        ("EDEKA Center", card, Cadence::Monthly, None, Section::Review),
        ("Shell Station", card, Cadence::Monthly, None, Section::Review),
        ("ARAL Station", card, Cadence::Monthly, None, Section::Review),
        ("FitX Deutschland", checking, Cadence::Monthly, Some(-3_490), Section::Ended),
    ];
    let mut names: Vec<&str> = a.series.iter().map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    let mut want: Vec<&str> = expected.iter().map(|e| e.0).collect();
    want.sort_unstable();
    assert_eq!(names, want, "exactly these series");

    for (name, account, cadence, amount, section) in expected {
        let s = series(&a, name);
        assert_eq!((s.detected.account, s.detected.cadence, s.section), (account, cadence, section), "{name}");
        match amount {
            Some(cents) => {
                assert_eq!(s.detected.kind, SeriesKind::Fixed { amount: Money::from_cents(cents) }, "{name}");
            }
            None => assert!(s.is_group(), "{name} is a spending group"),
        }
        assert_eq!(s.counts, section != Section::Ended, "{name}: everything but the ended gym counts");
    }
    assert!(series(&a, "Muster Software").detected.certain, "the salary raise keeps it certain");

    let one_offs = ["Buchhandlung", "DB Vertrieb", "Apotheke", "Restaurant", "AMAZON"];
    for t in store.transactions(None).unwrap() {
        let party = format!(
            "{} {}",
            t.data.counterparty_name.as_deref().unwrap_or(""),
            t.data.remittance.as_deref().unwrap_or("")
        );
        if t.is_transfer || one_offs.iter().any(|o| party.contains(o)) {
            assert!(a.series_of(t.id).is_none(), "{party} belongs to no series");
        }
    }
}

// ------------------------------------------------------------------ unassigned-spending estimate

/// Spec "Rejected series still costs money", on the demo's REWE group.
#[test]
fn rejected_series_flows_into_the_unassigned_estimate() {
    let (store, checking, card) = demo();
    let txs = store.transactions(None).unwrap();
    let before = analyse_default(&store, today());
    let rewe = series(&before, "REWE");
    assert!(rewe.is_group() && rewe.counts);
    assert!(books(&before, &rewe.name), "the group books before");
    let (key, name) = (rewe.key().clone(), rewe.name.clone());
    let debits = window_debits(&before, &txs, &rewe.detected.members.iter().copied().collect());
    assert!(debits[&card] < Money::ZERO, "REWE debits in the window: {debits:?}");

    decide(&store, &key, |d| d.decision = UserDecision::Rejected);
    let after = analyse_default(&store, today());
    let rewe = after.series_by_key(&key).unwrap();
    assert_eq!((rewe.section, rewe.counts), (Section::Rejected, false));
    assert!(!books(&after, &name), "a rejected series no longer books");
    // Its debits are unassigned spending again, on the account where they were booked.
    assert_eq!(weight(&after, card) - weight(&before, card), debits[&card]);
    assert_eq!(weight(&after, checking), weight(&before, checking));
    let (was, is) = (per_month(&before), per_month(&after));
    assert!(is.expected < was.expected, "expected per month {was:?} → {is:?}");
    assert!(is.cautious < was.cautious && is.optimistic < was.optimistic, "{was:?} → {is:?}");
}

/// Mode and threshold changes recompute the estimate: exactly the debits of the series that stop
/// counting flow back into it (design D2), and a confirmation takes them out again.
#[test]
fn mode_and_threshold_recompute_the_unassigned_estimate() {
    let (store, checking, card) = demo();
    let txs = store.transactions(None).unwrap();
    let auto = analyse_default(&store, today());
    let recompute = |prefs: ForecastPrefs| {
        let a = analyse(&store, prefs, today());
        let stopped: HashSet<TransactionId> = auto
            .series
            .iter()
            .filter(|s| s.counts && !a.series_by_key(s.key()).unwrap().counts)
            .flat_map(|s| s.detected.members.iter().copied())
            .collect();
        let back = window_debits(&auto, &txs, &stopped);
        for account in [checking, card] {
            let grown = weight(&a, account) - weight(&auto, account);
            assert_eq!(grown, back.get(&account).copied().unwrap_or_default(), "{prefs:?}, {account:?}");
        }
        a
    };

    // "Only after confirmation": the undecided Spotify subscription and the three groups stop counting.
    let strict_prefs = ForecastPrefs { detection_mode: DetectionMode::OnlyConfirmed, ..ForecastPrefs::default() };
    let strict = recompute(strict_prefs);
    assert!(strict.series.iter().filter(|s| s.counts).all(|s| s.detected.certain));
    for name in ["SPOTIFY", "REWE", "Shell", "EDEKA"] {
        assert!(series(&auto, name).counts && !series(&strict, name).counts, "{name}");
    }
    assert!(per_month(&strict).expected < per_month(&auto).expected);

    // A threshold just above the most confident group: the groups stop counting, the Spotify
    // subscription (a fixed series scores higher than any group) still counts.
    let top_group = auto.series.iter().filter(|s| s.is_group()).map(|s| s.detected.confidence).max().unwrap();
    assert!(series(&auto, "SPOTIFY").detected.confidence > top_group);
    let raised = recompute(ForecastPrefs { threshold: top_group + 1, ..ForecastPrefs::default() });
    assert!(series(&raised, "SPOTIFY").counts);
    for name in ["REWE", "Shell", "EDEKA"] {
        assert!(!series(&raised, name).counts, "{name}");
    }
    assert!(per_month(&strict).expected < per_month(&raised).expected);
    assert!(per_month(&raised).expected < per_month(&auto).expected);

    // A confirmed group counts in the strict mode too, and its debits leave the estimate again.
    decide(&store, series(&auto, "REWE").key(), |d| d.decision = UserDecision::Confirmed);
    let confirmed = recompute(strict_prefs);
    assert!(series(&confirmed, "REWE").counts);
    assert!(per_month(&confirmed).expected > per_month(&strict).expected);
}

// ------------------------------------------------------------------ recalculation

#[test]
fn raising_the_buffer_lowers_free_to_spend_by_the_same_amount() {
    let (store, _, _) = demo();
    let buffer = |euros: i64| ForecastPrefs { buffer_cents: Money::euros(euros).cents(), ..ForecastPrefs::default() };
    let low = analyse(&store, buffer(1_000), today()).forecast.unwrap();
    let high = analyse(&store, buffer(1_500), today()).forecast.unwrap();
    assert!(low.free_to_spend > Money::euros(500), "free to spend {:?}", low.free_to_spend);
    assert_eq!(low.free_to_spend - high.free_to_spend, Money::euros(500));
    assert_eq!(low.days, high.days, "the buffer changes no booking");
    assert_eq!(low.lowest, high.lowest);
}

// ------------------------------------------------------------------ re-detection keeps decisions

/// The card was exported later than the checking account: credits on the settlement day or
/// marked as transfers in between are settlements the checking account will still pay.
#[test]
fn settlements_after_the_checking_data_are_found_on_the_card() {
    let card = forecast::ForecastAccount {
        id: CARD,
        name: "Card".into(),
        kind: AccountKind::CreditCard,
        start_balance: Money::ZERO,
        data_date: d(2026, 12, 5),
        settlement_account: Some(CHECKING),
        settlement_day: 2,
        unseen_settlements: vec![],
    };
    let credit = |id: i64, date: NaiveDate, cents: i64, transfer: bool| Transaction {
        id: TransactionId(id),
        account_id: CARD,
        data: TransactionData { booking_date: date, amount: Money::from_cents(cents), ..TransactionData::default() },
        transfer_peer: None,
        is_transfer: transfer,
    };
    let txs = [
        credit(1, d(2026, 11, 28), 10_000, true),
        credit(2, d(2026, 12, 1), 30_000, true),
        credit(3, d(2026, 12, 2), 50_000, false),
        credit(4, d(2026, 12, 4), 2_000, false),
    ];
    assert_eq!(
        super::unseen_settlements(&card, d(2026, 11, 30), &txs),
        [(d(2026, 12, 1), Money::euros(300)), (d(2026, 12, 2), Money::euros(500))],
        "not before the checking data, not a refund on another day"
    );
}

/// Two months of history: the estimate uses those two months, not four empty ones before them.
#[test]
fn unassigned_estimate_starts_with_the_history() {
    let account = Account {
        id: CHECKING,
        identifier: "DE00430609670000000001".into(),
        name: "Checking".into(),
        kind: AccountKind::Checking,
        settlement_account: None,
        settlement_counterparty: None,
        currency: "EUR".into(),
    };
    let spend = |id: i64, date: NaiveDate, cents: i64, shop: &str| Transaction {
        id: TransactionId(id),
        account_id: CHECKING,
        data: TransactionData {
            booking_date: date,
            amount: Money::from_cents(cents),
            currency: "EUR".into(),
            counterparty_name: Some(shop.into()),
            ..TransactionData::default()
        },
        transfer_peer: None,
        is_transfer: false,
    };
    let transactions = vec![
        spend(3, d(2027, 3, 2), -500, "Kiosk"),
        spend(2, d(2027, 2, 10), -30_000, "Möbelhaus"),
        spend(1, d(2027, 1, 12), -10_000, "Buchhandlung"),
    ];
    let input = AnalysisInput {
        accounts: vec![account],
        balances: vec![(CHECKING, None)],
        transactions,
        today: d(2027, 3, 4),
        ..AnalysisInput::default()
    };
    let a = Analysis::compute(&input);
    assert_eq!(per_month(&a).expected, Money::euros(-200), "median of January and February");
}

/// The card was exported later than the checking account: the Stadtwerke debit due on 15 Dec
/// after the checking account's last booking (8 Dec) is still expected, not counted as missed.
#[test]
fn a_stale_account_keeps_its_expected_bookings() {
    let (mut store, checking, card) = demo();
    let newer = TransactionData {
        booking_date: d(2026, 12, 20),
        amount: Money::from_cents(-1_250),
        currency: "EUR".into(),
        counterparty_name: Some("Buchhandlung".into()),
        ..TransactionData::default()
    };
    import(&mut store, card, &[newer], "card-later.xml");
    let a = analyse_default(&store, d(2026, 12, 21));
    let stadtwerke = series(&a, "Stadtwerke");
    assert_eq!(stadtwerke.detected.account, checking);
    let end = d(2027, 1, 31);
    let dates = HashMap::from([(checking, d(2026, 12, 8)), (card, d(2026, 12, 20))]);
    assert!(super::occurrences(stadtwerke, &dates, d(2026, 12, 20), end).contains(&d(2026, 12, 15)));
    // Judged by the card's data, 15 Dec would have passed without a booking.
    assert!(!super::occurrences(stadtwerke, &HashMap::new(), d(2026, 12, 20), end).contains(&d(2026, 12, 15)));
}

/// Spec "Import after confirming", for a certain fixed series and for a group that waited under
/// "To review".
#[test]
fn confirmed_series_take_new_bookings_without_asking_again() {
    let (mut store, _, _) = demo();
    let a = analyse_default(&store, today());
    let stadtwerke = series(&a, "Stadtwerke").key().clone();
    let rewe = series(&a, "REWE").key().clone();
    assert_eq!(series(&a, "REWE").section, Section::Review);
    for key in [&stadtwerke, &rewe] {
        decide(&store, key, |d| d.decision = UserDecision::Confirmed);
    }
    let confirmed = analyse_default(&store, today());
    assert_eq!(confirmed.review_count(), a.review_count() - 1);

    // The next month arrives: Stadtwerke on Tuesday 15 Dec, REWE on Saturday 12 Dec.
    let new_stadtwerke = rebook(&mut store, latest_member(&a, "Stadtwerke"), d(2026, 12, 15));
    let new_rewe = rebook(&mut store, latest_member(&a, "REWE"), d(2026, 12, 12));
    let later = analyse_default(&store, d(2026, 12, 17));
    for (key, tx) in [(&stadtwerke, new_stadtwerke), (&rewe, new_rewe)] {
        let s = later.series_by_key(key).unwrap();
        assert!(s.detected.members.contains(&tx), "{} took the new booking", s.name);
        assert_eq!(later.series_of(tx).map(SeriesView::key), Some(key));
        assert_eq!(
            (s.decision.decision, s.section, s.counts),
            (UserDecision::Confirmed, Section::Sure, true),
            "{}",
            s.name
        );
    }
    assert_eq!(later.review_count(), confirmed.review_count(), "nothing is asked again");
}

/// A rejected key is not suggested again: neither re-importing the same file nor a new booking
/// brings it back under "To review".
#[test]
fn rejected_key_is_not_suggested_again() {
    let (mut store, _, card) = demo();
    let a = analyse_default(&store, today());
    let shell = series(&a, "Shell").key().clone();
    decide(&store, &shell, |d| d.decision = UserDecision::Rejected);
    let rejected = analyse_default(&store, today());
    assert_eq!(rejected.review_count(), a.review_count() - 1);

    let mut file: Vec<TransactionData> = store.transactions(Some(card)).unwrap().into_iter().map(|t| t.data).collect();
    file.reverse();
    assert!(import(&mut store, card, &file, "demo-kreditkarte-again.xml").is_empty(), "the same file adds nothing");
    let again = analyse_default(&store, today());
    assert_eq!(again.series_by_key(&shell).unwrap().section, Section::Rejected);

    let fill_up = rebook(&mut store, latest_member(&a, "Shell"), d(2026, 12, 9));
    let later = analyse_default(&store, today());
    let s = later.series_by_key(&shell).unwrap();
    assert!(s.detected.members.contains(&fill_up), "the new fill-up joins the rejected series");
    assert_eq!((s.section, s.counts), (Section::Rejected, false));
    assert_eq!(later.review_count(), rejected.review_count(), "not suggested again");
}

/// Edits (name, amount), an estimate choice and a merge survive re-runs and new imports.
#[test]
fn edits_survive_re_detection_and_imports() {
    let (mut store, _, _) = demo();
    let a = analyse_default(&store, today());
    let stadtwerke = series(&a, "Stadtwerke").key().clone();
    let (rewe, edeka) = (series(&a, "REWE").key().clone(), series(&a, "EDEKA").key().clone());
    decide(&store, &stadtwerke, |d| {
        d.user_name = Some("Strom und Gas".into());
        d.user_amount = Some(Money::euros(-92));
    });
    store.merge_series(&edeka, &rewe).unwrap();
    decide(&store, &rewe, |d| {
        d.user_name = Some("Supermarkt".into());
        d.estimate = EstimateChoice::Average;
    });

    let check = |a: &Analysis| {
        let s = a.series_by_key(&stadtwerke).unwrap();
        assert_eq!((s.name.as_str(), s.amount), ("Strom und Gas", Money::euros(-92)));
        assert_eq!(s.detected.kind, SeriesKind::Fixed { amount: Money::euros(-85) }, "detected amount unchanged");
        let events = &a.forecast.as_ref().unwrap().next_events;
        assert!(events.iter().any(|e| e.name == "Strom und Gas" && e.amount == Money::euros(-92)), "{events:?}");
        let shop = a.series_by_key(&rewe).unwrap();
        let SeriesKind::Group { average, cautious, .. } = shop.detected.kind else { panic!("a group") };
        assert_ne!(average, cautious);
        assert_eq!((shop.name.as_str(), shop.amount), ("Supermarkt", average));
        assert!(a.series_by_key(&edeka).is_none(), "EDEKA is part of the merged series");
    };
    let first = analyse_default(&store, today());
    check(&first);
    check(&analyse_default(&store, today()));

    let new_stadtwerke = rebook(&mut store, latest_member(&a, "Stadtwerke"), d(2026, 12, 15));
    let new_edeka = rebook(&mut store, latest_member(&a, "EDEKA"), d(2026, 12, 12));
    let later = analyse_default(&store, d(2026, 12, 17));
    check(&later);
    assert!(later.series_by_key(&stadtwerke).unwrap().detected.members.contains(&new_stadtwerke));
    assert!(later.series_by_key(&rewe).unwrap().detected.members.contains(&new_edeka), "joins the merge target");
}

/// Spec "Restored ended series": active until a booking newer than the restore arrives; then
/// `restore_done` reports it so the app clears the restore.
#[test]
fn restored_series_stays_active_until_a_newer_booking() {
    let (mut store, _, _) = demo();
    let a = analyse_default(&store, today());
    let gym = series(&a, "FitX");
    assert_eq!((gym.section, gym.counts), (Section::Ended, false));
    let key = gym.key().clone();
    // What "Restore" stores: the series' latest booking at that time.
    let restored_at = gym.detected.last_date;
    decide(&store, &key, |d| d.restored_at = Some(restored_at));

    let restored = analyse_default(&store, today());
    let s = restored.series_by_key(&key).unwrap();
    assert!(!s.detected.ended && s.counts);
    assert_eq!(s.section, Section::Sure);
    let next = restored.forecast.as_ref().unwrap().next_events.iter().find(|e| e.name == s.name).unwrap();
    assert_eq!(next.date, d(2027, 1, 1), "next anchor day after the data date");
    assert_eq!(restored.restore_done, Vec::<SeriesKey>::new());

    // An unrelated import and the next run do not end it again.
    rebook(&mut store, latest_member(&a, "Stadtwerke"), d(2026, 12, 15));
    let rerun = analyse_default(&store, d(2026, 12, 17));
    assert!(rerun.series_by_key(&key).unwrap().counts);
    assert_eq!(rerun.restore_done, Vec::<SeriesKey>::new());

    // The gym books again on 9 Dec (after the data date, before the day of the restore).
    let back = rebook(&mut store, latest_member(&a, "FitX"), d(2026, 12, 9));
    let newer = analyse_default(&store, d(2026, 12, 17));
    assert_eq!(newer.restore_done, vec![key.clone()]);
    let s = newer.series_by_key(&key).unwrap();
    assert!(s.detected.members.contains(&back) && s.counts);

    // The app then clears the restore; the series follows the normal rules again.
    decide(&store, &key, |d| d.restored_at = None);
    let cleared = analyse_default(&store, d(2026, 12, 17));
    assert_eq!(cleared.restore_done, Vec::<SeriesKey>::new());
    assert!(!cleared.series_by_key(&key).unwrap().detected.ended, "a recent booking keeps it active");
}

// ------------------------------------------------------------------ recompute benchmark

/// Small deterministic generator (no extra dependency).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    /// `0..n`.
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    /// `lo..=hi` cents.
    fn cents(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
}

const CHECKING: AccountId = AccountId(1);
const JOINT: AccountId = AccountId(2);
const CARD: AccountId = AccountId(3);
const SAVINGS: AccountId = AccountId(4);

/// Distinct alphabetic names: digits would be dropped by the name normalisation.
fn word(mut i: usize) -> String {
    const SYLLABLES: [&str; 10] = ["ka", "lo", "mi", "ne", "ru", "sa", "te", "vo", "bi", "du"];
    let mut s = String::new();
    loop {
        s.push_str(SYLLABLES[i % 10]);
        i /= 10;
        if i == 0 {
            return s;
        }
    }
}

fn named(name: &str) -> TransactionData {
    TransactionData { counterparty_name: Some(name.into()), ..TransactionData::default() }
}

fn by_iban(name: &str, iban: String) -> TransactionData {
    TransactionData { counterparty_iban: Some(iban), ..named(name) }
}

fn by_mandate(name: &str, i: usize) -> TransactionData {
    TransactionData {
        creditor_id: Some(format!("DE{:02}ZZZ{:011}", i % 97, i * 7_919)),
        mandate_ref: Some(format!("M-{i}")),
        ..named(name)
    }
}

/// A card entry as in GLS exports: constant party, merchant in the remittance.
fn on_card(merchant: &str) -> TransactionData {
    TransactionData { remittance: Some(format!("{merchant}//Kartenzahlung")), ..named("GLS Kreditkarte") }
}

/// Weekend days move to the next Monday (debits) or the previous Friday (credits).
fn bank_day(date: NaiveDate, credit: bool) -> NaiveDate {
    match (date.weekday(), credit) {
        (Weekday::Sat, false) => date + Days::new(2),
        (Weekday::Sun, false) => date + Days::new(1),
        (Weekday::Sat, true) => date - Days::new(1),
        (Weekday::Sun, true) => date - Days::new(2),
        _ => date,
    }
}

fn day_in(month: NaiveDate, day: u32) -> NaiveDate {
    let last = (month + Months::new(1)).pred_opt().unwrap().day();
    month.with_day(day.min(last)).unwrap()
}

/// A month-based recurring payment.
struct Payee {
    account: AccountId,
    data: TransactionData,
    day: u32,
    every_months: u32,
    cents: i64,
    /// Month index from which the amount is 4 % higher.
    raise_from: Option<u32>,
    /// Last month index with a booking (the series ends after it).
    until: u32,
}

#[derive(Default)]
struct History {
    txs: Vec<Transaction>,
}

impl History {
    fn push(&mut self, account: AccountId, date: NaiveDate, cents: i64, party: TransactionData) -> TransactionId {
        let id = TransactionId(self.txs.len() as i64 + 1);
        self.txs.push(Transaction {
            id,
            account_id: account,
            data: TransactionData {
                booking_date: date,
                value_date: Some(date),
                amount: Money::from_cents(cents),
                currency: "EUR".into(),
                ..party
            },
            transfer_peer: None,
            is_transfer: false,
        });
        id
    }

    /// A linked transfer between two own accounts.
    fn transfer(&mut self, from: AccountId, to: AccountId, date: NaiveDate, cents: i64, text: &str) {
        let party = TransactionData { remittance: Some(text.into()), ..named("Eigene Umbuchung") };
        let a = self.push(from, date, -cents, party.clone());
        let b = self.push(to, date, cents, party);
        for (x, peer) in [(a, b), (b, a)] {
            let t = &mut self.txs[x.0 as usize - 1];
            t.transfer_peer = Some(peer);
            t.is_transfer = true;
        }
    }
}

/// About three years of a busy household on four accounts, `n` transactions: dozens of fixed
/// series (direct debits, standing orders, salaries, card subscriptions, weekly and every-2-weeks
/// payments, a few that ended), daily spending groups, card settlements and savings transfers, and
/// random one-off spending at hundreds of merchants filling up to `n`.
fn synthetic_input(today: NaiveDate, n: usize) -> AnalysisInput {
    let end = today - Days::new(2);
    let start = end - Months::new(36);
    let first_month = start.with_day(1).unwrap();
    let mut rng = Lcg(2026);
    let mut h = History::default();

    let mut payees = Vec::new();
    // 34 direct debits: 24 monthly, 4 quarterly, 2 half-yearly, 4 yearly; some raise, some end.
    for i in 0..34 {
        let (every_months, account) = match i {
            0..24 => (1, if i % 3 == 0 { JOINT } else { CHECKING }),
            24..28 => (3, CHECKING),
            28..30 => (6, CHECKING),
            _ => (12, JOINT),
        };
        payees.push(Payee {
            account,
            data: by_mandate(&format!("Lieferant {} GmbH", word(i)), i),
            day: 1 + (i as u32 * 5) % 28,
            every_months,
            cents: -(900 + i as i64 * 731),
            raise_from: (i % 5 == 0).then_some(24),
            until: if i % 9 == 4 { 28 } else { 36 },
        });
    }
    // Standing orders by IBAN: rent, savings plans, loans.
    for (i, day) in [1, 1, 3, 5, 10, 15].into_iter().enumerate() {
        payees.push(Payee {
            account: CHECKING,
            data: by_iban(&format!("Empfaenger {}", word(50 + i)), format!("DE{:020}", 10_000 + i)),
            day,
            every_months: 1,
            cents: -(25_000 + i as i64 * 13_000),
            raise_from: None,
            until: 36,
        });
    }
    // Card subscriptions, keyed by the merchant.
    for i in 0..8 {
        payees.push(Payee {
            account: CARD,
            data: on_card(&format!("ABO {}", word(100 + i)).to_uppercase()),
            day: 3 + i as u32 * 3,
            every_months: 1,
            cents: -(499 + i as i64 * 200),
            raise_from: None,
            until: if i == 7 { 30 } else { 36 },
        });
    }
    // Two salaries.
    for (i, (account, day, cents)) in [(CHECKING, 28, 345_000), (JOINT, 15, 212_000)].into_iter().enumerate() {
        payees.push(Payee {
            account,
            data: by_iban(&format!("Arbeitgeber {}", word(200 + i)), format!("DE{:020}", 20_000 + i)),
            day,
            every_months: 1,
            cents,
            raise_from: Some(30),
            until: 36,
        });
    }
    for p in &payees {
        for m in (0..=p.until).step_by(p.every_months as usize) {
            let date = bank_day(day_in(first_month + Months::new(m), p.day), p.cents > 0);
            if date < start || date > end {
                continue;
            }
            let cents = if p.raise_from.is_some_and(|r| m >= r) { p.cents * 104 / 100 } else { p.cents };
            h.push(p.account, date, cents, p.data.clone());
        }
    }

    // Weekly and every-2-weeks payments to people.
    let people = [
        (Weekday::Mon, 7, -6_000),
        (Weekday::Fri, 7, -2_500),
        (Weekday::Wed, 7, -1_500),
        (Weekday::Thu, 14, -12_000),
        (Weekday::Tue, 14, 4_000),
    ];
    for (i, (weekday, step, cents)) in people.into_iter().enumerate() {
        let party = by_iban(&format!("Person {}", word(300 + i)), format!("DE{:020}", 30_000 + i));
        let mut date = start;
        while date.weekday() != weekday {
            date = date.succ_opt().unwrap();
        }
        while date <= end {
            h.push(if i % 2 == 0 { CHECKING } else { JOINT }, date, cents, party.clone());
            date = date + Days::new(step);
        }
    }

    // Daily spending: supermarkets, a bakery, fuel and a drugstore on the card, a canteen.
    let shops = ["REWE Markt 4711", "EDEKA Center 0815", "ALDI SUED"];
    let mut date = start;
    while date <= end {
        let weekday = date.weekday();
        if (weekday == Weekday::Sat && rng.chance(90)) || (weekday == Weekday::Wed && rng.chance(50)) {
            let shop = shops[rng.below(3) as usize];
            h.push(CARD, date, -rng.cents(2_500, 14_000), on_card(shop));
        }
        if weekday != Weekday::Sun && rng.chance(40) {
            h.push(CARD, date, -rng.cents(250, 1_200), on_card("Baeckerei Kornfeld"));
        }
        if rng.chance(11) {
            let station = if rng.chance(50) { "ARAL Station" } else { "Shell Station" };
            h.push(CARD, date, -rng.cents(5_000, 8_000), on_card(station));
        }
        if rng.chance(14) {
            h.push(CARD, date, -rng.cents(500, 4_000), on_card("dm drogerie markt"));
        }
        if weekday.num_days_from_monday() < 5 && rng.chance(50) {
            h.push(JOINT, date, -rng.cents(450, 900), named("Kantine Nord"));
        }
        date = date.succ_opt().unwrap();
    }

    // Card settlements of each month's card spending, and monthly savings transfers.
    let mut card_months: HashMap<(i32, u32), i64> = HashMap::new();
    for t in h.txs.iter().filter(|t| t.account_id == CARD) {
        *card_months.entry((t.data.booking_date.year(), t.data.booking_date.month())).or_default() -=
            t.data.amount.cents();
    }
    for m in 0..=36 {
        let month = first_month + Months::new(m);
        let previous = month - Months::new(1);
        let settle = bank_day(day_in(month, 2), false);
        if let Some(&cents) = card_months.get(&(previous.year(), previous.month()))
            && settle >= start
            && settle <= end
        {
            h.transfer(CHECKING, CARD, settle, cents, "Abrechnung Kreditkarte");
        }
        let save = bank_day(day_in(month, 5), false);
        if save >= start && save <= end {
            h.transfer(CHECKING, SAVINGS, save, 30_000, "Sparen");
        }
    }

    // One-off spending (and a few refunds) at 500 merchants on every account.
    assert!(h.txs.len() < n, "{} structured transactions", h.txs.len());
    let span = (end - start).num_days() as u64;
    while h.txs.len() < n {
        let date = start + Days::new(rng.below(span + 1));
        let i = 1_000 + rng.below(500) as usize;
        let merchant = format!("Haendler {}", word(i));
        let cents = if rng.chance(5) { rng.cents(500, 8_000) } else { -rng.cents(300, 25_000) };
        match rng.below(20) {
            0..10 => h.push(CARD, date, cents, on_card(&merchant)),
            10..17 if rng.chance(30) => h.push(CHECKING, date, cents, by_iban(&merchant, format!("DE{i:020}"))),
            10..17 => h.push(CHECKING, date, cents, named(&merchant)),
            _ => h.push(JOINT, date, cents, named(&merchant)),
        };
    }

    let account = |id: AccountId, name: &str, kind: AccountKind| Account {
        id,
        identifier: format!("DE{:020}", id.0),
        name: name.into(),
        kind,
        settlement_account: (kind == AccountKind::CreditCard).then_some(CHECKING),
        settlement_counterparty: None,
        currency: "EUR".into(),
    };
    let accounts = vec![
        account(CHECKING, "Girokonto", AccountKind::Checking),
        account(JOINT, "Gemeinschaftskonto", AccountKind::Checking),
        account(CARD, "Kreditkarte", AccountKind::CreditCard),
        account(SAVINGS, "Tagesgeld", AccountKind::Other),
    ];
    let balances = accounts
        .iter()
        .map(|a| (a.id, Some(Balance { date: end, amount: Money::euros(2_500), kind: BalanceKind::ClosingBooked })))
        .collect();
    let history = accounts
        .iter()
        .map(|a| (a.id, (0..366).rev().map(|k| (end - Days::new(k), Money::euros(2_500))).collect()))
        .collect();
    let entry = |id: i64, name: &str, account: AccountId, kind: PlannedKind| PlannedRecord {
        entry: PlannedEntry {
            id: PlannedId(id),
            name: name.into(),
            note: String::new(),
            account,
            kind,
            status: PlannedStatus::Open,
            matched_tx: None,
        },
        created_at: today - Days::new(10),
    };
    let planned = vec![
        entry(1, "Urlaub", CARD, PlannedKind::Once { amount: Money::euros(-1_500), date: d(2027, 7, 15) }),
        entry(2, "Steuererstattung", CHECKING, PlannedKind::Once { amount: Money::euros(600), date: d(2027, 5, 1) }),
        entry(
            3,
            "Nebenkosten",
            CHECKING,
            PlannedKind::Range {
                min: Money::euros(-200),
                max: Money::euros(-600),
                from: d(2027, 3, 1),
                to: d(2027, 5, 31),
            },
        ),
        entry(
            4,
            "Kfz-Versicherung",
            JOINT,
            PlannedKind::Recurring {
                amount: Money::euros(-480),
                cadence: forecast::Cadence::Yearly,
                first: d(2027, 1, 15),
                end: None,
            },
        ),
    ];

    let mut transactions = h.txs;
    transactions.sort_by_key(|t| std::cmp::Reverse((t.data.booking_date, t.id)));
    AnalysisInput {
        accounts,
        balances,
        transactions,
        planned,
        history,
        prefs: ForecastPrefs { horizon_months: 24, ..ForecastPrefs::default() },
        today,
        ..AnalysisInput::default()
    }
}

/// A full recompute of 10,000 transactions with a 24-month horizon stays under 300 ms
/// in release builds (`cargo test --release -p restgeld benchmark_full_recompute`); debug builds
/// only check a generous bound. Prints the measured time (11 Dec 2026: about 7 ms in release,
/// 80 ms in debug).
#[test]
fn benchmark_full_recompute_of_10000_transactions() {
    let mut input = synthetic_input(today(), 10_000);
    assert_eq!(input.transactions.len(), 10_000);

    // Decisions as after a review: confirmations, rejections, edits, a merge and a removed member.
    let first = Analysis::compute(&input);
    for (i, s) in first.series.iter().enumerate() {
        let decision = SeriesDecision {
            decision: match i % 7 {
                0 => UserDecision::Rejected,
                1..=3 => UserDecision::Confirmed,
                _ => UserDecision::None,
            },
            user_name: (i % 5 == 0).then(|| format!("Serie {i}")),
            estimate: if i % 2 == 0 { EstimateChoice::Average } else { EstimateChoice::Cautious },
            ..SeriesDecision::default()
        };
        input.decisions.insert(s.key().clone(), decision);
    }
    let euro_debit = |name: &str| SeriesKey::name(name, Sign::Debit).in_currency("EUR");
    input.merges.insert(euro_debit("shell station"), euro_debit("aral station"));
    input.overrides.excluded.insert(first.series[0].detected.members[0]);

    let mut timings = Vec::new();
    let mut a = Analysis::default();
    for _ in 0..5 {
        let started = Instant::now();
        a = Analysis::compute(&input);
        timings.push(started.elapsed());
    }
    let best = timings.iter().min().copied().unwrap();
    println!(
        "Analysis::compute, 10,000 transactions, 24 months, {} series: best {best:?} of {timings:?} ({})",
        a.series.len(),
        if cfg!(debug_assertions) { "debug" } else { "release" },
    );

    let f = a.forecast.as_ref().unwrap();
    assert_eq!(f.horizon_end, forecast::horizon_end(today(), Horizon::TwentyFour));
    assert!(a.series.len() >= 50, "dozens of series: {}", a.series.len());
    // The merge target carries both stations (its name may be a synthetic user name).
    let fuel = euro_debit("aral station");
    assert!(a.series.iter().any(|s| s.is_group() && *s.key() == fuel), "merged fuel group");
    assert!(a.series.iter().filter(|s| s.counts).count() >= 30);
    let limit_ms = if cfg!(debug_assertions) { 3_000 } else { 300 };
    assert!(best.as_millis() < limit_ms, "full recompute took {best:?}, limit {limit_ms} ms");
}
