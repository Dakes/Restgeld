//! Income, and one rent, over long and varied histories (recurrence-detection: Long histories,
//! Occasional deviations). Every history is invented: a small fixed random generator varies days
//! and amounts, so each test sees the same data on every run. None of them copies a real account.

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};

use super::*;
use crate::{AccountId, Money, Transaction, TransactionData, TransactionId};

/// A tiny deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A whole number in `lo..=hi`.
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + i64::try_from(self.next() % u64::try_from(hi - lo + 1).unwrap()).unwrap()
    }
}

/// Bookings of one invented history, numbered in the order they are added.
#[derive(Default)]
struct History(Vec<Transaction>);

impl History {
    fn credit(&mut self, date: NaiveDate, cents: i64, iban: &str) {
        self.book(date, cents, "Arbeitgeber", iban);
    }

    /// A debit of `cents` (given as a magnitude) to a landlord.
    fn debit(&mut self, date: NaiveDate, cents: i64, iban: &str) {
        self.book(date, -cents, "Hausverwaltung", iban);
    }

    fn book(&mut self, date: NaiveDate, cents: i64, name: &str, iban: &str) {
        let id = TransactionId(i64::try_from(self.0.len()).unwrap() + 1);
        self.0.push(Transaction {
            id,
            account_id: AccountId(1),
            data: TransactionData {
                booking_date: date,
                amount: Money::from_cents(cents),
                currency: "EUR".into(),
                counterparty_name: Some(name.into()),
                counterparty_iban: Some(iban.into()),
                ..TransactionData::default()
            },
            transfer_peer: None,
            is_transfer: false,
        });
    }

    fn detect(&self, data_date: NaiveDate) -> Vec<DetectedSeries> {
        let mut txs = self.0.clone();
        txs.sort_by_key(|t| (t.data.booking_date, t.id));
        detect(&txs, &DetectOptions::default(), data_date)
    }
}

const EMPLOYER: &str = "DE44500105175407324931";
const OTHER_EMPLOYER: &str = "DE02120300000000202051";
const LANDLORD: &str = "DE00120300001234567890";

/// The `i`-th month after `start`, on `day` (the month's last day when it has fewer).
fn month_day(start: NaiveDate, i: u32, day: u32) -> NaiveDate {
    let first = start.with_day(1).unwrap() + Months::new(i);
    let last = (first + Months::new(1) - Days::new(1)).day();
    first.with_day(day.min(last)).unwrap()
}

/// A bank day: Saturday and Sunday move back to Friday, as employers pay.
fn bank_day(date: NaiveDate) -> NaiveDate {
    match date.weekday() {
        Weekday::Sat => date - Days::new(1),
        Weekday::Sun => date - Days::new(2),
        _ => date,
    }
}

/// The last bank day of the `i`-th month after `start`.
fn last_bank_day(start: NaiveDate, i: u32) -> NaiveDate {
    bank_day(month_day(start, i, 31))
}

/// `cents` raised by `percent_hundredths` / 10 000.
fn raised(cents: i64, ten_thousandths: i64) -> i64 {
    cents * (10_000 + ten_thousandths) / 10_000
}

/// The counting series of `iban`'s bookings of `sign` that have not ended.
fn current<'a>(found: &'a [DetectedSeries], sign: Sign, iban: &str) -> Vec<&'a DetectedSeries> {
    found
        .iter()
        .filter(|s| {
            s.key.sign == sign
                && matches!(&s.key.party, Party::Iban { iban: i, .. } if i == iban)
                && !s.ended
                && s.counts(UserDecision::None, DetectionMode::Automatic, 0)
        })
        .collect()
}

fn current_income<'a>(found: &'a [DetectedSeries], iban: &str) -> Vec<&'a DetectedSeries> {
    current(found, Sign::Credit, iban)
}

/// What the forecast takes per occurrence, as a magnitude: the fixed amount, or a group's
/// average.
fn expected(series: &DetectedSeries) -> i64 {
    match series.kind {
        SeriesKind::Fixed { amount } => amount.cents().abs(),
        SeriesKind::Group { average, .. } => average.cents().abs(),
    }
}

/// Exactly one current, counting series of `iban`'s bookings of `sign`, with this cadence,
/// expecting `level` (a magnitude) within `percent`.
fn assert_current(found: &[DetectedSeries], sign: Sign, iban: &str, cadence: Cadence, level: i64, percent: i64) {
    let current = current(found, sign, iban);
    assert_eq!(current.len(), 1, "one current series expected, found {found:#?}");
    let series = current[0];
    assert_eq!(series.cadence, cadence, "{series:#?}");
    let amount = expected(series);
    assert!((amount - level).abs() * 100 <= level * percent, "expects {amount}, the level is {level}: {series:#?}");
}

fn assert_income(found: &[DetectedSeries], iban: &str, cadence: Cadence, level: i64, percent: i64) {
    assert_current(found, Sign::Credit, iban, cadence, level, percent);
}

// 1. Ten years at the end of the month, a raise of 1.5 to 4 % every January.
#[test]
fn ten_years_with_a_raise_every_january() {
    let mut rng = Rng::new(1);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2016, 1, 1).unwrap();
    let mut pay = 280_000;
    for i in 0..120 {
        if i > 0 && i % 12 == 0 {
            pay = raised(pay, rng.range(150, 400));
        }
        h.credit(last_bank_day(start, i), pay, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2026, 1, 10).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, pay, 5);
}

// 2. Ten years on the 15th (±2 days), a 13th salary every November, holiday pay of half a
// salary every June, 5 % more every second year.
#[test]
fn ten_years_with_thirteenth_salary_and_holiday_pay() {
    let mut rng = Rng::new(2);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2015, 7, 1).unwrap();
    let mut pay = 310_000;
    for i in 0..120 {
        if i > 0 && i % 24 == 0 {
            pay = raised(pay, 500);
        }
        let date = bank_day(month_day(start, i, u32::try_from(rng.range(13, 17)).unwrap()));
        let extra = match date.month() {
            11 => pay,
            6 => pay / 2,
            _ => 0,
        };
        h.credit(date, pay + extra, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 7, 1).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, pay, 5);
}

// recurrence-detection: Long histories / Two raises with amounts that differ by cents
// 3. Two and a half years: a level of 2 650 with small differences of a few euros, a bonus, a
// raise of 13 % with differences again, a second bonus, then 2.5 % more after one arrears month;
// small refunds in between. No level holds for 3/4 of the whole history, and no amount recurs
// to the cent often enough to be a part of its own.
#[test]
fn salary_with_two_raises_and_cents_that_differ() {
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2022, 6, 1).unwrap();
    let pay: [i64; 30] = [
        265_000, 266_420, 264_310, 265_000, 360_000, 265_870, 264_310, 266_420, 265_000, 300_000, 298_640, 300_000,
        302_210, 298_640, 300_000, 302_210, 300_000, 410_000, 298_640, 302_210, 300_000, 302_210, 298_640, 300_000,
        302_210, 316_000, 307_500, 307_500, 307_500, 307_500,
    ];
    for (i, &cents) in (0u32..).zip(&pay) {
        h.credit(bank_day(month_day(start, i, 27)), cents, EMPLOYER);
    }
    for (month, day, cents) in [(4, 12, 4_500), (11, 3, 1_240), (19, 20, 15_000), (27, 5, 3_190)] {
        h.credit(month_day(start, month, day), cents, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2024, 12, 10).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, 307_500, 5);
}

// 4. Paid on the 1st for five years, then on the 28th for three; one raise.
#[test]
fn payday_moves_from_the_first_to_the_28th() {
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2017, 1, 1).unwrap();
    for i in 0..60 {
        h.credit(bank_day(month_day(start, i, 1)), 250_000, EMPLOYER);
    }
    for i in 60..96 {
        h.credit(bank_day(month_day(start, i, 28)), 265_000, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 5).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, 265_000, 5);
}

// 5. Four years of salary, seven months without, then the same employer again with 15 % more
// for two and a half years.
#[test]
fn a_gap_of_seven_months_years_ago() {
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2018, 3, 1).unwrap();
    for i in 0..48 {
        h.credit(last_bank_day(start, i), 220_000, EMPLOYER);
    }
    for i in 55..85 {
        h.credit(last_bank_day(start, i), 253_000, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 4, 10).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, 253_000, 5);
}

// 6. Seven years at one employer, then three at another with 30 % more: the new one counts,
// the old one has ended.
#[test]
fn a_new_employer_after_seven_years() {
    let mut rng = Rng::new(6);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2015, 1, 1).unwrap();
    let mut pay = 240_000;
    for i in 0..84 {
        if i > 0 && i % 12 == 0 {
            pay = raised(pay, rng.range(100, 300));
        }
        h.credit(last_bank_day(start, i), pay, EMPLOYER);
    }
    let new = raised(pay, 3_000);
    for i in 84..120 {
        h.credit(bank_day(month_day(start, i, 25)), new, OTHER_EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 5).unwrap());
    assert_income(&found, OTHER_EMPLOYER, Cadence::Monthly, new, 5);
    assert!(current_income(&found, EMPLOYER).is_empty(), "the old employer has ended: {found:#?}");
}

// 7. A pension for ten years, paid on the last bank day, adjusted by 3 to 5 % every July, and
// one small back payment.
#[test]
fn pension_adjusted_every_july() {
    let mut rng = Rng::new(7);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2015, 1, 1).unwrap();
    let mut pension = 142_000;
    for i in 0..120 {
        if i % 12 == 6 {
            pension = raised(pension, rng.range(300, 500));
        }
        h.credit(last_bank_day(start, i), pension, EMPLOYER);
        if i == 80 {
            h.credit(month_day(start, i, 12), 4_380, EMPLOYER);
        }
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 8).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, pension, 5);
}

// 8. Three years in which the employer twice skips a month and pays it with the next one, and
// once pays arrears of half a salary.
#[test]
fn skipped_months_paid_with_the_next() {
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2022, 1, 1).unwrap();
    for i in 0..36 {
        let date = bank_day(month_day(start, i, 27));
        match i {
            9 | 22 => {}
            10 | 23 => h.credit(date, 2 * 300_000, EMPLOYER),
            30 => h.credit(date, 450_000, EMPLOYER),
            _ => h.credit(date, 300_000, EMPLOYER),
        }
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 5).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, 300_000, 5);
}

// 9. Paid every second Friday for three years, 4 % more after a year and a half.
#[test]
fn paid_every_second_friday() {
    let mut h = History::default();
    let first = NaiveDate::from_ymd_opt(2022, 1, 7).unwrap();
    let mut last = first;
    for i in 0..78u64 {
        last = first + Days::new(14 * i);
        h.credit(last, if i < 39 { 140_000 } else { 145_600 }, EMPLOYER);
    }
    let found = h.detect(last + Days::new(5));
    assert_income(&found, EMPLOYER, Cadence::Biweekly, 145_600, 5);
}

// 10. Full time for four years, then part time at 60 % for two.
#[test]
fn part_time_after_four_years() {
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2019, 1, 1).unwrap();
    for i in 0..72 {
        let pay = if i < 48 { 350_000 } else { 210_000 };
        h.credit(last_bank_day(start, i), pay, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 8).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, 210_000, 5);
}

// 11. Four years of salary on the 1st with up to three small refunds of travel costs a month
// from the same employer, on any day.
#[test]
fn many_small_refunds_from_the_employer() {
    let mut rng = Rng::new(11);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2021, 1, 1).unwrap();
    for i in 0..48 {
        h.credit(bank_day(month_day(start, i, 1)), 295_000, EMPLOYER);
        for _ in 0..rng.range(0, 3) {
            let day = u32::try_from(rng.range(3, 28)).unwrap();
            h.credit(month_day(start, i, day), rng.range(1_200, 9_800), EMPLOYER);
        }
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 6).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, 295_000, 5);
}

// recurrence-detection: Long histories / New payday after a gap
// 12. A long history against short ones: twelve years at one employer on the 25th, the last
// three on the 10th and 4 % more after a gap of four months. Only the recent months are a
// series, and that one counts.
#[test]
fn twelve_years_with_a_new_payday_after_a_gap() {
    let mut rng = Rng::new(12);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2013, 1, 1).unwrap();
    let mut pay = 205_000;
    for i in 0..105 {
        if i > 0 && i % 12 == 0 {
            pay = raised(pay, rng.range(0, 600));
        }
        h.credit(bank_day(month_day(start, i, 25)), pay, EMPLOYER);
    }
    let new = raised(pay, 400);
    for i in 109..144 {
        h.credit(bank_day(month_day(start, i, 10)), new + rng.range(-300, 300), EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2024, 12, 20).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, new, 5);
}

// recurrence-detection: Long histories / Whole history is a series
// 15. A history that is a series as a whole stays one with all its occurrences: the last
// months are judged alone only when it is none.
#[test]
fn whole_history_series_keeps_all_occurrences() {
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2022, 1, 1).unwrap();
    for i in 0..36 {
        h.credit(last_bank_day(start, i), 131_500, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 8).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, 131_500, 0);
    assert_eq!(current_income(&found, EMPLOYER)[0].members.len(), 36);
}

// recurrence-detection: Long histories / Old level to the cent
// 16. Like history 3, but the first level is exactly 2 650 every month and the later levels
// differ by a few euros. The old level recurs on its own to the cent; it has ended and must not
// hide the current salary.
#[test]
fn first_level_to_the_cent_then_amounts_that_differ() {
    let mut rng = Rng::new(16);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2022, 6, 1).unwrap();
    let mut pay = 0;
    for i in 0..30 {
        pay = match i {
            4 => 360_000,
            17 => 410_000,
            25 => 316_000,
            0..9 => 265_000,
            9..25 => 300_000 + rng.range(-2_500, 2_500),
            _ => 307_500 + rng.range(-2_500, 2_500),
        };
        h.credit(bank_day(month_day(start, i, 27)), pay, EMPLOYER);
    }
    for (month, day, cents) in [(4, 12, 4_500), (11, 3, 1_240), (19, 20, 15_000), (27, 5, 3_190)] {
        h.credit(month_day(start, month, day), cents, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2024, 12, 10).unwrap());
    assert_income(&found, EMPLOYER, Cadence::Monthly, pay, 5);
}

// recurrence-detection: Long histories / Rent to the cent, then varying
// 17. The same for a debit: rent of exactly 750 for a year and a half, then a new management
// adds a metered heating share (812 ± 6), a year later 5 % more; one back payment of utilities.
// The current rent must be in the forecast, not only the ended fixed one.
#[test]
fn rent_to_the_cent_then_varying() {
    let mut rng = Rng::new(17);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2021, 1, 1).unwrap();
    let mut rent = 0;
    for i in 0..48 {
        rent = match i {
            0..18 => 75_000,
            18..36 => 81_200 + rng.range(-600, 600),
            _ => raised(81_200, 500) + rng.range(-600, 600),
        };
        h.debit(month_day(start, i, u32::try_from(rng.range(1, 3)).unwrap()), rent, LANDLORD);
    }
    h.debit(month_day(start, 27, 15), 26_380, LANDLORD);
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 5).unwrap());
    assert_current(&found, Sign::Debit, LANDLORD, Cadence::Monthly, rent, 5);
}

// 13. Against: a freelancer's client pays invoices of any size at any time, none to four a
// quarter. Nothing of it is a counting income.
#[test]
fn freelance_invoices_are_no_income_series() {
    let mut rng = Rng::new(13);
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    for quarter in 0..20u32 {
        for _ in 0..rng.range(0, 4) {
            let date = month_day(start, quarter * 3 + u32::try_from(rng.range(0, 2)).unwrap(), 1)
                + Days::new(u64::try_from(rng.range(0, 27)).unwrap());
            h.credit(date, rng.range(40_000, 900_000), EMPLOYER);
        }
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2025, 1, 10).unwrap());
    assert!(current_income(&found, EMPLOYER).is_empty(), "{found:#?}");
}

// 14. Against: ten years of salary that stopped six months ago. It does not count any more.
#[test]
fn salary_that_stopped_half_a_year_ago() {
    let mut h = History::default();
    let start = NaiveDate::from_ymd_opt(2014, 7, 1).unwrap();
    for i in 0..114 {
        h.credit(last_bank_day(start, i), 260_000 + i64::from(i / 12) * 5_000, EMPLOYER);
    }
    let found = h.detect(NaiveDate::from_ymd_opt(2024, 7, 10).unwrap());
    assert!(current_income(&found, EMPLOYER).is_empty(), "{found:#?}");
}
