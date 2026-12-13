//! One test per balance-forecast scenario, plus engine details.

use std::time::{Duration, Instant};

use super::*;
use crate::forecast::planned::{Cadence, PlannedStatus, is_overdue};

const CHECKING: AccountId = AccountId(1);
const CARD: AccountId = AccountId(2);

const E: Scenario = Scenario::Expected;
const C: Scenario = Scenario::Cautious;
const O: Scenario = Scenario::Optimistic;

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn today() -> NaiveDate {
    d(2026, 12, 10)
}

fn checking(euros: i64, data_date: NaiveDate) -> ForecastAccount {
    ForecastAccount {
        id: CHECKING,
        name: "Girokonto".into(),
        kind: AccountKind::Checking,
        start_balance: Money::euros(euros),
        data_date,
        settlement_account: None,
        settlement_day: DEFAULT_SETTLEMENT_DAY,
        unseen_settlements: vec![],
    }
}

fn card(euros: i64, data_date: NaiveDate, settled_from: Option<AccountId>) -> ForecastAccount {
    ForecastAccount {
        id: CARD,
        name: "Kreditkarte".into(),
        kind: AccountKind::CreditCard,
        start_balance: Money::euros(euros),
        data_date,
        settlement_account: settled_from,
        settlement_day: DEFAULT_SETTLEMENT_DAY,
        unseen_settlements: vec![],
    }
}

fn planned(id: i64, name: &str, account: AccountId, kind: PlannedKind) -> PlannedEntry {
    PlannedEntry {
        id: PlannedId(id),
        name: name.into(),
        note: String::new(),
        account,
        kind,
        status: PlannedStatus::Open,
        matched_tx: None,
    }
}

fn once(id: i64, account: AccountId, euros: i64, date: NaiveDate) -> PlannedEntry {
    planned(id, &format!("Einmalig {id}"), account, PlannedKind::Once { amount: Money::euros(euros), date })
}

fn run(input: &ForecastInput) -> Forecast {
    forecast(input, &ForecastSettings::default(), today())
}

fn input(accounts: Vec<ForecastAccount>, planned: Vec<PlannedEntry>) -> ForecastInput {
    ForecastInput { accounts, planned, ..ForecastInput::default() }
}

fn at(f: &Forecast, date: NaiveDate) -> &DayPoint {
    f.day(date).unwrap_or_else(|| panic!("{date} not in the forecast"))
}

fn account_step(f: &Forecast, acc: usize, s: Scenario, date: NaiveDate) -> Money {
    at(f, date).per_account[acc][s.index()] - at(f, date.pred_opt().unwrap()).per_account[acc][s.index()]
}

/// Every day on which the total of scenario `s` changes, with the change.
fn total_steps(f: &Forecast, s: Scenario) -> Vec<(NaiveDate, Money)> {
    f.days
        .windows(2)
        .map(|w| (w[1].date, w[1].total[s.index()] - w[0].total[s.index()]))
        .filter(|&(_, step)| step != Money::ZERO)
        .collect()
}

fn assert_totals_are_sums(f: &Forecast) {
    for day in &f.days {
        for s in Scenario::ALL {
            let sum: Money = day.per_account.iter().map(|p| p[s.index()]).sum();
            assert_eq!(sum, day.total[s.index()], "{}", day.date);
        }
    }
}

// Forecast start / Default horizon
#[test]
fn default_horizon_ends_with_the_month_twelve_months_ahead() {
    assert_eq!(horizon_end(today(), Horizon::default()), d(2027, 12, 31));
    let f = run(&input(vec![checking(1000, d(2026, 12, 9))], vec![]));
    assert_eq!(f.horizon_end, d(2027, 12, 31));
    assert_eq!(f.days.first().unwrap().date, d(2026, 12, 9));
    assert_eq!(f.days.last().unwrap().date, d(2027, 12, 31));
    assert_eq!(f.days.len(), 388);
}

// Forecast settings / Horizon 24
#[test]
fn horizon_24_extends_to_the_end_of_the_month_24_months_ahead() {
    let settings = ForecastSettings { horizon: Horizon::TwentyFour, ..ForecastSettings::default() };
    let f = forecast(&input(vec![checking(1000, d(2026, 12, 9))], vec![]), &settings, today());
    assert_eq!(f.days.last().unwrap().date, d(2028, 12, 31));
    assert_eq!(horizon_end(today(), Horizon::Six), d(2027, 6, 30));
    assert_eq!(horizon_end(d(2027, 1, 31), Horizon::Six), d(2027, 7, 31));
    assert_eq!(Horizon::from_months(24), Some(Horizon::TwentyFour));
    assert_eq!(Horizon::from_months(18), None);
}

// Forecast start / File without balance
#[test]
fn file_without_balance_moves_the_start() {
    let bookings = [(d(2026, 12, 5), Money::euros(-200)), (d(2026, 11, 30), Money::euros(-50))];
    let (data_date, start) = start_point(Money::euros(1000), d(2026, 11, 30), &bookings);
    assert_eq!((data_date, start), (d(2026, 12, 5), Money::euros(800)));
    assert_eq!(start_point(Money::euros(1000), d(2026, 11, 30), &[]), (d(2026, 11, 30), Money::euros(1000)));

    let mut account = checking(0, data_date);
    account.start_balance = start;
    let f = run(&input(vec![account], vec![]));
    assert_eq!(f.days[0].date, d(2026, 12, 5));
    assert_eq!(f.days[0].total, [Money::euros(800); 3]);
}

// Forecast inputs / Booked salary is not counted twice
#[test]
fn booked_salary_is_not_counted_twice() {
    // The December salary is part of the start balance; the series passes its next occurrences.
    let salary = RecurringInput {
        name: "Gehalt".into(),
        account: CHECKING,
        occurrences: vec![d(2027, 1, 28), d(2027, 2, 26)],
        amounts: ScenarioAmounts::fixed(Money::euros(2500)),
    };
    let f = run(&ForecastInput { recurring: vec![salary], ..input(vec![checking(3000, d(2026, 12, 9))], vec![]) });
    for s in Scenario::ALL {
        assert_eq!(
            total_steps(&f, s),
            vec![(d(2027, 1, 28), Money::euros(2500)), (d(2027, 2, 26), Money::euros(2500))]
        );
    }
    assert_eq!(at(&f, d(2026, 12, 31)).total, [Money::euros(3000); 3]);
}

#[test]
fn pending_occurrence_books_the_day_after_the_data_date() {
    let rent = RecurringInput {
        name: "Miete".into(),
        account: CHECKING,
        occurrences: vec![d(2026, 12, 1), d(2027, 1, 1)],
        amounts: ScenarioAmounts::fixed(Money::euros(-900)),
    };
    let f = run(&ForecastInput { recurring: vec![rent], ..input(vec![checking(3000, d(2026, 12, 9))], vec![]) });
    assert_eq!(total_steps(&f, E), vec![(d(2026, 12, 10), Money::euros(-900)), (d(2027, 1, 1), Money::euros(-900))]);
    let late: Vec<_> = f.next_events.iter().map(|e| (e.date, e.late)).collect();
    assert_eq!(late, vec![(d(2026, 12, 10), true), (d(2027, 1, 1), false)]);
}

#[test]
fn groups_use_their_scenario_amounts() {
    let food = RecurringInput {
        name: "Supermarkt".into(),
        account: CHECKING,
        occurrences: vec![d(2027, 1, 15)],
        amounts: ScenarioAmounts {
            expected: Money::euros(-300),
            cautious: Money::euros(-380),
            optimistic: Money::euros(-250),
        },
    };
    let f = run(&ForecastInput { recurring: vec![food], ..input(vec![checking(3000, d(2026, 12, 9))], vec![]) });
    assert_eq!(total_steps(&f, E), vec![(d(2027, 1, 15), Money::euros(-300))]);
    assert_eq!(total_steps(&f, C), vec![(d(2027, 1, 15), Money::euros(-380))]);
    assert_eq!(total_steps(&f, O), vec![(d(2027, 1, 15), Money::euros(-250))]);
}

// Scenarios / Range in the scenarios
#[test]
fn expense_range_in_the_scenarios() {
    let back_payment = planned(
        1,
        "Stromnachzahlung",
        CHECKING,
        PlannedKind::Range {
            min: Money::euros(-200),
            max: Money::euros(-600),
            from: d(2027, 3, 1),
            to: d(2027, 5, 31),
        },
    );
    let f = run(&input(vec![checking(3000, d(2026, 12, 9))], vec![back_payment]));
    assert_eq!(total_steps(&f, C), vec![(d(2027, 3, 1), Money::euros(-600))]);
    assert_eq!(total_steps(&f, E), vec![(d(2027, 4, 15), Money::euros(-400))]);
    assert_eq!(total_steps(&f, O), vec![(d(2027, 5, 31), Money::euros(-200))]);
}

// Scenarios / Income range
#[test]
fn income_range_in_the_scenarios() {
    let bonus = planned(
        1,
        "Bonus",
        CHECKING,
        PlannedKind::Range { min: Money::ZERO, max: Money::euros(900), from: d(2027, 6, 1), to: d(2027, 9, 30) },
    );
    let f = run(&input(vec![checking(3000, d(2026, 12, 9))], vec![bonus]));
    // Cautious books 0 on 30 Sep: no step at all.
    assert_eq!(total_steps(&f, C), vec![]);
    assert_eq!(f.end[C.index()], Money::euros(3000));
    assert_eq!(total_steps(&f, O), vec![(d(2027, 6, 1), Money::euros(900))]);
    assert_eq!(total_steps(&f, E), vec![(d(2027, 7, 31), Money::euros(450))]);
}

// Unassigned spending estimate / Bookshop and train tickets
#[test]
fn unassigned_estimate_uses_the_median_month() {
    let sums: Vec<Money> = [180, 240, 200, 310, 190, 220].map(|e| Money::euros(-e)).to_vec();
    let baseline = unassigned_baseline(&sums, &[(CHECKING, Money::euros(-1340))]);
    assert_eq!(
        baseline.per_month,
        ScenarioAmounts { expected: Money::euros(-210), cautious: Money::euros(-240), optimistic: Money::euros(-190) }
    );
    // Positive sums give the same result; an odd count takes the middle month.
    assert_eq!(
        unassigned_baseline(&[Money::euros(180), Money::euros(240), Money::euros(200)], &[]).per_month.expected,
        Money::euros(-200)
    );
    assert_eq!(unassigned_baseline(&[], &[]).per_month, ScenarioAmounts::default());

    let f = run(&ForecastInput { unassigned: Some(baseline), ..input(vec![checking(5000, d(2026, 12, 31))], vec![]) });
    let month = |f: &Forecast, s: Scenario, from: NaiveDate, to: NaiveDate| {
        at(f, to).total[s.index()] - at(f, from.pred_opt().unwrap()).total[s.index()]
    };
    assert_eq!(month(&f, E, d(2027, 1, 1), d(2027, 1, 31)), Money::euros(-210));
    assert_eq!(month(&f, E, d(2027, 2, 1), d(2027, 2, 28)), Money::euros(-210));
    assert_eq!(month(&f, C, d(2027, 1, 1), d(2027, 1, 31)), Money::euros(-240));
    assert_eq!(month(&f, O, d(2027, 1, 1), d(2027, 1, 31)), Money::euros(-190));
    // Spread over the days: 210 € / 31 days is 6.77 € or 6.78 € a day.
    let steps = total_steps(&f, E);
    assert!(
        steps
            .iter()
            .filter(|(date, _)| date.month() == 1)
            .all(|&(_, s)| s == Money::from_cents(-677) || s == Money::from_cents(-678))
    );
    assert_eq!(steps.len(), 365);
}

// Unassigned spending per account / Most spending on the card
#[test]
fn unassigned_estimate_is_split_by_account_share() {
    let sums = [Money::euros(-210); 6];
    let baseline = unassigned_baseline(&sums, &[(CARD, Money::euros(-882)), (CHECKING, Money::euros(-378))]);
    let accounts = vec![checking(5000, d(2026, 12, 31)), card(0, d(2026, 12, 31), None)];
    let f = run(&ForecastInput { unassigned: Some(baseline), ..input(accounts, vec![]) });
    let jan = |acc: usize| at(&f, d(2027, 1, 31)).per_account[acc][0] - at(&f, d(2026, 12, 31)).per_account[acc][0];
    assert_eq!(jan(1), Money::euros(-147), "70 % on the card");
    assert_eq!(jan(0), Money::euros(-63), "30 % on the checking account");
    assert_totals_are_sums(&f);
}

#[test]
fn split_keeps_every_cent() {
    assert_eq!(split(-1000, &[(0, 1), (1, 1), (2, 1)]), vec![(0, -334), (1, -333), (2, -333)]);
    assert_eq!(split(-21000, &[(0, 7), (1, 3)]), vec![(0, -14700), (1, -6300)]);
    assert_eq!(split(5, &[]), vec![]);
    let monthly = -21000;
    assert_eq!((1..=31).map(|day| spread(monthly, day, 31)).sum::<i64>(), monthly);
}

// Total over accounts / Settlement day + Per-account forecast / Card sawtooth
#[test]
fn card_settlement_is_a_sawtooth_and_leaves_the_total_unchanged() {
    let accounts = vec![checking(3000, d(2026, 12, 9)), card(-742, d(2026, 12, 9), Some(CHECKING))];
    let spending = vec![once(1, CARD, -300, d(2027, 1, 10)), once(2, CARD, -400, d(2027, 1, 20))];
    let f = run(&input(accounts, spending));

    // The 2 Jan settlement of −742 €.
    assert_eq!(at(&f, d(2027, 1, 2)).per_account[1], [Money::ZERO; 3]);
    assert_eq!(account_step(&f, 0, E, d(2027, 1, 2)), Money::euros(-742));
    // Card spending accumulates to −700 € by 1 Feb and is settled on 2 Feb.
    assert_eq!(at(&f, d(2027, 2, 1)).per_account[1][0], Money::euros(-700));
    assert_eq!(at(&f, d(2027, 2, 2)).per_account[1][0], Money::ZERO);
    assert_eq!(account_step(&f, 0, E, d(2027, 2, 2)), Money::euros(-700));
    // No step in the total from either settlement: only the two card purchases move it.
    for s in Scenario::ALL {
        assert_eq!(
            total_steps(&f, s),
            vec![(d(2027, 1, 10), Money::euros(-300)), (d(2027, 1, 20), Money::euros(-400))]
        );
    }
    assert_totals_are_sums(&f);

    let settlement = f.next_events.iter().find(|e| e.is_settlement()).expect("settlement listed");
    assert_eq!(
        (settlement.date, settlement.account, settlement.amount, settlement.kind),
        (d(2027, 1, 2), CHECKING, Money::euros(-742), EventKind::Settlement { card: CARD })
    );
}

#[test]
fn settlement_already_in_the_checking_data_only_empties_the_card() {
    // The checking account's data (to 5 Dec) already contains the 2 Dec settlement the card data (to 30 Nov) misses.
    let accounts = vec![checking(3000, d(2026, 12, 5)), card(-500, d(2026, 11, 30), Some(CHECKING))];
    let f = run(&input(accounts, vec![]));
    assert_eq!(at(&f, d(2026, 12, 2)).per_account[1], [Money::ZERO; 3]);
    assert_eq!(at(&f, d(2026, 12, 2)).per_account[0], [Money::euros(3000); 3]);
    assert_eq!(f.end, [Money::euros(3000); 3]);
}

#[test]
fn settlement_the_card_already_shows_is_debited_on_the_older_checking_data() {
    // The card data (to 5 Dec) holds the 2 Dec settlement of 500 €; the checking data ends 30 Nov.
    let mut c = card(-100, d(2026, 12, 5), Some(CHECKING));
    c.unseen_settlements = vec![(d(2026, 12, 2), Money::euros(500))];
    let f = run(&input(vec![checking(3000, d(2026, 11, 30)), c], vec![]));
    assert_eq!(account_step(&f, 0, E, d(2026, 12, 2)), Money::euros(-500));
    assert_eq!(at(&f, d(2026, 12, 5)).total, [Money::euros(2400); 3], "3000 − 500 − 100");
}

#[test]
fn settlement_day_is_clamped_to_the_month() {
    let mut c = card(-100, d(2026, 12, 9), Some(CHECKING));
    c.settlement_day = 31;
    let f = run(&input(vec![checking(3000, d(2026, 12, 9)), c], vec![once(1, CARD, -50, d(2027, 2, 10))]));
    assert_eq!(account_step(&f, 0, E, d(2026, 12, 31)), Money::euros(-100));
    assert_eq!(account_step(&f, 0, E, d(2027, 2, 28)), Money::euros(-50));
}

// Free to spend / Example; Recalculation / Change buffer
#[test]
fn free_to_spend_example_and_buffer_change() {
    let entries = vec![once(1, CHECKING, -1641, d(2027, 1, 27)), once(2, CHECKING, 2000, d(2027, 3, 1))];
    let data = input(vec![checking(5000, d(2026, 12, 9))], entries);
    let f = run(&data);
    assert_eq!(f.lowest, (d(2027, 1, 27), Money::euros(3359)));
    assert_eq!(f.free_to_spend, Money::euros(2350));
    assert_eq!(f.tight, None);

    let started = Instant::now();
    let settings = ForecastSettings { buffer: Money::euros(1500), ..ForecastSettings::default() };
    let g = forecast(&data, &settings, today());
    assert!(started.elapsed() < Duration::from_millis(300));
    assert_eq!(f.free_to_spend - g.free_to_spend, Money::euros(500));
}

// currency: Fixed amounts in currency units / Rounding in yen
#[test]
fn free_to_spend_rounds_to_ten_units_of_the_currency() {
    let mut account = checking(0, d(2026, 12, 9));
    account.start_balance = Money::from_cents(123_456); // yen: no decimals
    let yen = ForecastSettings {
        buffer: Money::from_cents(1_000),
        rounding: Money::from_cents(10),
        ..ForecastSettings::default()
    };
    let f = forecast(&input(vec![account], vec![]), &yen, today());
    assert_eq!(f.free_to_spend, Money::from_cents(122_450));
}

// Free to spend / Already tight; Tight warning / Shortfall
#[test]
fn already_tight_gives_zero_and_names_the_shortfall() {
    let f = run(&input(vec![checking(2000, d(2026, 12, 9))], vec![once(1, CHECKING, -1400, d(2027, 3, 2))]));
    assert_eq!(f.lowest, (d(2027, 3, 2), Money::euros(600)));
    assert_eq!(f.free_to_spend, Money::ZERO);
    assert_eq!(f.tight, Some((d(2027, 3, 2), Money::euros(400))));
}

#[test]
fn free_to_spend_uses_the_cautious_edge() {
    let range = planned(
        1,
        "Reparatur",
        CHECKING,
        PlannedKind::Range {
            min: Money::euros(-100),
            max: Money::euros(-1000),
            from: d(2027, 2, 1),
            to: d(2027, 2, 28),
        },
    );
    let f = run(&input(vec![checking(3005, d(2026, 12, 9))], vec![range]));
    assert_eq!(f.lowest, (d(2027, 2, 1), Money::euros(2005)));
    assert_eq!(f.free_to_spend, Money::euros(1000));
    assert_eq!(f.end, [Money::euros(2455), Money::euros(2005), Money::euros(2905)]);
}

// Design D3: days between the data date and today are history and do not count.
#[test]
fn days_before_today_do_not_count_for_the_minimum() {
    let f = run(&input(vec![checking(500, d(2026, 11, 20))], vec![once(1, CHECKING, 5000, d(2026, 12, 1))]));
    assert_eq!(f.lowest, (today(), Money::euros(5500)));
    assert_eq!(f.tight, None);
    assert_eq!(f.free_to_spend, Money::euros(4500));
}

// Stale data / Old import
#[test]
fn old_import_is_stale() {
    let f = run(&input(vec![checking(500, d(2026, 11, 20)), card(0, d(2026, 12, 9), Some(CHECKING))], vec![]));
    assert_eq!(f.oldest_data_date, d(2026, 11, 20));
    assert!(f.stale);
    assert!(!run(&input(vec![checking(500, d(2026, 12, 3))], vec![])).stale, "exactly 7 days");
    assert!(run(&input(vec![checking(500, d(2026, 12, 2))], vec![])).stale, "8 days");
}

// Entry kinds / Recurring entry
#[test]
fn recurring_entry_books_every_year_in_the_horizon() {
    let gifts = planned(
        1,
        "Weihnachtsgeschenke",
        CHECKING,
        PlannedKind::Recurring {
            amount: Money::euros(-300),
            cadence: Cadence::Yearly,
            first: d(2026, 12, 12),
            end: None,
        },
    );
    let f = run(&input(vec![checking(3000, d(2026, 12, 9))], vec![gifts]));
    for s in Scenario::ALL {
        assert_eq!(
            total_steps(&f, s),
            vec![(d(2026, 12, 12), Money::euros(-300)), (d(2027, 12, 12), Money::euros(-300))]
        );
    }
}

#[test]
fn recurring_entry_skips_past_occurrences_and_stops_at_its_end() {
    let gym = planned(
        1,
        "Fitness",
        CHECKING,
        PlannedKind::Recurring {
            amount: Money::euros(-30),
            cadence: Cadence::Monthly,
            first: d(2026, 10, 15),
            end: Some(d(2027, 2, 15)),
        },
    );
    let f = run(&input(vec![checking(3000, d(2026, 12, 9))], vec![gym]));
    let dates: Vec<_> = total_steps(&f, E).into_iter().map(|(date, _)| date).collect();
    assert_eq!(dates, vec![d(2026, 12, 15), d(2027, 1, 15), d(2027, 2, 15)]);
}

// Overdue entries / Missed back-payment
#[test]
fn overdue_entry_books_the_day_after_the_data_date() {
    let back_payment = planned(
        1,
        "Stromnachzahlung",
        CHECKING,
        PlannedKind::Range {
            min: Money::euros(-200),
            max: Money::euros(-600),
            from: d(2027, 3, 1),
            to: d(2027, 5, 31),
        },
    );
    assert!(is_overdue(&back_payment, d(2027, 6, 20)));
    let data = input(vec![checking(3000, d(2027, 6, 20))], vec![back_payment]);
    let f = forecast(&data, &ForecastSettings::default(), d(2027, 6, 21));
    assert_eq!(total_steps(&f, E), vec![(d(2027, 6, 21), Money::euros(-400))]);
    assert_eq!(total_steps(&f, C), vec![(d(2027, 6, 21), Money::euros(-600))]);
    assert_eq!(total_steps(&f, O), vec![(d(2027, 6, 21), Money::euros(-200))]);
    let event = &f.next_events[0];
    assert_eq!(
        (event.date, event.amount, event.late, event.kind),
        (d(2027, 6, 21), Money::euros(-400), true, EventKind::Planned(PlannedId(1)))
    );
}

// Match decision / Confirm; Mark done manually / Paid in cash
#[test]
fn done_entries_leave_the_forecast() {
    let mut holiday = once(1, CHECKING, -2000, d(2027, 7, 1));
    let data = input(vec![checking(3000, d(2026, 12, 9))], vec![holiday.clone()]);
    assert_eq!(run(&data).end[0], Money::euros(1000));
    holiday.status = PlannedStatus::Done;
    let f = run(&input(vec![checking(3000, d(2026, 12, 9))], vec![holiday]));
    assert_eq!(f.end, [Money::euros(3000); 3]);
}

#[test]
fn next_events_cover_thirty_days_sorted() {
    let accounts = vec![checking(3000, d(2026, 12, 9)), card(-100, d(2026, 12, 9), Some(CHECKING))];
    let series = RecurringInput {
        name: "Gehalt".into(),
        account: CHECKING,
        occurrences: vec![d(2026, 12, 28), d(2027, 1, 28)],
        amounts: ScenarioAmounts::fixed(Money::euros(2500)),
    };
    let data = ForecastInput {
        recurring: vec![series],
        unassigned: Some(unassigned_baseline(&[Money::euros(-300)], &[(CHECKING, Money::euros(-300))])),
        ..input(accounts, vec![once(7, CARD, -40, d(2026, 12, 20)), once(8, CHECKING, -10, d(2027, 1, 10))])
    };
    let f = run(&data);
    let listed: Vec<_> = f.next_events.iter().map(|e| (e.date, e.account, e.amount, e.kind)).collect();
    assert_eq!(
        listed,
        vec![
            (d(2026, 12, 20), CARD, Money::euros(-40), EventKind::Planned(PlannedId(7))),
            (d(2026, 12, 28), CHECKING, Money::euros(2500), EventKind::Series),
            (d(2027, 1, 2), CHECKING, Money::euros(-140), EventKind::Settlement { card: CARD }),
        ]
    );
    assert_eq!(f.next_events[2].name, "Kreditkarte");
    assert_totals_are_sums(&f);
}

#[test]
fn no_accounts_gives_an_empty_forecast() {
    let f = run(&ForecastInput::default());
    assert_eq!(f.oldest_data_date, today());
    assert_eq!(f.free_to_spend, Money::ZERO);
    assert_eq!(f.tight, Some((today(), DEFAULT_BUFFER)));
    assert!(f.days.iter().all(|day| day.per_account.is_empty()));
}

// Recalculation: 24 months, 10 accounts and 200 series stay far below the 300 ms budget, even in
// a debug build.
#[test]
fn large_input_is_fast() {
    let today = today();
    let mut accounts = Vec::new();
    for i in 0..10 {
        let id = AccountId(i + 1);
        let is_card = i >= 8;
        accounts.push(ForecastAccount {
            id,
            name: format!("Konto {i}"),
            kind: if is_card { AccountKind::CreditCard } else { AccountKind::Checking },
            start_balance: Money::euros(1000 * (i + 1)),
            data_date: d(2026, 12, 1 + i as u32),
            settlement_account: is_card.then_some(AccountId(1)),
            settlement_day: 2,
            unseen_settlements: vec![],
        });
    }
    let end = horizon_end(today, Horizon::TwentyFour);
    let recurring: Vec<RecurringInput> = (0..200)
        .map(|i| {
            let cadence = if i % 2 == 0 { Cadence::Weekly } else { Cadence::Monthly };
            RecurringInput {
                name: format!("Serie {i}"),
                account: AccountId(i % 10 + 1),
                occurrences: recurring_dates(d(2026, 12, 1 + (i % 28) as u32), cadence, None, d(2026, 12, 1), end),
                amounts: ScenarioAmounts {
                    expected: Money::euros(-i),
                    cautious: Money::euros(-i - 5),
                    optimistic: Money::euros(-i + 5),
                },
            }
        })
        .collect();
    let planned_entries: Vec<PlannedEntry> = (0..50)
        .map(|i| {
            planned(
                i,
                "Spanne",
                AccountId(i % 10 + 1),
                PlannedKind::Range {
                    min: Money::euros(-10),
                    max: Money::euros(-100),
                    from: d(2027, 1 + (i % 12) as u32, 1),
                    to: d(2027, 1 + (i % 12) as u32, 28),
                },
            )
        })
        .collect();
    let weights: Vec<(AccountId, Money)> = (1..=10).map(|i| (AccountId(i), Money::euros(i))).collect();
    let data = ForecastInput {
        accounts,
        recurring,
        planned: planned_entries,
        unassigned: Some(unassigned_baseline(&[Money::euros(-500), Money::euros(-700)], &weights)),
    };
    let settings = ForecastSettings { horizon: Horizon::TwentyFour, ..ForecastSettings::default() };
    let started = Instant::now();
    let f = forecast(&data, &settings, today);
    let elapsed = started.elapsed();
    assert_eq!(f.days.last().unwrap().date, d(2028, 12, 31));
    assert_totals_are_sums(&f);
    assert!(elapsed < Duration::from_millis(150), "took {elapsed:?}");
}
