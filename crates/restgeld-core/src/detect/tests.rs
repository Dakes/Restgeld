//! Scenario tests: one per scenario of the recurrence-detection spec, plus pipeline details.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Days, NaiveDate, Weekday};

use super::*;
use crate::{AccountId, Money, Transaction, TransactionData, TransactionId};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn tx(id: i64, date: NaiveDate, cents: i64) -> Transaction {
    Transaction {
        id: TransactionId(id),
        account_id: AccountId(1),
        data: TransactionData {
            booking_date: date,
            amount: Money::from_cents(cents),
            currency: "EUR".into(),
            ..TransactionData::default()
        },
        transfer_peer: None,
        is_transfer: false,
    }
}

/// The name key of a euro debit, as detection makes it for the bookings above.
fn euro_debit(name: &str) -> SeriesKey {
    SeriesKey::name(name, Sign::Debit).in_currency("EUR")
}

fn named(id: i64, date: NaiveDate, cents: i64, name: &str) -> Transaction {
    let mut t = tx(id, date, cents);
    t.data.counterparty_name = Some(name.into());
    t
}

fn with_iban(id: i64, date: NaiveDate, cents: i64, name: &str, iban: &str) -> Transaction {
    let mut t = named(id, date, cents, name);
    t.data.counterparty_iban = Some(iban.into());
    t
}

fn with_mandate(id: i64, date: NaiveDate, cents: i64, name: &str) -> Transaction {
    let mut t = named(id, date, cents, name);
    t.data.creditor_id = Some("DE98ZZZ09999999999".into());
    t.data.mandate_ref = Some("M-123".into());
    t
}

/// `count` monthly dates on `day` starting at `(year, month)`.
fn monthly(year: i32, month: u32, day: u32, count: u32) -> Vec<NaiveDate> {
    (0..count).map(|i| d(year, month, 1) + chrono::Months::new(i) + Days::new(u64::from(day - 1))).collect()
}

fn ids(range: std::ops::RangeInclusive<i64>) -> Vec<TransactionId> {
    range.map(TransactionId).collect()
}

fn run(txs: &[Transaction], data_date: NaiveDate) -> Vec<DetectedSeries> {
    detect(txs, &DetectOptions::default(), data_date)
}

fn only(series: Vec<DetectedSeries>) -> DetectedSeries {
    assert_eq!(series.len(), 1, "{series:#?}");
    series.into_iter().next().unwrap()
}

const RENT_IBAN: &str = "DE89370400440532013000";

fn rent() -> Vec<Transaction> {
    // On the 1st ±2 days; the August rent arrived early on 31 Jul.
    [d(2026, 6, 1), d(2026, 7, 2), d(2026, 7, 31), d(2026, 9, 1), d(2026, 10, 3), d(2026, 11, 1)]
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_iban(id, date, -115_000, "Hausverwaltung Muster GmbH", RENT_IBAN))
        .collect()
}

// ------------------------------------------------------------------ series identity

#[test]
fn direct_debit_with_misspelled_names_is_one_series() {
    let txs: Vec<Transaction> = monthly(2025, 1, 3, 12)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| {
            let name = if id == 4 || id == 9 { "Fitnesstudio Muster" } else { "Fitnessstudio Muster GmbH" };
            with_mandate(id, date, -2990, name)
        })
        .collect();
    let s = only(run(&txs, d(2025, 12, 10)));
    assert_eq!(s.members, ids(1..=12));
    assert_eq!((s.cadence, s.anchor), (Cadence::Monthly, Anchor::Day(3)));
    assert_eq!(s.display_name, "Fitnessstudio Muster");
    assert!(s.certain);
}

#[test]
fn refund_is_not_part_of_the_purchase_series() {
    let mut txs: Vec<Transaction> =
        monthly(2026, 6, 10, 5).into_iter().zip(1..).map(|(date, id)| named(id, date, -4999, "Shop")).collect();
    txs.push(named(6, d(2026, 8, 20), 4999, "Shop"));
    let s = only(run(&txs, d(2026, 10, 31)));
    assert_eq!(s.key.sign, Sign::Debit);
    assert_eq!(s.members, ids(1..=5));
}

#[test]
fn transfers_and_excluded_transactions_are_ignored() {
    let mut txs = rent();
    txs[4].is_transfer = true;
    txs[5].transfer_peer = Some(TransactionId(99));
    let s = only(run(&txs, d(2026, 11, 5)));
    assert_eq!(s.members, ids(1..=4));

    let options = DetectOptions { excluded: HashSet::from([TransactionId(1)]), ..DetectOptions::default() };
    let s = only(detect(&rent(), &options, d(2026, 11, 5)));
    assert_eq!(s.members, ids(2..=6));
}

#[test]
fn merges_map_keys_onto_one_series() {
    let txs: Vec<Transaction> = monthly(2026, 1, 12, 6)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| named(id, date, -1500, if id % 2 == 0 { "Verein A" } else { "Sportclub" }))
        .collect();
    assert!(run(&txs, d(2026, 6, 20)).is_empty(), "every other month fits no cadence");
    let target = euro_debit("sportclub");
    let options =
        DetectOptions { merges: HashMap::from([(euro_debit("verein a"), target.clone())]), ..DetectOptions::default() };
    let s = only(detect(&txs, &options, d(2026, 6, 20)));
    assert_eq!((s.key, s.cadence, s.members.len()), (target, Cadence::Monthly, 6));
}

#[test]
fn reassigned_transaction_joins_the_target_series() {
    let mut txs = rent();
    txs[5] = named(6, d(2026, 11, 1), -115_000, "Bareinzahlung");
    let target = SeriesKey {
        party: Party::Iban { iban: RENT_IBAN.into(), via: None },
        sign: Sign::Debit,
        part: None,
        currency: Some("EUR".into()),
    };
    let options =
        DetectOptions { reassigned: HashMap::from([(TransactionId(6), target.clone())]), ..DetectOptions::default() };
    let s = only(detect(&txs, &options, d(2026, 11, 5)));
    assert_eq!((s.key, s.members.len()), (target, 6));
}

// ------------------------------------------------------------------ fixed series and cadences

#[test]
fn subscription_is_a_monthly_fixed_series() {
    let days = [5, 4, 5, 6, 5, 7, 5, 5, 3, 5, 6, 5];
    let txs: Vec<Transaction> = (0..12u32)
        .map(|i| {
            let date = d(2026, 1, 1) + chrono::Months::new(i) + Days::new(days[i as usize] - 1);
            with_iban(i64::from(i) + 1, date, -1099, "Streamingdienst GmbH", "DE02120300000000202051")
        })
        .collect();
    let s = only(run(&txs, d(2026, 12, 20)));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-1099) });
    assert_eq!((s.cadence, s.anchor), (Cadence::Monthly, Anchor::Day(5)));
    assert_eq!(s.display_name, "Streamingdienst");
}

#[test]
fn weekend_shift_stays_monthly_around_day_1() {
    // 1 Aug 2026 is a Saturday (booked Mon 3 Aug), 1 Nov a Sunday (booked Mon 2 Nov).
    assert_eq!(d(2026, 8, 1).weekday(), Weekday::Sat);
    let dates = [d(2026, 6, 1), d(2026, 7, 1), d(2026, 8, 3), d(2026, 9, 1), d(2026, 10, 1), d(2026, 11, 2)];
    let txs: Vec<Transaction> =
        dates.into_iter().zip(1..).map(|(date, id)| with_iban(id, date, -90_000, "Vermieter", RENT_IBAN)).collect();
    let s = only(run(&txs, d(2026, 11, 5)));
    assert_eq!((s.cadence, s.anchor, s.certain), (Cadence::Monthly, Anchor::Day(1), true));
}

#[test]
fn end_of_month_series() {
    let txs: Vec<Transaction> = [d(2026, 1, 31), d(2026, 2, 28), d(2026, 3, 31)]
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_iban(id, date, -5000, "Sparplan", RENT_IBAN))
        .collect();
    let s = only(run(&txs, d(2026, 4, 3)));
    assert_eq!((s.cadence, s.anchor), (Cadence::Monthly, Anchor::EndOfMonth));
    assert_eq!(
        upcoming(&s, d(2026, 4, 4), d(2026, 6, 30), d(2026, 4, 3)),
        [d(2026, 4, 30), d(2026, 5, 31), d(2026, 6, 30)]
    );
}

#[test]
fn amounts_within_five_percent_are_fixed() {
    let dates = monthly(2025, 1, 10, 4);
    let make = |amounts: [i64; 4]| -> Vec<Transaction> {
        dates.iter().zip(amounts).zip(1..).map(|((&date, cents), id)| named(id, date, cents, "Strom")).collect()
    };
    let s = only(run(&make([-10_000, -10_200, -9_800, -10_150]), d(2025, 4, 20)));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-10_150) });
    assert!(
        run(&make([-10_000, -11_200, -10_000, -9_500]), d(2025, 12, 20)).is_empty(),
        "12 % apart, too old for a group"
    );
}

#[test]
fn salary_raise_keeps_one_series_with_the_new_amount() {
    let txs: Vec<Transaction> = monthly(2026, 6, 27, 6)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| {
            let cents = if id <= 3 { 345_000 } else { 362_000 };
            with_iban(id, date, cents, "Arbeitgeber AG", "DE44500105175407324931")
        })
        .collect();
    let s = only(run(&txs, d(2026, 11, 30)));
    assert_eq!(s.key.sign, Sign::Credit);
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(362_000) });
    assert_eq!(s.members.len(), 6);
    assert!(s.certain, "changed once with three identical after the change");
}

/// Shape of a real salary (anonymised: only days and amounts relative to the usual one): paid
/// between the 25th and 30th, one month 1.41 times the usual (bonus), a raise of 3 % with one
/// arrears month at 1.07, and two small credits of the same employer (1 % and 9 %).
#[test]
fn salary_with_bonus_raise_and_small_credits_is_one_series() {
    let iban = "DE44500105175407324931";
    let base = 300_000;
    let pay = [(28, 100), (25, 100), (30, 100), (28, 141), (27, 100), (26, 100), (29, 100), (27, 107), (28, 103)];
    let mut txs: Vec<Transaction> = pay
        .iter()
        .enumerate()
        .map(|(i, &(day, pct))| {
            let date = d(2026, 1, 1).checked_add_months(chrono::Months::new(i as u32)).unwrap();
            with_iban(i as i64 + 1, date.with_day(day).unwrap(), base * pct / 100, "Arbeitgeber AG", iban)
        })
        .collect();
    txs.push(with_iban(20, d(2026, 6, 11), base / 100, "Arbeitgeber AG", iban));
    txs.push(with_iban(21, d(2026, 11, 4), base * 9 / 100, "Arbeitgeber AG", iban));
    txs.push(with_iban(10, d(2026, 10, 28), base * 103 / 100, "Arbeitgeber AG", iban));
    txs.push(with_iban(11, d(2026, 11, 26), base * 103 / 100, "Arbeitgeber AG", iban));
    txs.sort_by_key(|t| t.data.booking_date);

    let s = only(run(&txs, d(2026, 12, 8)));
    assert_eq!(s.key.sign, Sign::Credit);
    assert_eq!(s.cadence, Cadence::Monthly);
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(309_000) }, "the current level");
    assert_eq!(s.members.len(), 11, "the bonus month is the salary of that month");
    let mut outliers = s.outliers.clone();
    outliers.sort();
    assert_eq!(outliers, [TransactionId(20), TransactionId(21)], "the small credits stay apart");
    assert!(!s.certain, "deviating amounts are never certain");
    assert!(!s.ended);
    assert!(s.confidence >= 60, "confidence {}", s.confidence);
    assert!(s.counts(UserDecision::None, DetectionMode::Automatic, 0));
}

#[test]
fn mostly_different_amounts_stay_no_fixed_series() {
    // Every month another amount (a freelancer's invoices): no level, no fixed series.
    let amounts = [100_000, 180_000, 95_000, 240_000, 130_000, 210_000];
    let txs: Vec<Transaction> = monthly(2026, 1, 15, 6)
        .into_iter()
        .zip(amounts)
        .zip(1..)
        .map(|((date, cents), id)| with_iban(id, date, cents, "Kunde GmbH", "DE02120300000000202051"))
        .collect();
    assert_eq!(run(&txs, d(2026, 6, 20)), []);
}

#[test]
fn level_change_larger_than_half_is_not_an_outlier() {
    let txs: Vec<Transaction> = monthly(2026, 1, 15, 6)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_mandate(id, date, if id <= 4 { -2000 } else { -4500 }, "Versicherung"))
        .collect();
    let s = only(run(&txs, d(2026, 6, 20)));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-4500) });
    assert_eq!(s.outliers, []);
    assert!(s.certain);
}

// ------------------------------------------------------------------ confidence and certain rule

#[test]
fn rent_for_six_months_is_certain() {
    let s = only(run(&rent(), d(2026, 11, 5)));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-115_000) });
    assert_eq!((s.cadence, s.anchor), (Cadence::Monthly, Anchor::Day(1)));
    assert!(s.certain);
    assert_eq!(s.confidence, 100);
    assert!(!s.ended);
}

#[test]
fn gap_is_not_certain() {
    // June to November with September missing.
    let dates = [d(2026, 6, 15), d(2026, 7, 15), d(2026, 8, 14), d(2026, 10, 15), d(2026, 11, 16)];
    let txs: Vec<Transaction> =
        dates.into_iter().zip(1..).map(|(date, id)| with_mandate(id, date, -3999, "Mobilfunk")).collect();
    let s = only(run(&txs, d(2026, 11, 20)));
    assert_eq!(s.cadence, Cadence::Monthly);
    assert!(!s.certain);
    assert_eq!(s.confidence, 84, "K 1.0, R 3/4, A 1, C 0.8");
}

#[test]
fn name_only_key_has_lower_confidence_than_mandate() {
    let dates = [d(2026, 8, 3), d(2026, 9, 6), d(2026, 10, 4)];
    let txs: Vec<Transaction> = dates
        .into_iter()
        .zip([-2000, -2050, -1980])
        .zip(1..)
        .map(|((date, cents), id)| named(id, date, cents, "Kiosk am Eck"))
        .collect();
    let name_only = only(run(&txs, d(2026, 10, 10)));
    assert_eq!(name_only.key.strength(), KeyStrength::Name);
    assert_eq!(name_only.confidence, 61, "K 0.75, R 1, A 0.985, C 0.4");

    let mandate: Vec<Transaction> = monthly(2025, 11, 4, 12)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_mandate(id, date, -2000, "Kiosk"))
        .collect();
    let strong = only(run(&mandate, d(2026, 10, 10)));
    assert_eq!(strong.confidence, 100);
    assert!(name_only.confidence < strong.confidence);
}

#[test]
fn iban_series_with_irregular_dates_pins_confidence() {
    // 6 occurrences, one 6 days late (the interval ending there is out of tolerance): R = 4/5.
    let dates = [d(2026, 1, 10), d(2026, 2, 10), d(2026, 3, 16), d(2026, 4, 10), d(2026, 5, 10), d(2026, 6, 10)];
    let txs: Vec<Transaction> = dates
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_iban(id, date, -6000, "Musikschule", "DE02100100100006820101"))
        .collect();
    let s = only(run(&txs, d(2026, 6, 15)));
    assert!(!s.certain);
    assert_eq!(s.confidence, 83, "0.9 · (0.4·0.8 + 0.3 + 0.3)");
}

// ------------------------------------------------------------------ spending groups

/// Weekly totals of a supermarket, newest week first (55–95 EUR).
const WEEK_TOTALS: [i64; 30] = [
    7230, 5810, 9120, 6640, 8450, 5520, 7790, 9480, 6010, 7350, 8820, 6230, 5990, 9010, 7470, 6880, 8140, 5650, 9330,
    7020, 6390, 8710, 5760, 7940, 9250, 6570, 8000, 6000, 7000, 9000,
];

#[test]
fn weekly_supermarket_group() {
    let data_date = d(2026, 11, 29);
    let card = AccountId(2);
    let mut txs = Vec::new();
    let mut id = 0;
    for (week, &total) in WEEK_TOTALS.iter().enumerate() {
        let end = data_date - Days::new(7 * week as u64);
        let parts = if week % 3 == 0 { vec![total * 2 / 5, total - total * 2 / 5] } else { vec![total] };
        for (i, cents) in parts.into_iter().enumerate() {
            id += 1;
            let mut t = named(id, end - Days::new(1 + 3 * i as u64), -cents, "GLS Kreditkarte");
            t.account_id = card;
            let remittance =
                if week % 2 == 0 { "REWE Markt GmbH Filiale 1234//Berlin/DE" } else { "REWE MARKT GMBH 0815" };
            t.data.remittance = Some(remittance.into());
            txs.push(t);
        }
    }
    let options = DetectOptions { card_accounts: HashSet::from([card]), ..DetectOptions::default() };
    let s = only(detect(&txs, &options, data_date));

    let mut last26: Vec<i64> = WEEK_TOTALS[..26].to_vec();
    let mean = (last26.iter().sum::<i64>() as f64 / 26.0).round() as i64;
    last26.sort_unstable();
    let (p80, p20) = (last26[20], last26[5]); // nearest rank: ceil(0.8·26) = 21, ceil(0.2·26) = 6
    assert_eq!(
        s.kind,
        SeriesKind::Group {
            average: Money::from_cents(-mean),
            cautious: Money::from_cents(-p80),
            optimistic: Money::from_cents(-p20)
        }
    );
    assert_eq!(s.cadence, Cadence::Weekly);
    assert_eq!(s.anchor, Anchor::Weekday((data_date - Days::new(1)).weekday()));
    assert_eq!(s.key, euro_debit("rewe markt"));
    assert_eq!((s.account, s.display_name.as_str(), s.certain), (card, "REWE Markt", false));
    assert!(s.confidence < 100);

    let next = upcoming(&s, d(2026, 11, 30), d(2026, 12, 13), data_date);
    assert_eq!(next, [d(2026, 12, 5), d(2026, 12, 12)]);
    assert!(next.iter().all(|n| n.weekday() == Weekday::Sat));
}

#[test]
fn rare_spending_is_no_group() {
    // Four pharmacy visits in three months: about one a month is sporadic, not a habit.
    let dates = [d(2026, 9, 3), d(2026, 9, 25), d(2026, 10, 14), d(2026, 11, 21)];
    let amounts = [-1290, -4550, -830, -1675];
    let txs: Vec<Transaction> = dates
        .into_iter()
        .zip(amounts)
        .zip(1..)
        .map(|((date, c), id)| named(id, date, c, "Apotheke am Markt"))
        .collect();
    assert_eq!(run(&txs, d(2026, 11, 30)), []);
}

#[test]
fn twice_a_month_becomes_a_monthly_group() {
    let dates = [
        d(2026, 9, 3),
        d(2026, 9, 14),
        d(2026, 9, 25),
        d(2026, 10, 9),
        d(2026, 10, 14),
        d(2026, 11, 2),
        d(2026, 11, 21),
    ];
    let amounts = [-1290, -2400, -4550, -1100, -830, -2210, -1675];
    let txs: Vec<Transaction> = dates
        .into_iter()
        .zip(amounts)
        .zip(1..)
        .map(|((date, c), id)| named(id, date, c, "Apotheke am Markt"))
        .collect();
    let s = only(run(&txs, d(2026, 11, 30)));
    assert_eq!(s.cadence, Cadence::Monthly);
    // Months ending 30 Nov, 30 Oct, 30 Sep (first purchase 3 Sep): sums 38.85, 19.30, 82.40.
    assert_eq!(
        s.kind,
        SeriesKind::Group {
            average: Money::from_cents(-4685),
            cautious: Money::from_cents(-8240),
            optimistic: Money::from_cents(-1930)
        }
    );
    assert!(s.confidence <= 75);
}

#[test]
fn an_everyday_chain_in_half_the_months_is_a_group() {
    // Months ending 30 Nov: purchases in Nov, Aug and Jul (twice), none in Oct, Sep and Jun; the
    // first one in May lies before the window.
    let dates = [d(2026, 5, 12), d(2026, 7, 6), d(2026, 7, 20), d(2026, 8, 25), d(2026, 11, 14)];
    let amounts = [-1990, -1745, -3120, -2655, -2380];
    let txs: Vec<Transaction> =
        dates.into_iter().zip(amounts).zip(1..).map(|((date, c), id)| named(id, date, c, "PENNY Markt 1234")).collect();
    let s = only(run(&txs, d(2026, 11, 30)));
    assert_eq!((s.cadence, s.ended), (Cadence::Monthly, false));
    // Sums 23.80, 0, 0, 26.55, 48.65 and 0 over six months.
    assert!(matches!(s.kind, SeriesKind::Group { average, .. } if average == Money::from_cents(-1650)), "{s:#?}");
    // Without November only two of six months had purchases.
    assert_eq!(run(&txs[..4], d(2026, 11, 30)), []);
}

#[test]
fn one_and_a_half_purchases_per_month_with_purchases_make_a_habit() {
    // A bakery in three of six months (Jun twice, Jul, Sep twice): five purchases.
    let dates = [d(2026, 6, 6), d(2026, 6, 24), d(2026, 7, 15), d(2026, 9, 9), d(2026, 9, 27)];
    let amounts = [-840, -1260, -975, -1130, -685];
    let txs: Vec<Transaction> = dates
        .into_iter()
        .zip(amounts)
        .zip(1..)
        .map(|((date, c), id)| named(id, date, c, "Baeckerei Kornfeld"))
        .collect();
    let s = only(run(&txs, d(2026, 11, 30)));
    assert_eq!((s.cadence, s.ended), (Cadence::Monthly, false));
    assert!(matches!(s.kind, SeriesKind::Group { average, .. } if average == Money::from_cents(-815)), "{s:#?}");
}

#[test]
fn a_spending_group_ends_after_three_empty_months() {
    // Twice a month from March to mid-August, then no more.
    let dates: Vec<NaiveDate> = (3..=8).flat_map(|m| [d(2026, m, 3), d(2026, m, 14)]).collect();
    let txs: Vec<Transaction> = dates
        .into_iter()
        .zip(1..)
        .map(|(date, id)| named(id, date, -(2200 + id * 370 % 1500), "tegut Markt 31"))
        .collect();
    // Two and a half months after 14 Aug: a pause a habit in half the months may take.
    let s = only(run(&txs, d(2026, 10, 30)));
    assert!(matches!(s.kind, SeriesKind::Group { .. }) && !s.ended, "{s:#?}");
    // Three months plus tolerance after it: ended.
    let s = only(run(&txs, d(2026, 11, 25)));
    assert!(matches!(s.kind, SeriesKind::Group { .. }) && s.ended, "{s:#?}");
}

/// A `PayPal` direct debit as GLS exports it: one mandate for everything, no ultimate creditor, the
/// merchant only in the remittance text with SEPA tags appended.
fn paypal(id: i64, date: NaiveDate, cents: i64, merchant: &str) -> Transaction {
    let mut t = named(id, date, cents, "PayPal Europe S.a.r.l. et Cie S.C.A");
    t.data.creditor_id = Some("LU96ZZZ0000000000000000058".into());
    t.data.mandate_ref = Some("ABCDEF1234567".into());
    t.data.remittance = Some(format!(
        "12345678901{id:02} PP.1234.PP . {merchant}, Ihr Einkauf bei {merchant} EREF: 12345678901{id:02} \
         PP.1234.PP MREF: ABCDEF1234567 CRED: LU96ZZZ0000000000000000058 IBAN: DE88500700100175526303 BIC: DEUTDEFFXXX"
    ));
    t
}

#[test]
fn paypal_subscription_is_its_own_series_and_one_offs_are_not_lumped() {
    let mut txs: Vec<Transaction> =
        monthly(2026, 3, 7, 9).into_iter().zip(1..).map(|(date, id)| paypal(id, date, -1099, "Spotify AB")).collect();
    // Twelve unrelated purchases at different shops in the same months.
    let shops = ["Thalia", "MediaMarkt", "Decathlon", "Etsy", "Otto", "Zalando"];
    for i in 0..12i64 {
        let date = d(2026, 3 + u32::try_from(i % 9).unwrap(), 12 + u32::try_from(i).unwrap());
        txs.push(paypal(100 + i, date, -(2_000 + 700 * i), shops[usize::try_from(i).unwrap() % shops.len()]));
    }
    txs.sort_by_key(|t| t.data.booking_date);
    let series = run(&txs, d(2026, 11, 30));
    let names: Vec<_> = series.iter().map(|s| (s.display_name.as_str(), s.members.len())).collect();
    let spotify = series
        .iter()
        .find(|s| s.display_name.starts_with("Spotify"))
        .unwrap_or_else(|| panic!("no Spotify: {names:?}"));
    assert_eq!(spotify.kind, SeriesKind::Fixed { amount: Money::from_cents(-1099) });
    assert_eq!(spotify.members.len(), 9);
    assert!(
        matches!(&spotify.key.party, Party::Mandate { via: Some(v), .. } if v == "spotify ab" || v == "spotify"),
        "{:?}",
        spotify.key
    );
    assert!(!series.iter().any(|s| s.members.len() > 9), "no PayPal-wide group: {series:#?}");
}

/// One merchant behind `PayPal`, about one purchase a month, no amount twice, no day pattern. That is sporadic spending, not a habit, so nothing is detected.
#[test]
fn sporadic_purchases_behind_paypal_are_not_a_series() {
    let buys = [(6, 3, -4_190), (7, 22, -12_350), (8, 9, -7_820), (9, 27, -9_940), (10, 14, -15_600), (11, 2, -6_710)];
    let txs: Vec<Transaction> = buys
        .iter()
        .zip(1..)
        .map(|(&(m, day, c), id)| paypal(id, d(2026, m, day), c, "Kleinanzeigen Marktplatz"))
        .collect();
    assert_eq!(run(&txs, d(2026, 11, 30)), []);
}

#[test]
fn group_confidence_does_not_count_the_mandate() {
    // Weekly purchases under one mandate: a real habit, but a mandate proves no fixed contract.
    let txs: Vec<Transaction> = (0..26i64)
        .map(|w| {
            let date = d(2026, 6, 6) + Days::new(7 * u64::try_from(w).unwrap());
            paypal(w + 1, date, -(4_000 + (w % 5) * 900), "Bio Kiste")
        })
        .collect();
    let s = only(run(&txs, d(2026, 11, 30)));
    assert!(matches!(s.kind, SeriesKind::Group { .. }));
    assert!(s.confidence <= 75, "a group scores at most like a name key: {}", s.confidence);
}

#[test]
fn adyen_with_a_new_mandate_per_purchase_still_forms_a_series() {
    let txs: Vec<Transaction> = monthly(2026, 4, 20, 6)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| {
            let mut t = named(id, date, -1299, "Adyen N.V.");
            t.data.creditor_id = Some("NL22ZZZ341584480000".into());
            t.data.mandate_ref = Some(format!("MANDATE-{id}"));
            t.data.ultimate_counterparty = Some("Netflix International B.V.".into());
            t
        })
        .collect();
    let s = only(run(&txs, d(2026, 9, 25)));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-1299) });
    assert_eq!(s.members.len(), 6);
    assert_eq!(s.display_name, "Netflix International");
}

/// `PayPal`-like spending: small purchases most months, one large month. The 80th percentile of
/// the monthly sums lies below the mean, but cautious must never be the smaller estimate.
#[test]
fn cautious_is_never_below_the_average() {
    // One busy month of several mid-sized purchases (none a one-off), small months otherwise.
    let dates = [
        d(2026, 6, 10),
        d(2026, 7, 4),
        d(2026, 8, 12),
        d(2026, 9, 9),
        d(2026, 9, 20),
        d(2026, 10, 3),
        d(2026, 10, 8),
        d(2026, 10, 14),
        d(2026, 10, 19),
        d(2026, 10, 25),
        d(2026, 11, 5),
        d(2026, 11, 16),
    ];
    let amounts = [-1500, -1200, -1800, -1000, -1500, -6000, -6000, -6000, -6000, -1100, -1400, -900];
    let txs: Vec<Transaction> =
        dates.into_iter().zip(amounts).zip(1..).map(|((date, c), id)| named(id, date, c, "PayPal Europe")).collect();
    let s = only(run(&txs, d(2026, 11, 30)));
    let SeriesKind::Group { average, cautious, optimistic } = s.kind else { panic!("not a group: {:?}", s.kind) };
    assert_eq!(s.outliers, [], "60 EUR is 4 times the median purchase, not a one-off");
    // Monthly sums 23, 251, 25, 18, 12 and 15 EUR: mean 57.33, 80th percentile only 25.
    assert_eq!(average, Money::from_cents(-5733));
    assert_eq!(cautious, average, "the cautious estimate is at least the mean");
    assert!(optimistic.abs() <= average.abs());
    assert_eq!(optimistic, Money::from_cents(-1500));
}

/// Small purchases at a marketplace and once a laptop (far above the usual purchase): the laptop
/// is a one-off and does not inflate the monthly estimate.
#[test]
fn one_off_purchase_stays_out_of_a_group() {
    // Two small purchases a month for six months, and one laptop on 16 Nov.
    let mut txs: Vec<Transaction> = (0..12u32)
        .map(|i| {
            let date = d(2026, 6 + i / 2, if i % 2 == 0 { 5 } else { 19 });
            named(i64::from(i) + 1, date, -1000 - i64::from(i) * 150, "Marktplatz Shop")
        })
        .collect();
    txs.push(named(99, d(2026, 11, 16), -162_000, "Marktplatz Shop"));
    txs.sort_by_key(|t| t.data.booking_date);
    let s = only(run(&txs, d(2026, 11, 30)));
    let SeriesKind::Group { average, cautious, .. } = s.kind else { panic!("not a group: {:?}", s.kind) };
    assert_eq!(s.outliers, [TransactionId(99)], "the laptop is a one-off");
    assert_eq!(s.members.len(), 12);
    assert!(cautious.abs() < Money::euros(90), "cautious {cautious:?}");
    assert!(average.abs() <= cautious.abs());
}

/// The shape of real EDEKA debits: girocard direct debits (ELV) with one creditor ID but a new
/// mandate for every purchase, and the export switched from "EDEKA Markt" as counterparty to a
/// network operator with EDEKA as ultimate creditor. About five purchases a month, one month
/// without any (holiday). All of it is one spending group.
#[test]
fn girocard_debits_with_a_mandate_per_purchase_form_one_group() {
    let mut txs = vec![];
    let mut id = 0i64;
    for month in [5u32, 6, 7, 8, 10, 11] {
        for day in [3u32, 9, 15, 21, 27] {
            id += 1;
            let mut t = named(id, d(2026, month, day), -(2_500 + (id % 7) * 900), "EDEKA Markt");
            t.data.creditor_id = Some("DE12ZZZ00000123456".into());
            t.data.mandate_ref = Some(format!("ELV{id:08}"));
            if month >= 10 {
                t.data.counterparty_name = Some("Zahlungsnetz GmbH".into());
                t.data.ultimate_counterparty = Some("EDEKA Markt Musterstadt und Umgebung".into());
            }
            txs.push(t);
        }
    }
    let s = only(run(&txs, d(2026, 11, 30)));
    assert!(matches!(s.kind, SeriesKind::Group { .. }), "{:?}", s.kind);
    assert_eq!(s.members.len(), 30, "old and new format, all mandates");
    assert!(!s.ended);
    assert!(s.confidence <= 75);
}

/// A debit card of the bank (girocard and credit card in one): the card issuer debits every
/// purchase with its own creditor ID and a new mandate, the shop as ultimate creditor. No series
/// may hold purchases of two shops (recurrence-detection: Single-use mandates).
#[test]
fn a_card_issuer_does_not_bundle_different_shops() {
    let shops = ["NETTO Marken-Discount", "REWE Markt", "Aral Tankstelle", "Buchhandlung Lesezeichen"];
    let mut txs = vec![];
    let mut id = 0i64;
    for month in 6u32..=11 {
        for day in [4u32, 12, 19, 26] {
            id += 1;
            let shop = shops[usize::try_from(id * 3 + i64::from(month)).unwrap() % shops.len()];
            let mut t = named(id, d(2026, month, day), -(1_200 + (id % 5) * 700), "Musterbank Kartenservice");
            t.data.creditor_id = Some("DE98ZZZ09999999999".into());
            t.data.mandate_ref = Some(format!("KRT{id:08}"));
            t.data.ultimate_counterparty = Some(shop.into());
            txs.push(t);
        }
    }
    let shop_of: HashMap<TransactionId, String> =
        txs.iter().map(|t| (t.id, t.data.ultimate_counterparty.clone().unwrap())).collect();
    let found = run(&txs, d(2026, 11, 30));
    for s in &found {
        let shops: HashSet<&String> = s.members.iter().map(|id| &shop_of[id]).collect();
        assert_eq!(shops.len(), 1, "a series across shops: {s:#?}");
    }
    // Each shop is a counterparty of its own: NETTO, visited every month, is a group.
    assert!(found.iter().any(|s| shop_of[&s.members[0]].starts_with("NETTO")), "{found:#?}");
}

/// One drugstore chain with one creditor ID for all its branches; the ultimate creditor names
/// the branch. One brand: all branches are one spending group.
#[test]
fn a_chain_with_one_creditor_for_its_branches_stays_one_group() {
    let branches = ["dm-drogerie markt Musterstadt", "dm-drogerie markt Nordstadt", "dm-drogerie markt Suedstadt"];
    let mut txs = vec![];
    let mut id = 0i64;
    for month in 6u32..=11 {
        for day in [5u32, 16, 25] {
            id += 1;
            let mut t = named(id, d(2026, month, day), -(900 + (id % 4) * 650), "Zahlungsnetz GmbH");
            t.data.creditor_id = Some("DE55ZZZ00000654321".into());
            t.data.mandate_ref = Some(format!("ELV{id:08}"));
            t.data.ultimate_counterparty = Some(branches[usize::try_from(id).unwrap() % branches.len()].into());
            txs.push(t);
        }
    }
    let s = only(run(&txs, d(2026, 11, 30)));
    assert!(matches!(s.kind, SeriesKind::Group { .. }), "{:?}", s.kind);
    assert_eq!(s.members.len(), 18, "all branches");
}

/// The shape of real Netto purchases in the last six months: 1, 0, 1, 0, 1, 1. A supermarket is
/// an everyday need, so that is a habit; the same shape at a marketplace is not.
#[test]
fn everyday_chains_need_one_purchase_a_month() {
    let shape = [(6u32, 1usize), (7, 0), (8, 1), (9, 0), (10, 1), (11, 1)];
    let build = |name: &str| -> Vec<Transaction> {
        let mut id = 0;
        let mut txs = vec![];
        for (month, n) in shape {
            for k in 0..n {
                id += 1;
                txs.push(named(id, d(2026, month, 10 + u32::try_from(k).unwrap()), -(1_800 + id * 230), name));
            }
        }
        txs
    };
    let netto = only(run(&build("NETTO Marken-Discount"), d(2026, 11, 30)));
    assert!(matches!(netto.kind, SeriesKind::Group { .. }), "{:?}", netto.kind);
    assert_eq!(run(&build("Kleinanzeigen Marktplatz"), d(2026, 11, 30)), []);
    assert!(group::is_everyday_chain("EDEKA Markt Musterstadt"));
    assert!(!group::is_everyday_chain("Nettokredit Bank"));
}

/// The shape of a real broadcasting fee: quarterly under one mandate, 91 and 92 days apart, the
/// first debit 1.67 times the others (arrears). Two regular quarters are enough.
#[test]
fn quarterly_fee_with_two_regular_debits_is_detected() {
    let dates = [d(2026, 2, 16), d(2026, 5, 18), d(2026, 8, 18)];
    let amounts = [-9_180, -5_508, -5_508];
    let txs: Vec<Transaction> = dates
        .into_iter()
        .zip(amounts)
        .zip(1..)
        .map(|((date, c), id)| {
            let mut t = with_mandate(id, date, c, "Rundfunk ARD, ZDF, DRadio");
            t.data.creditor_id = Some("DE96ZZZ00000004649".into());
            t
        })
        .collect();
    let s = only(run(&txs, d(2026, 10, 27)));
    assert_eq!(s.cadence, Cadence::Quarterly);
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-5_508) });
    assert_eq!(s.outliers, [TransactionId(1)], "the arrears debit");
    assert!(!s.certain && !s.ended);
    assert_eq!(upcoming(&s, d(2026, 10, 28), d(2027, 3, 31), d(2026, 10, 27)), [d(2026, 11, 18), d(2027, 2, 18)]);
}

#[test]
fn two_equal_transfers_to_a_name_are_no_series() {
    let txs = vec![named(1, d(2026, 3, 10), -5_000, "Max Freund"), named(2, d(2026, 9, 9), -5_000, "Max Freund")];
    assert_eq!(run(&txs, d(2026, 10, 1)), []);
}

#[test]
fn merged_fuel_stations_form_one_group() {
    // Two stations, each about every 18 days for a year, merged by the user.
    let mut txs = vec![];
    let mut id = 0;
    for i in 0..40u64 {
        id += 1;
        let station = if i % 2 == 0 { "ARAL Station" } else { "Shell Station" };
        let mut t = named(id, d(2026, 1, 3) + Days::new(i * 9), -(5_000 + (id % 6) * 500), "GLS Kreditkarte");
        t.data.remittance = Some(format!("{station}//Kartenzahlung"));
        txs.push(t);
    }
    let options = DetectOptions {
        card_accounts: [AccountId(1)].into_iter().collect(),
        merges: [(euro_debit("shell station"), euro_debit("aral station"))].into_iter().collect(),
        ..DetectOptions::default()
    };
    let series = detect(&txs, &options, d(2026, 12, 8));
    let s = only(series);
    assert!(matches!(s.kind, SeriesKind::Group { .. }), "{:?}", s.kind);
}

#[test]
fn credits_never_form_groups() {
    let dates = [d(2026, 11, 2), d(2026, 11, 9), d(2026, 11, 13), d(2026, 11, 20), d(2026, 11, 27)];
    let txs: Vec<Transaction> =
        dates.into_iter().zip(1..).map(|(date, id)| named(id, date, 1000 + id * 377, "Flohmarkt")).collect();
    assert_eq!(run(&txs, d(2026, 11, 30)), []);
}

// ------------------------------------------------------------------ outliers, account, ended

#[test]
fn annual_back_payment_is_an_outlier() {
    let mut txs: Vec<Transaction> = monthly(2025, 1, 2, 12)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_mandate(id, date, -8500, "Stadtwerke"))
        .collect();
    txs.push(with_mandate(13, d(2025, 3, 20), -41_250, "Stadtwerke"));
    let s = only(run(&txs, d(2025, 12, 15)));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-8500) });
    assert_eq!(s.members, ids(1..=12));
    assert_eq!(s.outliers, [TransactionId(13)]);
    assert!(s.certain);
}

#[test]
fn subscription_moved_to_the_card_books_on_the_card() {
    let (checking, card) = (AccountId(1), AccountId(2));
    let mut txs: Vec<Transaction> =
        monthly(2026, 6, 8, 5).into_iter().zip(1..).map(|(date, id)| named(id, date, -1099, "Spotify GmbH")).collect();
    for (date, id) in [(d(2026, 11, 8), 6), (d(2026, 12, 8), 7)] {
        let mut t = named(id, date, -1099, "GLS Kreditkarte");
        t.account_id = card;
        t.data.remittance = Some("SPOTIFY GMBH//Stockholm/SE".into());
        txs.push(t);
    }
    let options = DetectOptions { card_accounts: HashSet::from([card]), ..DetectOptions::default() };
    let s = only(detect(&txs, &options, d(2026, 12, 10)));
    assert_eq!(s.members, ids(1..=7));
    assert_eq!(s.account, card);
    assert_ne!(s.account, checking);
}

#[test]
fn cancelled_subscription_is_ended_and_reactivates() {
    let mut txs: Vec<Transaction> =
        monthly(2026, 3, 5, 6).into_iter().zip(1..).map(|(date, id)| with_mandate(id, date, -799, "Magazin")).collect();
    let s = only(run(&txs, d(2026, 12, 10)));
    assert_eq!(s.last_date, d(2026, 8, 5));
    assert!(s.ended);
    assert!(!s.counts(UserDecision::Confirmed, DetectionMode::Automatic, 0));
    assert_eq!(upcoming(&s, d(2026, 12, 11), d(2027, 3, 31), d(2026, 12, 10)), []);

    // Still active two periods plus tolerance after the last charge.
    assert!(!only(run(&txs, d(2026, 10, 9))).ended);
    assert!(only(run(&txs, d(2026, 10, 10))).ended);

    txs.push(with_mandate(7, d(2026, 12, 5), -799, "Magazin"));
    let s = only(run(&txs, d(2026, 12, 10)));
    assert!(!s.ended, "a new charge reactivates the series");
    assert_eq!(s.members.len(), 7);
}

#[test]
fn restored_quarterly_series_counts_until_a_new_occurrence_ends_it_anew() {
    let dates = [d(2025, 1, 15), d(2025, 4, 15), d(2025, 7, 15), d(2025, 10, 15), d(2026, 1, 15)];
    let mut txs: Vec<Transaction> =
        dates.into_iter().zip(1..).map(|(date, id)| with_iban(id, date, 12_000, "Mieter", RENT_IBAN)).collect();
    let data_date = d(2026, 8, 20);
    let s = only(run(&txs, data_date));
    assert_eq!(s.cadence, Cadence::Quarterly);
    assert!(s.ended, "April and July skipped");

    let options = DetectOptions { restored: HashMap::from([(s.key.clone(), data_date)]), ..DetectOptions::default() };
    let restored = only(detect(&txs, &options, data_date));
    assert!(!restored.ended);
    assert!(restored.counts(UserDecision::None, DetectionMode::Automatic, 0));
    assert_eq!(upcoming(&restored, d(2026, 8, 21), d(2026, 12, 31), data_date), [d(2026, 10, 15)]);
    assert!(!only(detect(&txs, &options, d(2026, 12, 1))).ended, "the next run does not end it");

    txs.push(with_iban(6, d(2026, 10, 14), 12_000, "Mieter", RENT_IBAN));
    assert!(only(detect(&txs, &options, d(2027, 6, 1))).ended, "ends anew after a new occurrence");
}

// ------------------------------------------------------------------ counting state

#[test]
fn certain_rent_counts_in_strict_mode_unless_rejected() {
    let s = only(run(&rent(), d(2026, 11, 5)));
    assert!(s.counts(UserDecision::None, DetectionMode::OnlyConfirmed, 0));
    assert!(!s.counts(UserDecision::Rejected, DetectionMode::OnlyConfirmed, 0));
    assert!(!s.counts(UserDecision::Rejected, DetectionMode::Automatic, 0));
}

#[test]
fn uncertain_series_needs_confirmation_in_strict_mode() {
    let mut s = only(run(&rent(), d(2026, 11, 5)));
    s.certain = false;
    s.confidence = 92;
    assert!(!s.counts(UserDecision::None, DetectionMode::OnlyConfirmed, 0));
    assert!(s.counts(UserDecision::Confirmed, DetectionMode::OnlyConfirmed, 0));
    assert!(s.counts(UserDecision::None, DetectionMode::Automatic, 90));
}

// ------------------------------------------------------------------ next occurrence

#[test]
fn missed_occurrence_is_dropped_and_the_next_one_counts() {
    let txs: Vec<Transaction> = monthly(2026, 6, 15, 5)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_iban(id, date, -4500, "Versicherung", "DE02100100100006820101"))
        .collect();
    let data_date = d(2026, 11, 20);
    let s = only(run(&txs, data_date));
    assert_eq!(upcoming(&s, d(2026, 11, 21), d(2027, 1, 31), data_date), [d(2026, 12, 15), d(2027, 1, 15)]);
}

#[test]
fn salary_not_yet_booked_stays_pending() {
    let txs: Vec<Transaction> = monthly(2026, 6, 28, 5)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_iban(id, date, 362_000, "Arbeitgeber AG", "DE44500105175407324931"))
        .collect();
    let data_date = d(2026, 11, 29);
    let s = only(run(&txs, data_date));
    assert_eq!(s.anchor, Anchor::Day(28));
    assert_eq!(
        upcoming(&s, d(2026, 11, 30), d(2027, 1, 31), data_date),
        [d(2026, 11, 30), d(2026, 12, 28), d(2027, 1, 28)],
        "the 28 Nov salary is expected on the day after the data date"
    );
    // Beyond the 4-day tolerance it is dropped.
    assert_eq!(upcoming(&s, d(2026, 12, 4), d(2026, 12, 31), d(2026, 12, 3)), [d(2026, 12, 28)]);
}

#[test]
fn weekly_fixed_series_steps_from_the_last_occurrence() {
    let txs: Vec<Transaction> = (0..6u64)
        .map(|w| with_iban(w as i64 + 1, d(2026, 10, 2) + Days::new(7 * w), -1500, "Putzhilfe", RENT_IBAN))
        .collect();
    let s = only(run(&txs, d(2026, 11, 7)));
    assert_eq!((s.cadence, s.anchor), (Cadence::Weekly, Anchor::Weekday(Weekday::Fri)));
    assert_eq!(
        upcoming(&s, d(2026, 11, 8), d(2026, 11, 30), d(2026, 11, 7)),
        [d(2026, 11, 13), d(2026, 11, 20), d(2026, 11, 27)]
    );
}

// ------------------------------------------------------------------ re-detection

#[test]
fn new_month_joins_the_existing_series_deterministically() {
    let mut txs: Vec<Transaction> = monthly(2026, 1, 2, 10)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_mandate(id, date, -8500, "Stadtwerke"))
        .collect();
    let before = only(run(&txs, d(2026, 10, 5)));
    assert_eq!(run(&txs, d(2026, 10, 5)), vec![before.clone()], "deterministic");
    txs.push(with_mandate(11, d(2026, 11, 2), -8500, "Stadtwerke"));
    let after = only(run(&txs, d(2026, 11, 5)));
    assert_eq!(after.key, before.key);
    assert_eq!(after.members.last(), Some(&TransactionId(11)));
}

// ------------------------------------------------------------------ parts by amount, gaps, user series

/// Two creators on one platform behind one `PayPal` merchant: 2.38 € around the 3rd and 6.85 €
/// around the 22nd, many months skipped, one prorated charge and one deviating amount.
fn two_creators() -> Vec<Transaction> {
    let first = [(1, 5), (2, 3), (3, 3), (4, 7), (7, 3), (9, 3), (12, 3)];
    let second = [(1, 21), (2, 23), (3, 23), (6, 23), (9, 22)];
    let mut txs: Vec<Transaction> = Vec::new();
    for (m, day) in first {
        txs.push(paypal(txs.len() as i64 + 1, d(2026, m, day), -238, "Patreon"));
    }
    for (m, day) in second {
        txs.push(paypal(txs.len() as i64 + 1, d(2026, m, day), -685, "Patreon"));
    }
    txs.push(paypal(50, d(2026, 6, 3), -46, "Patreon"));
    txs.push(paypal(51, d(2026, 11, 23), -643, "Patreon"));
    txs.sort_by_key(|t| t.data.booking_date);
    txs
}

#[test]
fn several_subscriptions_of_one_merchant_become_parts() {
    let series = run(&two_creators(), d(2026, 12, 9));
    let by_part: Vec<(Option<i64>, usize)> = series.iter().map(|s| (s.key.part, s.members.len())).collect();
    assert_eq!(by_part, [(Some(238), 7), (Some(685), 5)], "{series:#?}");
    for s in &series {
        assert_eq!(s.cadence, Cadence::Monthly);
        assert!(!s.ended && !s.certain, "{s:#?}");
        assert!(s.display_name.starts_with("Patreon"), "{}", s.display_name);
        assert_eq!(s.key.base(), SeriesKey { part: None, ..s.key.clone() });
    }
    assert_eq!(series[0].anchor, Anchor::Day(3));
    assert_eq!(series[1].anchor, Anchor::Day(23));
    // Gaps lower the confidence: 7 of 12 months is less regular than every month.
    assert!(series[0].confidence < confidence(KeyStrength::Mandate, 1.0, 0.0, 7, false));
}

#[test]
fn a_part_keeps_its_key_when_the_price_changes() {
    // Creator A every month; creator B 6.85 € from January to April, then 7.85 € from May on.
    let mut txs: Vec<Transaction> = (1..=10).map(|m| paypal(i64::from(m), d(2026, m, 3), -238, "Patreon")).collect();
    for m in 1..=10u32 {
        let cents = if m <= 4 { -685 } else { -785 };
        txs.push(paypal(20 + i64::from(m), d(2026, m, 22), cents, "Patreon"));
    }
    txs.sort_by_key(|t| t.data.booking_date);
    let parts_at = |date| {
        let upto: Vec<Transaction> = txs.iter().filter(|t| t.data.booking_date <= date).cloned().collect();
        run(&upto, date).iter().map(|s| (s.key.part, s.members.len())).collect::<Vec<_>>()
    };
    // Three bookings at the new price join the old ones; more of them must not rename the part,
    // or the user's decision about it would be lost.
    assert_eq!(parts_at(d(2026, 7, 25)), [(Some(238), 7), (Some(685), 7)]);
    assert_eq!(parts_at(d(2026, 10, 25)), [(Some(238), 10), (Some(685), 10)]);
}

/// Weekly shopping of 26 weeks up to `last`, the amount varying a little.
fn weekly_shopping(last: NaiveDate) -> Vec<Transaction> {
    (0..26i64)
        .map(|w| named(w + 1, last - Days::new(7 * w.unsigned_abs()), -3_000 - (w * 1_237) % 2_500, "EDEKA Center"))
        .rev()
        .collect()
}

#[test]
fn each_series_is_judged_by_its_own_accounts_data() {
    // The checking account was exported up to 8 Nov, the card up to 30 Nov.
    let checking_date = d(2026, 11, 8);
    let overall = d(2026, 11, 30);
    let mut txs = weekly_shopping(checking_date);
    let mut book = named(100, overall, -1_000, "Buchhandlung");
    book.account_id = AccountId(2);
    txs.push(book);
    let edeka = |series: Vec<DetectedSeries>| series.into_iter().find(|s| s.display_name.starts_with("EDEKA")).unwrap();
    let alone = edeka(run(&weekly_shopping(checking_date), checking_date));
    let shape = |s: &DetectedSeries| (s.cadence, s.kind, s.ended);
    assert_eq!(shape(&alone).0, Cadence::Weekly);
    // Judged by the card's newer data, three empty weeks make it look like another habit.
    assert_ne!(shape(&edeka(run(&txs, overall))), shape(&alone));
    let options = DetectOptions {
        account_data_dates: HashMap::from([(AccountId(1), checking_date), (AccountId(2), overall)]),
        ..DetectOptions::default()
    };
    assert_eq!(shape(&edeka(detect(&txs, &options, overall))), shape(&alone));
}

#[test]
fn an_edited_rhythm_decides_when_a_series_ended() {
    let txs: Vec<Transaction> = monthly(2026, 1, 15, 6)
        .into_iter()
        .zip(1..)
        .map(|(date, id)| with_mandate(id, date, -3_000, "Versicherung"))
        .collect();
    let data_date = d(2026, 9, 1);
    let detected = only(run(&txs, data_date));
    assert!(detected.ended, "monthly, nothing since 15 Jun");
    // The user corrected it to quarterly: the next booking is due in September.
    let options = DetectOptions {
        rhythms: HashMap::from([(detected.key, (Some(Cadence::Quarterly), None))]),
        ..DetectOptions::default()
    };
    let s = only(detect(&txs, &options, data_date));
    assert_eq!(s.cadence, Cadence::Quarterly);
    assert!(!s.ended, "{s:#?}");
}

#[test]
fn a_group_set_to_monthly_is_summed_per_month() {
    let last = d(2026, 11, 28);
    let txs = weekly_shopping(last);
    let weekly = only(run(&txs, last));
    let SeriesKind::Group { average: per_week, .. } = weekly.kind else { panic!("not a group: {weekly:#?}") };
    assert_eq!(weekly.cadence, Cadence::Weekly);
    let options = DetectOptions {
        rhythms: HashMap::from([(weekly.key, (Some(Cadence::Monthly), None))]),
        ..DetectOptions::default()
    };
    let s = only(detect(&txs, &options, last));
    assert_eq!(s.cadence, Cadence::Monthly);
    assert!(matches!(s.anchor, Anchor::Day(_) | Anchor::EndOfMonth), "{:?}", s.anchor);
    // A month holds four or five weeks of shopping, not one.
    let SeriesKind::Group { average: per_month, .. } = s.kind else { panic!("not a group") };
    let ratio = per_month.cents() as f64 / per_week.cents() as f64;
    assert!((3.8..=4.9).contains(&ratio), "{per_week:?} a week, {per_month:?} a month");
}

#[test]
fn a_fixed_series_moved_to_another_rhythm_gets_a_fitting_anchor() {
    // Weekly on Saturdays; the user makes it monthly without picking a day.
    let last = d(2026, 11, 28);
    let txs: Vec<Transaction> = (0..10i64)
        .map(|w| with_mandate(w + 1, last - Days::new(7 * (9 - w.unsigned_abs())), -2_500, "Verein"))
        .collect();
    let weekly = only(run(&txs, last));
    assert_eq!((weekly.cadence, weekly.anchor), (Cadence::Weekly, Anchor::Weekday(Weekday::Sat)));
    let options = DetectOptions {
        rhythms: HashMap::from([(weekly.key, (Some(Cadence::Monthly), None))]),
        ..DetectOptions::default()
    };
    let s = only(detect(&txs, &options, last));
    assert_eq!((s.cadence, s.anchor), (Cadence::Monthly, Anchor::Day(28)));
}

#[test]
fn monthly_series_with_gaps_needs_half_the_months_and_the_same_day() {
    let at = |months: &[u32], day: u32| -> Vec<Transaction> {
        months.iter().zip(1..).map(|(&m, id)| with_mandate(id, d(2026, m, day), -999, "Abo")).collect()
    };
    let s = only(run(&at(&[1, 2, 4, 6, 7], 10), d(2026, 7, 20)));
    assert_eq!((s.cadence, s.anchor, s.members.len()), (Cadence::Monthly, Anchor::Day(10), 5));
    // Fewer than half the months, or a gap of four months: no series.
    assert_eq!(run(&at(&[1, 3, 5, 8, 11], 10), d(2026, 11, 20)), []);
    assert_eq!(run(&at(&[1, 3, 4, 8, 10], 10), d(2026, 10, 20)), []);
    // Ended only after the longest gap (2 months) plus one month without a booking.
    let late = only(run(&at(&[1, 2, 4, 6, 7], 10), d(2026, 10, 14)));
    assert!(!late.ended);
    assert!(only(run(&at(&[1, 2, 4, 6, 7], 10), d(2026, 10, 15))).ended);
}

#[test]
fn one_subscription_among_random_purchases_is_the_counterpartys_series() {
    let mut txs: Vec<Transaction> =
        monthly(2026, 2, 14, 10).into_iter().zip(1..).map(|(date, id)| paypal(id, date, -899, "Amazon")).collect();
    for (i, (m, day, c)) in
        [(2, 3, -2_350), (3, 19, -4_710), (5, 8, -1_290), (6, 27, -6_400), (8, 2, -3_150), (10, 11, -990)]
            .into_iter()
            .enumerate()
    {
        txs.push(paypal(100 + i as i64, d(2026, m, day), c, "Amazon"));
    }
    txs.sort_by_key(|t| t.data.booking_date);
    let s = only(run(&txs, d(2026, 11, 20)));
    // One subscription needs no part key; the purchases stay unassigned.
    assert_eq!((s.key.part, s.members.len()), (None, 10));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-899) });
}

#[test]
fn an_ended_subscription_among_purchases_stays_shown_as_ended() {
    // An e-book flat rate of 7.99 € for two years, cancelled eight months ago; single e-books of
    // 4.59 € to 11.89 € at the same shop all along, so the whole history is no fixed series.
    let mut txs: Vec<Transaction> =
        monthly(2024, 1, 5, 24).into_iter().zip(1..).map(|(date, id)| paypal(id, date, -799, "Buchladen")).collect();
    let buys = [
        (2024, 2, 17, -499),
        (2024, 4, 3, -1_099),
        (2024, 6, 22, -649),
        (2024, 9, 9, -1_149),
        (2024, 11, 28, -549),
        (2025, 2, 14, -999),
        (2025, 5, 2, -459),
        (2025, 7, 19, -1_049),
        (2025, 9, 30, -599),
        (2025, 12, 11, -1_129),
        (2026, 2, 23, -479),
        (2026, 5, 8, -1_079),
        (2026, 7, 1, -529),
        (2026, 8, 12, -1_189),
    ];
    for (i, (y, m, day, c)) in buys.into_iter().enumerate() {
        txs.push(paypal(100 + i as i64, d(y, m, day), c, "Buchladen"));
    }
    txs.sort_by_key(|t| t.data.booking_date);
    // Nothing of the shop recurs now, so the last months do not replace the old subscription.
    let s = only(run(&txs, d(2026, 8, 20)));
    assert_eq!((s.key.part, s.members.len(), s.ended), (None, 24, true), "{s:#?}");
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-799) });
}

#[test]
fn a_whole_counterparty_that_is_a_series_is_not_split() {
    // Rent with one deviating month: the counterparty itself is the series, no part key.
    let s = only(run(&rent(), d(2026, 11, 5)));
    assert_eq!(s.key.part, None);
}

#[test]
fn user_series_takes_bookings_within_ten_percent_whatever_the_rhythm() {
    let mut txs = two_creators();
    // One yearly payment, seen once: only a user series can know it recurs.
    txs.push(with_mandate(60, d(2026, 3, 15), -12_000, "Versicherung"));
    let insurance = key_for(&txs[txs.len() - 1], false).unwrap().with_part(12_000);
    let creator = key_for(&txs[0], false).unwrap().with_part(685);
    let options = DetectOptions {
        rules: HashMap::from([
            (insurance.clone(), rule(Cadence::Yearly, &[12_000])),
            (creator.clone(), rule(Cadence::Monthly, &[685])),
        ]),
        ..DetectOptions::default()
    };
    let series = detect(&txs, &options, d(2026, 12, 9));
    let yearly = series.iter().find(|s| s.key == insurance).expect("user series of one booking");
    assert_eq!((yearly.cadence, yearly.members.len(), yearly.ended), (Cadence::Yearly, 1, false));
    assert_eq!(upcoming(yearly, d(2027, 1, 1), d(2027, 12, 31), d(2026, 12, 9)), [d(2027, 3, 15)]);
    // The user's 6.85 € series also takes the 6.43 € booking the automatic part leaves out.
    let own = series.iter().find(|s| s.key == creator).unwrap();
    assert_eq!((own.members.len(), own.kind), (6, SeriesKind::Fixed { amount: Money::from_cents(-643) }));
    assert!(series.iter().any(|s| s.key.part == Some(238)), "the other creator stays an automatic part");
}

#[test]
fn user_series_of_one_booking_leaves_the_rest_alone() {
    // A user series whose amount matches nothing else; the other bookings form no series.
    let txs: Vec<Transaction> = [(1, 4, -2_350), (2, 19, -4_710), (4, 8, -1_290)]
        .iter()
        .zip(1..)
        .map(|(&(m, day, c), id)| paypal(id, d(2026, m, day), c, "Shop"))
        .collect();
    let own = key_for(&txs[0], false).unwrap().with_part(2_350);
    let options = DetectOptions {
        rules: HashMap::from([(own.clone(), rule(Cadence::Yearly, &[2_350]))]),
        ..DetectOptions::default()
    };
    let s = only(detect(&txs, &options, d(2026, 5, 1)));
    assert_eq!((s.key, s.members), (own, vec![TransactionId(1)]));
}

/// A user series rule as "Make recurring" makes it from bookings of `cents`: fixed rhythm,
/// latest amount, no purpose text.
fn rule(cadence: Cadence, cents: &[i64]) -> SeriesRule {
    let (min_cents, max_cents) = SeriesRule::range(cents).unwrap();
    SeriesRule { cadence, auto: false, min_cents, max_cents, purpose: None, amount: RuleAmount::Latest }
}

/// A phone bill that differs every month (amounts made up), the first one a small remainder after
/// a bonus, on the 6th or 7th.
fn phone_bills() -> Vec<Transaction> {
    let bill = |id, m, day, cents, text: &str| {
        let mut t = with_mandate(id, d(2026, m, day), cents, "Telefon AG");
        t.data.remittance = Some(format!("Festnetz Vertragskonto 4711 Rechnung {day:02}.{m:02}.2026 {text}"));
        t
    };
    vec![
        bill(1, 7, 6, -402, "Restbetrag"),
        bill(2, 8, 6, -4_410, ""),
        bill(3, 9, 7, -5_290, ""),
        bill(4, 10, 6, -4_960, ""),
        bill(5, 11, 7, -5_600, ""),
    ]
}

#[test]
fn varying_bills_are_no_series_until_the_user_makes_them_one() {
    let mut txs = phone_bills();
    assert_eq!(run(&txs, d(2026, 11, 10)), [], "amounts vary too much for a fixed series");
    let key = key_for(&txs[1], false).unwrap().with_part(5_065);
    let mut own = rule(Cadence::Yearly, &[4_410, 5_290, 4_960, 5_600]);
    own.auto = true;
    own.amount = RuleAmount::Mean;
    let options = DetectOptions { rules: HashMap::from([(key.clone(), own)]), ..DetectOptions::default() };
    // A later bill joins as it arrives; a small remainder and a device bought on the contract do not.
    txs.push(with_mandate(6, d(2026, 12, 7), -5_120, "Telefon AG"));
    txs.push(with_mandate(7, d(2026, 12, 15), -19_999, "Telefon AG"));
    let s = only(detect(&txs, &options, d(2026, 12, 20)));
    assert_eq!((s.key, s.members), (key, ids(2..=6)));
    // "Auto" fits the rhythm of the bookings, not the stored one; the amount is their mean.
    assert_eq!(s.cadence, Cadence::Monthly);
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-5_076) });
    assert!(!s.ended);
}

#[test]
fn purpose_text_and_amount_decide_membership() {
    let mut txs = phone_bills();
    // Another contract of the same provider costs about the same.
    let mut mobile = with_mandate(8, d(2026, 11, 7), -4_990, "Telefon AG");
    mobile.data.remittance = Some("Mobilfunk Vertragskonto 9988 Rechnung".into());
    txs.push(mobile);
    let key = key_for(&txs[1], false).unwrap().with_part(5_065);
    let mut own = rule(Cadence::Monthly, &[4_410, 5_290, 4_960, 5_600]);
    own.purpose = Some("festnetz  VERTRAGSKONTO 4711".into());
    let options = DetectOptions { rules: HashMap::from([(key.clone(), own.clone())]), ..DetectOptions::default() };
    let series = detect(&txs, &options, d(2026, 11, 10));
    let s = series.iter().find(|s| s.key == key).unwrap();
    assert_eq!(s.members, ids(2..=5), "the mobile contract is not part of it");
    // Without the purpose text the amount range alone decides.
    own.purpose = None;
    let options = DetectOptions { rules: HashMap::from([(key.clone(), own)]), ..DetectOptions::default() };
    let s = only(detect(&txs, &options, d(2026, 11, 10)));
    assert_eq!(s.members.len(), 5);
}

#[test]
fn auto_rhythm_falls_back_to_the_stored_one() {
    let txs = vec![with_mandate(1, d(2026, 3, 15), -12_000, "Versicherung")];
    let key = key_for(&txs[0], false).unwrap().with_part(12_000);
    let mut own = rule(Cadence::Yearly, &[12_000]);
    own.auto = true;
    let options = DetectOptions { rules: HashMap::from([(key, own)]), ..DetectOptions::default() };
    assert_eq!(only(detect(&txs, &options, d(2026, 12, 1))).cadence, Cadence::Yearly, "one booking has no rhythm");
}

#[test]
fn price_change_among_other_bookings_stays_one_series() {
    // 9.99 € for three months, then 12.99 €, plus one unrelated purchase in between.
    let mut txs: Vec<Transaction> =
        [(3, 31, -999), (4, 30, -999), (6, 1, -999), (6, 30, -1_299), (7, 30, -1_299), (9, 1, -1_299)]
            .iter()
            .zip(1..)
            .map(|(&(m, day, c), id)| paypal(id, d(2026, m, day), c, "Streaming"))
            .collect();
    txs.push(paypal(20, d(2026, 5, 12), -1_150, "Streaming"));
    let s = only(run(&txs, d(2026, 9, 10)));
    assert_eq!((s.key.part, s.members.len()), (None, 6));
    assert_eq!(s.kind, SeriesKind::Fixed { amount: Money::from_cents(-1_299) });
}

#[test]
fn purchases_of_about_the_same_amount_are_no_part() {
    // Every purchase on the 12th, three of them within 5 % but none twice to the cent.
    let buys = [(1, -4_210), (2, -9_800), (3, -4_350), (5, -4_299), (6, -11_500), (8, -2_400)];
    let txs: Vec<Transaction> =
        buys.iter().zip(1..).map(|(&(m, c), id)| paypal(id, d(2026, m, 12), c, "Shop")).collect();
    assert_eq!(run(&txs, d(2026, 8, 20)), []);
}
