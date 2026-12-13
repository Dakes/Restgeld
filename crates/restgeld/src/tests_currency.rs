//! GPUI tests of the currency setting (currency spec scenarios).

use gpui::{Entity, TestAppContext, VisualTestContext};
use restgeld_core::{AccountKind, Currency, Money, TransactionData};
use restgeld_store::{NewAccount, Store};
use rust_i18n::t;

use crate::{
    analysis::ForecastPrefs,
    app::{Gate, RestgeldApp},
    i18n::Language,
    settings::SettingsFile,
    tests::{Fixture, click, type_into},
};

fn cur(code: &str) -> Currency {
    Currency::from_code(code).unwrap()
}

fn currency(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> Currency {
    view.read_with(cx, |a, _| a.currency())
}

fn search(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, text: &str) {
    let input = view.read_with(cx, |a, _| a.currency_search.clone());
    type_into(cx, &input, text);
    cx.run_until_parked();
}

/// A read export of one account in `code` with three debits.
fn statement(iban: &str, code: &str) -> restgeld_camt::Inputs {
    let currency = cur(code);
    let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
    let transactions = (1..=3)
        .map(|d| TransactionData {
            booking_date: day(d),
            amount: Money::from_cents(-2_000 - i64::from(d)),
            currency: currency.code().into(),
            counterparty_name: Some(format!("Partei {d}")),
            counterparty_iban: Some(format!("CH00123456789000000{d}")),
            ..TransactionData::default()
        })
        .collect();
    let doc = restgeld_camt::InputDocument {
        file_name: format!("{iban}.xml"),
        archive_name: None,
        sha256: iban.into(),
        result: Ok(vec![restgeld_camt::Statement {
            account_identifier: iban.into(),
            currency: Some(currency),
            owner_name: None,
            servicer_name: None,
            balances: vec![],
            transactions,
            skipped_pending: 0,
            created: None,
        }]),
    };
    restgeld_camt::Inputs { documents: vec![doc], failures: vec![] }
}

fn demo() -> Fixture {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let mut f = Fixture::seeded(|s| {
        crate::demo::seed(s, today).unwrap();
    });
    f.today = Some(today);
    f
}

// currency: Currency on the welcome screen / Swiss user; Currency list / Search by code
#[gpui::test]
fn the_welcome_screen_saves_the_chosen_currency(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::new();
    let (view, mut cx) = f.open(cx);
    assert!(cx.debug_bounds("currency-EUR").is_some(), "the list is part of the welcome screen");
    search(&view, &mut cx, "chf");
    assert!(cx.debug_bounds("currency-CHF").is_some());
    assert!(cx.debug_bounds("currency-EUR").is_none(), "only the match is left");
    click(&mut cx, "currency-CHF");
    assert_eq!(
        view.read_with(&cx, |a, _| a.gate().clone()),
        Gate::Welcome { language: Language::De, currency: cur("CHF") }
    );
    click(&mut cx, "welcome-continue");
    assert_eq!(currency(&view, &cx), cur("CHF"));
    assert_eq!(SettingsFile::new(&f.settings_path).load().currency, cur("CHF"));
}

// currency: Currency in the settings / Change the currency; Fixed amounts / Buffer after a change
#[gpui::test]
fn the_settings_switch_the_currency_and_keep_the_buffer_number(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut f = Fixture::with_plain_db();
    f.settings.forecast = ForecastPrefs { buffer_cents: 250_000, ..ForecastPrefs::default() };
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-6");
    cx.run_until_parked();
    let buffer_text = |view: &Entity<RestgeldApp>, cx: &mut VisualTestContext| {
        view.update(cx, |a, cx| {
            let input = a.forecast_buffer_input(cx);
            input.read(cx).text().to_owned()
        })
    };
    assert_eq!(buffer_text(&view, &mut cx), "2500");

    click(&mut cx, "settings-currency");
    assert!(cx.debug_bounds("currency-list").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("currency-list").is_none(), "Escape closes the list");

    click(&mut cx, "settings-currency");
    search(&view, &mut cx, "chf");
    click(&mut cx, "currency-CHF");
    assert!(cx.debug_bounds("currency-list").is_none(), "picking closes the list");
    assert_eq!(currency(&view, &cx), cur("CHF"));
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.buffer_cents), 250_000, "2,500 CHF");

    view.update(&mut cx, |a, cx| a.set_currency(cur("JPY"), cx));
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.buffer_cents), 2_500, "2,500 yen");
    assert_eq!(buffer_text(&view, &mut cx), "2500");
    view.update(&mut cx, |a, cx| a.set_currency(cur("KWD"), cx));
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.buffer_cents), 2_500_000, "2,500 dinars");
    assert_eq!(SettingsFile::new(&f.settings_path).load().forecast.buffer_cents, 2_500_000);
}

/// Turns the mouse wheel down by three lines over the currency list; returns how far the list
/// (the page) and `row` inside the list moved up.
fn wheel_over_the_list(cx: &mut VisualTestContext, row: &'static str) -> (f32, f32) {
    cx.run_until_parked();
    let list = cx.debug_bounds("currency-list").expect("list open");
    let (list_before, row_before) = (list.origin.y, cx.debug_bounds(row).expect("row").origin.y);
    cx.simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Lines(gpui::point(0., -3.)),
        ..Default::default()
    });
    cx.run_until_parked();
    let list_after = cx.debug_bounds("currency-list").unwrap().origin.y;
    let row_after = cx.debug_bounds(row).unwrap().origin.y;
    (f32::from(list_before - list_after), f32::from((row_before - list_before) - (row_after - list_after)))
}

// currency: Currency list / Mouse wheel
#[gpui::test]
fn the_mouse_wheel_scrolls_the_currency_list_not_the_page(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_, mut welcome) = Fixture::new().open(cx);
    let (page, list) = wheel_over_the_list(&mut welcome, "currency-AED");
    assert!(page == 0. && list > 0., "welcome screen: page {page}, list {list}");

    let (view, mut settings) = Fixture::with_plain_db().open(cx);
    settings.simulate_keystrokes("ctrl-6");
    click(&mut settings, "settings-currency");
    let (page, list) = wheel_over_the_list(&mut settings, "currency-AED");
    assert!(page == 0. && list > 0., "settings: page {page}, list {list}");

    // A search starts at the top; a list that fits leaves the wheel to the page.
    search(&view, &mut settings, "chf");
    let (page, list) = wheel_over_the_list(&mut settings, "currency-CHF");
    assert!(page > 0. && list == 0., "one match: page {page}, list {list}");
}

// app-shell: Scrollbars / Drag the thumb, Click on the track
#[gpui::test]
fn the_currency_list_scrolls_by_its_scrollbar(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, point, px};
    let _lock = crate::i18n::locale_lock();
    let (view, mut cx) = Fixture::with_plain_db().open(cx);
    cx.simulate_keystrokes("ctrl-6");
    click(&mut cx, "settings-currency");
    let bar = cx.debug_bounds("currency-list-scrollbar").expect("the list scrolls, so it has a scrollbar");
    let list = cx.debug_bounds("currency-list").unwrap();
    let in_list = |cx: &mut VisualTestContext, row: &'static str| {
        f32::from(cx.debug_bounds(row).expect("row").origin.y - list.origin.y)
    };
    let hovered = |cx: &VisualTestContext| view.read_with(cx, |a, _| a.currency_scroll.hovered());
    let thumb = point(bar.center().x, bar.top() + px(4.));

    // The pointer on the thumb lights it up (and widens it); dragging it halfway scrolls halfway.
    cx.simulate_mouse_move(thumb, None, Modifiers::none());
    assert!(hovered(&cx), "under the pointer");
    let before = in_list(&mut cx, "currency-AED");
    cx.simulate_mouse_down(thumb, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(thumb.x, bar.top() + bar.size.height / 2.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(point(thumb.x, bar.top() + bar.size.height / 2.), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let moved = before - in_list(&mut cx, "currency-AED");
    assert!(moved > 2_000., "dragged halfway through about 6,000 px: {moved}");
    assert_eq!(currency(&view, &cx), Currency::EUR, "the press on the scrollbar picks no currency");
    assert_eq!(cx.debug_bounds("currency-list").unwrap(), list, "the page stays");

    // A click at the bottom of the track jumps to the end of the list.
    cx.simulate_click(point(thumb.x, bar.bottom() - px(2.)), Modifiers::none());
    cx.run_until_parked();
    let final_code = Currency::all().last().unwrap().code();
    let final_row = cx.debug_bounds(Box::leak(format!("currency-{final_code}").into_boxed_str())).unwrap();
    assert!(final_row.bottom() <= list.bottom() + px(1.), "the last currency is in view");

    cx.simulate_mouse_move(list.center(), None, Modifiers::none());
    assert!(!hovered(&cx), "away from the scrollbar");
}

// currency: Accounts in another currency (a decision made in one currency stays there)
#[test]
fn a_decision_in_euros_does_not_apply_to_yen_bookings() {
    use restgeld_core::{
        Account, AccountId, Transaction, TransactionId,
        detect::{SeriesKey, Sign},
    };
    use restgeld_store::SeriesDecision;

    use crate::analysis::{Analysis, AnalysisInput};

    let yen = cur("JPY");
    let account = Account {
        id: AccountId(1),
        identifier: "JP00".into(),
        name: "Konto".into(),
        kind: AccountKind::Checking,
        settlement_account: None,
        settlement_counterparty: None,
        currency: "JPY".into(),
    };
    let transactions = (1..=6)
        .rev()
        .map(|m| Transaction {
            id: TransactionId(i64::from(m)),
            account_id: AccountId(1),
            data: TransactionData {
                booking_date: chrono::NaiveDate::from_ymd_opt(2026, m, 5).unwrap(),
                amount: Money::from_cents(-1_299),
                currency: "JPY".into(),
                counterparty_name: Some("Streamingdienst".into()),
                ..TransactionData::default()
            },
            transfer_peer: None,
            is_transfer: false,
        })
        .collect();
    let euro_key = SeriesKey::name("streamingdienst", Sign::Debit).in_currency("EUR");
    let typed_in_euros = SeriesDecision { user_amount: Some(Money::from_cents(-5_000)), ..SeriesDecision::default() };
    let input = AnalysisInput {
        accounts: vec![account],
        balances: vec![(AccountId(1), None)],
        transactions,
        decisions: [(euro_key, typed_in_euros)].into_iter().collect(),
        currency: yen,
        today: chrono::NaiveDate::from_ymd_opt(2026, 6, 20).unwrap(),
        ..AnalysisInput::default()
    };
    let a = Analysis::compute(&input);
    let series = a.series.iter().find(|s| s.name.to_lowercase().contains("streaming")).unwrap();
    assert_eq!(series.key().currency.as_deref(), Some("JPY"));
    assert_eq!(series.amount, Money::from_cents(-1_299), "the euro amount does not reach the yen series");
}

#[test]
fn fewer_decimals_cut_the_fraction_of_the_buffer() {
    let mut prefs = ForecastPrefs { buffer_cents: 100_050, ..ForecastPrefs::default() };
    prefs.rescale_buffer(Currency::EUR, cur("JPY"));
    assert_eq!(prefs.buffer_cents, 1_000);
}

// currency: Import in the app's currency / Wrong currency; Account currency / New account
#[gpui::test]
fn the_import_takes_only_the_chosen_currency(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::seeded(|s| {
        s.create_account(&NewAccount {
            identifier: "DE00EURO".into(),
            name: "Girokonto".into(),
            kind: AccountKind::Checking,
            settlement_account: None,
            currency: Currency::EUR,
        })
        .unwrap();
    });
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-5");

    view.update(&mut cx, |a, cx| a.import_inputs(statement("CH00FRANC", "CHF"), cx));
    cx.run_until_parked();
    let errors = view.read_with(&cx, |a, _| a.import.rows[0].errors.clone());
    assert_eq!(
        errors,
        ["CH00FRANC.xml: Die Datei ist in CHF, restgeld ist auf EUR eingestellt. Die Währung lässt sich in den \
          Einstellungen ändern."]
    );
    assert!(view.read_with(&cx, |a, _| a.import.asking.is_none()), "nothing to ask: nothing is imported");

    view.update(&mut cx, |a, cx| a.set_currency(cur("CHF"), cx));
    view.update(&mut cx, |a, cx| a.import_inputs(statement("CH00FRANC", "CHF"), cx));
    cx.run_until_parked();
    click(&mut cx, "new-account-ok");
    let accounts = view.read_with(&cx, |a, _| a.ledger.accounts.clone());
    assert_eq!(accounts.len(), 1);
    assert_eq!((accounts[0].identifier.as_str(), accounts[0].currency.as_str()), ("CH00FRANC", "CHF"));
    assert_eq!(view.read_with(&cx, |a, _| a.ledger.transactions.len()), 3);

    // A CHF file for the euro account would mix two currencies on one account.
    view.update(&mut cx, |a, cx| a.import_inputs(statement("DE00EURO", "CHF"), cx));
    cx.run_until_parked();
    let errors =
        view.read_with(&cx, |a, _| a.import.rows.iter().find(|r| r.name == "DE00EURO.xml").unwrap().errors.clone());
    assert_eq!(errors, ["DE00EURO.xml: Das Konto Girokonto ist in EUR, die Datei in CHF."]);
    let store = Store::open(&f.data_dir, None).unwrap();
    assert_eq!(store.transaction_count(store.account_by_identifier("DE00EURO").unwrap().unwrap().id).unwrap(), 0);
}

// currency: Currency in the settings / Change the currency; Import in the app's currency / Yen file
#[gpui::test]
fn after_picking_yen_a_yen_file_is_shown_in_yen(cx: &mut TestAppContext) {
    use restgeld_core::{Balance, BalanceKind};
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::with_plain_db();
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-6");
    click(&mut cx, "settings-currency");
    search(&view, &mut cx, "jpy");
    click(&mut cx, "currency-JPY");
    assert_eq!(currency(&view, &cx), cur("JPY"));

    cx.simulate_keystrokes("ctrl-5");
    let mut inputs = statement("JP00", "JPY");
    if let Ok(statements) = &mut inputs.documents[0].result {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
        statements[0].balances.push(Balance {
            date,
            amount: Money::from_cents(123_456),
            kind: BalanceKind::ClosingBooked,
        });
    }
    view.update(&mut cx, |a, cx| a.import_inputs(inputs, cx));
    cx.run_until_parked();
    click(&mut cx, "new-account-ok");
    let newest = view.read_with(&cx, |a, _| a.ledger.transactions[0].data.amount);
    assert_eq!(newest, Money::from_cents(-2_003), "2,003 yen, no decimals");
    assert_eq!(crate::format::money(newest, cur("JPY"), Language::De), "−2\u{a0}003 ¥");

    cx.simulate_keystrokes("ctrl-1");
    cx.run_until_parked();
    let hero = view.read_with(&cx, |a, _| crate::screens::overview::hero(a)).unwrap();
    assert_eq!(hero.facts[0].value.replace('\u{a0}', " "), "123 456 ¥", "the balance today, in yen");
}

// currency: Accounts in another currency / Switch away and back; Amounts in the currency / Form label
#[gpui::test]
fn accounts_in_another_currency_count_nowhere_until_switched_back(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    let free = |view: &Entity<RestgeldApp>, cx: &VisualTestContext| {
        view.read_with(cx, |a, _| a.analysis.forecast.as_ref().map(|f| f.free_to_spend))
    };
    let before = free(&view, &cx);
    assert!(before.is_some());

    view.update(&mut cx, |a, cx| a.set_currency(cur("CHF"), cx));
    cx.run_until_parked();
    let (counted, foreign) = view.read_with(&cx, |a, _| (a.ledger.accounts.len(), a.ledger.foreign.len()));
    assert_eq!((counted, foreign), (0, 2));
    assert!(view.read_with(&cx, |a, _| a.ledger.transactions.is_empty() && a.analysis.planned.is_empty()));
    assert_eq!(free(&view, &cx), None, "no forecast from euro accounts");
    assert!(cx.debug_bounds("empty-state").is_some(), "Overview shows the empty state");

    cx.simulate_keystrokes("ctrl-5");
    cx.run_until_parked();
    let id = view.read_with(&cx, |a, _| a.ledger.foreign[0].account.id.0);
    let note = format!("foreign-note-{id}");
    assert!(cx.debug_bounds(Box::leak(note.into_boxed_str())).is_some(), "the card says why");
    assert_eq!(
        t!("accounts.foreign", account = "EUR", setting = "CHF"),
        "Dieses Konto ist in EUR, restgeld ist auf CHF eingestellt. Es zählt nirgends mit, bis du in den \
         Einstellungen wieder EUR wählst."
    );

    view.update(&mut cx, |a, cx| a.set_currency(Currency::EUR, cx));
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| (a.ledger.accounts.len(), a.ledger.foreign.len())), (2, 0));
    assert_eq!(free(&view, &cx), before, "everything as before");
}

#[gpui::test]
fn a_currency_change_drops_filters_and_open_forms(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    view.update(&mut cx, |a, cx| {
        let first = a.ledger.accounts[0].id;
        let booking = a.ledger.transactions[0].id;
        a.set_tx_filter(Some(first), cx);
        a.tx_selected.insert(booking);
        a.open_balance_form(first, cx);
    });
    cx.simulate_keystrokes("ctrl-3");
    click(&mut cx, "planned-new");
    assert!(view.read_with(&cx, |a, _| a.planned.panel.is_some()));

    view.update(&mut cx, |a, cx| a.set_currency(cur("CHF"), cx));
    let (filter, selected, balance, panel) = view
        .read_with(&cx, |a, _| (a.tx_filter, a.tx_selected.len(), a.balance_form.is_some(), a.planned.panel.is_some()));
    assert_eq!((filter, selected, balance, panel), (None, 0, false, false));

    // The list belongs to the settings: another tab closes it.
    cx.simulate_keystrokes("ctrl-6");
    click(&mut cx, "settings-currency");
    assert!(view.read_with(&cx, |a, _| a.currency_picker_open));
    cx.simulate_keystrokes("ctrl-1");
    cx.run_until_parked();
    assert!(!view.read_with(&cx, |a, _| a.currency_picker_open));
}

// currency: Amounts in the currency / Form label
#[gpui::test]
fn the_planned_amount_field_names_the_currency(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut f = Fixture::seeded(|s| {
        s.create_account(&NewAccount {
            identifier: "CH00FRANC".into(),
            name: "Konto".into(),
            kind: AccountKind::Checking,
            settlement_account: None,
            currency: cur("CHF"),
        })
        .unwrap();
    });
    f.settings.currency = cur("CHF");
    let (view, mut cx) = f.open(cx);
    cx.simulate_keystrokes("ctrl-3");
    click(&mut cx, "planned-new");
    let form_currency = view.read_with(&cx, |a, _| a.planned.panel.as_ref().map(|p| p.currency));
    assert_eq!(form_currency, Some(cur("CHF")));
    assert_eq!(t!("planned.field.amount", currency = cur("CHF").symbol()), "Betrag in CHF");
}
