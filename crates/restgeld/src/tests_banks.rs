//! GPUI tests of bank connections (bank-connection, bank-sync) against the scripted bank. Nothing
//! here reaches the network; every bank, name, IBAN and amount is invented.

use std::{sync::Arc, time::Duration};

use chrono::NaiveDate;
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use restgeld_core::{AccountKind, Currency, Money, TransactionData};
use restgeld_fints::{BankAccount, BankError, Fetched, Format, Method, Picture};
use restgeld_store::{
    ConnectionId, FetchFormat, ImportBatch, NewAccount, Passphrase, ReportedAccount, Store, ledger::AccountFetch,
};

use crate::{
    app::{Gate, RestgeldApp, Tab},
    banking::{
        ConnectStep, Phase,
        scripted::{ApprovalScript, Call, Script, ScriptedAccount, ScriptedService},
    },
    tests::{Fixture, click, type_into},
    text_input::TextInputEvent,
};

const BLZ: &str = "12345678";
const OTHER_BLZ: &str = "87654321";
const GIRO: &str = "DE00123456780000000001";
const SAVINGS: &str = "DE00123456780000000002";
const PASSWORD: &str = "geheim123";
const ID: ConnectionId = ConnectionId(1);

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn booking(date: NaiveDate, cents: i64, party: &str, text: &str) -> TransactionData {
    TransactionData {
        booking_date: date,
        value_date: Some(date),
        amount: Money::from_cents(cents),
        currency: "EUR".into(),
        counterparty_name: Some(party.into()),
        remittance: Some(text.into()),
        ..TransactionData::default()
    }
}

fn giro_bookings() -> Vec<TransactionData> {
    vec![
        booking(day(10), -8_500, "Stadtwerke Musterstadt", "Abschlag Dezember"),
        booking(day(12), 250_000, "Muster GmbH", "Gehalt"),
    ]
}

fn camt(iban: &str, entries: &[TransactionData], closing: Option<(NaiveDate, i64)>) -> Vec<u8> {
    crate::demo::camt_document(iban, entries, closing, "BOOK")
}

fn bank_account(identifier: &str, product: &str, format: Option<Format>) -> BankAccount {
    BankAccount { identifier: identifier.into(), product_name: Some(product.into()), format, days_kept: Some(365) }
}

fn app_method() -> Method {
    Method { id: "921".into(), name: "Musterbank-App".into(), app_approval: true }
}

fn tan_method() -> Method {
    Method { id: "911".into(), name: "chipTAN optisch".into(), app_approval: false }
}

/// A bank with the checking account as CAMT (with its closing balance) and no approval.
fn script() -> Script {
    Script {
        methods: vec![app_method()],
        accounts: vec![ScriptedAccount {
            account: bank_account(GIRO, "Girokonto", Some(Format::Camt)),
            fetched: Ok(Fetched::Camt {
                booked: vec![camt(GIRO, &giro_bookings(), Some((day(14), 197_743)))],
                pending: vec![],
            }),
            balance: Ok(None),
        }],
        ..Script::default()
    }
}

fn savings(fetched: Result<Fetched, BankError>) -> ScriptedAccount {
    ScriptedAccount {
        account: bank_account(SAVINGS, "Tagesgeld", Some(Format::Mt940)),
        fetched,
        balance: Ok(Some(restgeld_fints::Balance { cents: 520_000, currency: "EUR".into(), date: Some(day(14)) })),
    }
}

fn service(script: Script) -> ScriptedService {
    ScriptedService::new().bank(BLZ, "Musterbank eG", script)
}

fn account(store: &Store, identifier: &str, name: &str) -> restgeld_core::AccountId {
    store
        .create_account(&NewAccount {
            identifier: identifier.into(),
            name: name.into(),
            kind: AccountKind::Checking,
            settlement_account: None,
            currency: Currency::EUR,
        })
        .unwrap()
        .id
}

fn reported(identifier: &str, product: &str, format: Option<FetchFormat>) -> ReportedAccount {
    ReportedAccount { identifier: identifier.into(), product_name: Some(product.into()), format }
}

/// Connects the bank with the checking account ticked and a stored session (method 921).
fn connect(store: &mut Store, accounts: &[ReportedAccount]) {
    let id = store.add_connection(BLZ, "Musterbank eG", "mustermann").unwrap();
    store.report_accounts(id, accounts).unwrap();
    store.select_account(id, GIRO, true).unwrap();
    store.set_session(id, Some(&ScriptedService::session(BLZ, "921"))).unwrap();
}

/// Stores `transactions` as a fetch of the account by the first connection on 1 Dec 2026.
fn fetched_before(
    store: &mut Store,
    account: restgeld_core::AccountId,
    identifier: &str,
    format: FetchFormat,
    transactions: &[TransactionData],
) {
    let noted = AccountFetch { format, connection: ID, identifier, at: "2026-12-01T08:00:00" };
    let batch = ImportBatch { file_name: "", transactions, ..ImportBatch::default() };
    store.import_fetch(account, &noted, &batch).unwrap();
}

/// A plain database with the checking account and the bank connected.
fn connected(seed: impl FnOnce(&mut Store)) -> Fixture {
    Fixture::seeded(|s| {
        account(s, GIRO, "Girokonto");
        connect(s, &[reported(GIRO, "Girokonto", Some(FetchFormat::Camt))]);
        seed(s);
    })
}

/// An encrypted database filled by `seed`.
fn encrypted(seed: impl FnOnce(&mut Store)) -> Fixture {
    let f = Fixture::new();
    let mut store = Store::create(&f.data_dir, Some(Passphrase::new(PASSWORD))).unwrap();
    seed(&mut store);
    drop(store);
    f
}

/// Opens the app with these banks on "Accounts", in a window tall enough for every card.
fn open(
    mut f: Fixture,
    banks: &ScriptedService,
    cx: &mut TestAppContext,
) -> (Fixture, Entity<RestgeldApp>, VisualTestContext) {
    f.banking = Some(Arc::new(banks.clone()));
    f.today = Some(today());
    let (view, mut cx) = f.open(cx);
    cx.simulate_resize(size(px(1320.), px(2800.)));
    if view.read_with(&cx, |a, _| *a.gate() == Gate::Ready) {
        view.update(&mut cx, |a, cx| a.select(Tab::Accounts, cx));
    }
    cx.run_until_parked();
    (f, view, cx)
}

fn unlock(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext) {
    let pw = view.read_with(cx, |a, _| a.pw1.clone());
    type_into(cx, &pw, PASSWORD);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |a, _| a.gate().clone()), Gate::Ready);
    view.update(cx, |a, cx| a.select(Tab::Accounts, cx));
    cx.run_until_parked();
}

/// "Fetch now" on the first connection, answering the PIN question.
fn fetch(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext) {
    view.update(cx, |a, cx| a.fetch_now(ID, cx));
    cx.run_until_parked();
    answer_pin(view, cx, "4711");
}

fn answer_pin(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, pin: &str) {
    let input = view.read_with(cx, |a, _| a.banks.pin_prompt.as_ref().map(|p| p.input.clone()));
    if let Some(input) = input {
        input.update(cx, |i, cx| i.set_text(pin, cx));
        view.update(cx, RestgeldApp::submit_pin);
        cx.run_until_parked();
    }
}

fn count(calls: &[Call], wanted: impl Fn(&Call) -> bool) -> usize {
    calls.iter().filter(|c| wanted(c)).count()
}

fn store_read<T>(view: &Entity<RestgeldApp>, cx: &VisualTestContext, read: impl FnOnce(&Store) -> T) -> T {
    view.read_with(cx, |a, _| read(a.store.as_ref().unwrap()))
}

fn rows(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> Vec<crate::import::ImportResultRow> {
    view.read_with(cx, |a, _| a.import.rows.clone())
}

// ---------------------------------------------------------------------------- the area

// accounts: Accounts screen / No bank connected
#[gpui::test]
fn accounts_shows_connect_card(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::seeded(|s| {
        crate::demo::seed(s, today()).unwrap();
    });
    let (_f, _view, mut cx) = open(f, &service(script()), cx);
    assert!(cx.debug_bounds("bank-connect").is_some());
    assert!(cx.debug_bounds("bank-unregistered").is_none());
}

// bank-connection: Build without registration / Self-built app
#[gpui::test]
fn build_without_number_explains_and_offers_no_connect(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &service(script()).unregistered(), cx);
    assert!(cx.debug_bounds("bank-unregistered").is_some());
    assert!(cx.debug_bounds("bank-connect").is_none());
    view.update(&mut cx, RestgeldApp::open_connect);
    assert!(view.read_with(&cx, |a, _| a.banks.connect.is_none()));
    // File import works as before.
    assert!(cx.debug_bounds("drop").is_some() && cx.debug_bounds("pick").is_some());
    // No bank settings either.
    view.update(&mut cx, |a, cx| a.select(Tab::Settings, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("fetch-at-start").is_none());
}

// accounts: Empty state / Connect before any import
#[gpui::test]
fn empty_state_offers_connect(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, _view, mut cx) = open(Fixture::with_plain_db(), &service(script()), cx);
    assert!(cx.debug_bounds("bank-connect").is_some());
    assert!(cx.debug_bounds("drop").is_some());
}

// ---------------------------------------------------------------------------- connecting

fn other_bank() -> ScriptedService {
    service(script()).bank(OTHER_BLZ, "Sparkasse Musterstadt", script())
}

/// Replaces the search text the way typing does, with its event.
fn search(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, text: &str) {
    let input = view.read_with(cx, |a, _| a.banks.connect.as_ref().unwrap().search.clone());
    input.update(cx, |i, cx| {
        i.set_text(text, cx);
        cx.emit(TextInputEvent::Changed);
    });
    cx.run_until_parked();
}

// bank-connection: Bank search / Search by name, Search by bank code
#[gpui::test]
fn bank_search_by_name_and_code(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &other_bank(), cx);
    click(&mut cx, "bank-connect");
    let search_field = view.read_with(&cx, |a, _| a.banks.connect.as_ref().unwrap().search.clone());
    type_into(&mut cx, &search_field, "muster");
    cx.run_until_parked();
    assert!(cx.debug_bounds("connect-result-12345678").is_some());
    assert!(cx.debug_bounds("connect-result-87654321").is_some());
    search(&view, &mut cx, "MUSTERBANK");
    assert!(cx.debug_bounds("connect-result-12345678").is_some(), "case does not matter");
    assert!(cx.debug_bounds("connect-result-87654321").is_none());
    search(&view, &mut cx, "87654321");
    assert!(cx.debug_bounds("connect-result-87654321").is_some());
    assert!(cx.debug_bounds("connect-result-12345678").is_none());
    click(&mut cx, "connect-result-87654321");
    let step = view.read_with(&cx, |a, _| a.banks.connect.as_ref().map(|d| (d.step, d.bank.clone().unwrap().blz)));
    assert_eq!(step, Some((ConnectStep::Login, OTHER_BLZ.to_owned())));
}

// bank-connection: Bank search / Before typing
#[gpui::test]
fn the_bank_list_shows_every_bank_before_typing(cx: &mut TestAppContext) {
    use gpui::Focusable;
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &other_bank(), cx);
    click(&mut cx, "bank-connect");
    let top = |cx: &mut VisualTestContext, row: &'static str| cx.debug_bounds(row).expect(row).top();
    // In name order, not by bank code: "Musterbank eG" (12345678) above "Sparkasse Musterstadt".
    assert!(top(&mut cx, "connect-result-12345678") < top(&mut cx, "connect-result-87654321"));

    // Enter in the empty field takes no bank, though the list shows some.
    let field = view.read_with(&cx, |a, _| a.banks.connect.as_ref().unwrap().search.clone());
    let focus = field.read_with(&cx, Focusable::focus_handle);
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(view.read_with(&cx, |a, _| a.banks.connect.as_ref().map(|d| d.step)), Some(ConnectStep::Bank));

    search(&view, &mut cx, "gibtesnicht");
    assert!(cx.debug_bounds("connect-result-12345678").is_none());
    search(&view, &mut cx, "");
    assert!(cx.debug_bounds("connect-result-87654321").is_some(), "an emptied field lists every bank again");
}

// bank-connection: Bank search; app-shell: Scrollbars, Nested scrolling
#[gpui::test]
fn the_long_bank_list_scrolls_inside_the_dialog(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = (0..200).fold(ScriptedService::new(), |banks, i| {
        banks.bank(&(10_000_000 + i).to_string(), &format!("Musterbank {i:03}"), script())
    });
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    click(&mut cx, "bank-connect");
    // Low enough that the dialog scrolls too.
    cx.simulate_resize(size(px(1320.), px(480.)));
    cx.run_until_parked();
    let list = |a: &RestgeldApp| a.banks.connect.as_ref().unwrap().list_scroll.clone();
    let dialog = |a: &RestgeldApp| a.banks.connect.as_ref().unwrap().scroll.clone();
    // Only the rows in view are drawn.
    assert!(cx.debug_bounds("connect-result-10000000").is_some());
    assert!(cx.debug_bounds("connect-result-10000199").is_none());

    // The wheel over the list scrolls the list, not the dialog.
    let bounds = cx.debug_bounds("connect-results").expect("list");
    cx.simulate_event(gpui::ScrollEvent {
        position: bounds.center(),
        delta: gpui::ScrollDelta::Lines(gpui::point(0., -3.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| list(a).offset()) < px(0.), "the list scrolls");
    assert_eq!(view.read_with(&cx, |a, _| dialog(a).offset()), px(0.), "the dialog stays");

    // Its scrollbar reaches the last bank; the dialog has its own.
    assert!(crate::tests::drag_scrollbar(&view, &mut cx, "connect-results-scrollbar", list) < 0.);
    assert!(cx.debug_bounds("connect-result-10000199").is_some(), "the last bank is drawn at the end");
    assert_eq!(view.read_with(&cx, |a, _| dialog(a).offset()), px(0.), "the dialog stays");
    assert!(crate::tests::drag_scrollbar(&view, &mut cx, "connect-dialog-scrollbar", dialog) < 0.);
}

// bank-connection: Product registration number / No field for a number; Bank search (no address)
#[test]
fn no_screen_has_a_product_number_or_address_field() {
    // Every text field of the app by its name; a new one must be added here on purpose.
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut names = std::collections::BTreeSet::new();
    let mut stack = vec![std::path::PathBuf::from(src)];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("tests_banks.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                for part in text.split("TextInput::").skip(1) {
                    if !(part.starts_with("plain(") || part.starts_with("password(")) {
                        continue;
                    }
                    // The second argument is the field's name: the first quoted string after a comma.
                    let after = &part[part.find(',').unwrap_or(0)..];
                    if let Some(name) = after.split('"').nth(1) {
                        names.insert(name.to_owned());
                    }
                }
            }
        }
    }
    for name in &names {
        for forbidden in ["url", "address", "server", "host", "product", "registration"] {
            assert!(!name.contains(forbidden), "a field named {name:?}");
        }
    }
    for needed in ["connect-search", "connect-login", "connect-pin", "pin-prompt-input", "approval-tan"] {
        assert!(names.contains(needed), "{needed} not found among {names:?}");
    }
}

fn connect_dialog(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, login: &str, pin: &str) {
    view.update(cx, RestgeldApp::open_connect);
    search(view, cx, BLZ);
    click(cx, "connect-result-12345678");
    let (l, p) = view.read_with(cx, |a, _| {
        let d = a.banks.connect.as_ref().unwrap();
        (d.login.clone(), d.pin.clone())
    });
    l.update(cx, |i, cx| i.set_text(login, cx));
    p.update(cx, |i, cx| i.set_text(pin, cx));
    cx.run_until_parked();
    click(cx, "connect-submit");
}

fn dialog_error(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> String {
    view.read_with(cx, |a, _| a.banks.connect.as_ref().and_then(|d| d.error.clone()).map_or_default(|e| e.to_string()))
}

// bank-connection: Remember PIN / Unencrypted database
#[gpui::test]
fn remember_pin_disabled_without_encryption(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &service(script()), cx);
    view.update(&mut cx, RestgeldApp::open_connect);
    search(&view, &mut cx, BLZ);
    click(&mut cx, "connect-result-12345678");
    click(&mut cx, "connect-remember");
    assert!(!view.read_with(&cx, |a, _| a.banks.connect.as_ref().unwrap().remember), "cannot be ticked");
    assert!(cx.debug_bounds("remember-pin-explanation").is_none());
    click(&mut cx, "connect-remember-info");
    assert!(cx.debug_bounds("remember-pin-explanation").is_some(), "the mark explains on click");
}

/// Hovers the element `mark` until its tooltip shows; returns the bounds of both.
fn hover_tooltip(
    cx: &mut VisualTestContext,
    mark: &'static str,
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    let at = cx.debug_bounds(mark).unwrap_or_else(|| panic!("{mark} not rendered"));
    cx.simulate_mouse_move(at.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    (at, cx.debug_bounds("tooltip-note").expect("the tooltip shows"))
}

// bank-connection: Remember PIN / Unencrypted database (the explanation shows beside its mark)
#[gpui::test]
fn remember_pin_tooltip_shows_beside_its_mark(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(connected(|_| {}), &service(script()), cx);
    for mark in ["bank-remember-1-info", "connect-remember-info"] {
        if mark == "connect-remember-info" {
            view.update(&mut cx, RestgeldApp::open_connect);
            search(&view, &mut cx, BLZ);
            click(&mut cx, "connect-result-12345678");
        }
        let (at, tip) = hover_tooltip(&mut cx, mark);
        // Right of the mouse, as GPUI places a tooltip that fits there, not at the window's edge.
        let offset = f32::from(tip.left() - at.center().x);
        assert!((0. ..=2.).contains(&offset), "{mark}: tooltip at {tip:?}, mark at {at:?}");
        assert!(tip.size.height > gpui::px(24.), "{mark}: the long text wraps: {tip:?}");
    }
}

// bank-connection: Login / Bank unreachable
#[gpui::test]
fn connect_failure_saves_nothing(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(Script { open_error: Some(BankError::Unreachable), ..script() });
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    connect_dialog(&view, &mut cx, "mustermann", "4711");
    let (step, login) = view.read_with(&cx, |a, cx| {
        let d = a.banks.connect.as_ref().unwrap();
        (d.step, d.login.read(cx).text().to_owned())
    });
    assert_eq!((step, login.as_str()), (ConnectStep::Login, "mustermann"), "the dialog keeps the login name");
    assert!(dialog_error(&view, &cx).contains("nicht erreichbar"), "{}", dialog_error(&view, &cx));
    assert_eq!(store_read(&view, &cx, |s| s.connections().unwrap().len()), 0);
    assert_eq!(count(&banks.calls(), |c| *c == Call::End), 1, "the dialog was ended");
}

// bank-sync: Registration not yet known to the bank / Bank not ready
#[gpui::test]
fn connect_9078_explains_registration(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(Script { open_error: Some(BankError::NotRegistered), ..script() });
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    connect_dialog(&view, &mut cx, "mustermann", "4711");
    let error = dialog_error(&view, &cx);
    assert!(error.contains("Registrierung") && error.contains("Export-Dateien"), "{error}");
    assert_eq!(store_read(&view, &cx, |s| s.connections().unwrap().len()), 0);
    assert_eq!(count(&banks.calls(), |c| *c == Call::Open), 1, "no retry by itself");
}

// bank-connection: Several banks / Connected twice
#[gpui::test]
fn same_access_twice_is_reported(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(script());
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    connect_dialog(&view, &mut cx, "mustermann", "4711");
    assert!(dialog_error(&view, &cx).contains("schon verbunden"), "{}", dialog_error(&view, &cx));
    assert!(banks.calls().is_empty(), "refused before anything is sent");
    assert_eq!(store_read(&view, &cx, |s| s.connections().unwrap().len()), 1);
}

// bank-connection: Approval method choice / One method; Login / Successful connect
#[gpui::test]
fn single_method_is_not_asked(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(script());
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    connect_dialog(&view, &mut cx, "mustermann", "4711");
    assert_eq!(view.read_with(&cx, |a, _| a.banks.connect.as_ref().unwrap().step), ConnectStep::Accounts);
    assert!(banks.calls().contains(&Call::Choose("921".into())));
    let saved = store_read(&view, &cx, |s| s.connections().unwrap());
    assert_eq!((saved.len(), saved[0].login_name.as_str()), (1, "mustermann"));
    // The accounts arrive unticked; the dialog continues with them.
    assert!(cx.debug_bounds("connect-account-0").is_some());
    click(&mut cx, "connect-account-0");
    assert!(store_read(&view, &cx, |s| s.connection_accounts(saved[0].id).unwrap()[0].selected));
    click(&mut cx, "connect-later");
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.banks.connect.is_none()));
    assert!(store_read(&view, &cx, |s| s.session(saved[0].id).unwrap()).is_some(), "the session is kept");
}

// bank-connection: Approval method choice / Two methods
#[gpui::test]
fn app_approval_is_preselected(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(Script { methods: vec![tan_method(), app_method()], ..script() });
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    connect_dialog(&view, &mut cx, "mustermann", "4711");
    let (step, method) = view.read_with(&cx, |a, _| {
        let d = a.banks.connect.as_ref().unwrap();
        (d.step, d.method)
    });
    assert_eq!((step, method), (ConnectStep::Method, 1));
    assert!(cx.debug_bounds("connect-method-0").is_some() && cx.debug_bounds("connect-method-1").is_some());
    click(&mut cx, "connect-method-ok");
    assert!(banks.calls().contains(&Call::Choose("921".into())));
}

/// Opens the connect dialog, picks the bank and types login name and PIN, without parking in
/// between, so an answer still on its way arrives only afterwards.
fn type_login(
    view: &Entity<RestgeldApp>,
    cx: &mut VisualTestContext,
    banks: &ScriptedService,
    blz: &str,
    login: &str,
    pin: &str,
) {
    use crate::banking::BankService as _;
    let bank = banks.lookup(blz).unwrap();
    view.update(cx, RestgeldApp::open_connect);
    view.update(cx, |a, cx| a.choose_bank(bank, cx));
    let (l, p) = view.read_with(cx, |a, _| {
        let d = a.banks.connect.as_ref().unwrap();
        (d.login.clone(), d.pin.clone())
    });
    l.update(cx, |i, cx| i.set_text(login, cx));
    p.update(cx, |i, cx| i.set_text(pin, cx));
    cx.run_until_parked();
}

fn dialog_state(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> (ConnectStep, bool, Option<String>) {
    view.read_with(cx, |a, _| {
        let d = a.banks.connect.as_ref().unwrap();
        (d.step, d.busy, d.error.as_ref().map(ToString::to_string))
    })
}

// bank-connection: Login (only the dialog that asked the bank takes its answer)
#[gpui::test]
fn a_closed_connect_does_not_answer_into_a_new_dialog(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = other_bank();
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    type_login(&view, &mut cx, &banks, BLZ, "mustermann", "4711");
    // Submitted, and closed before the bank has answered.
    view.update(&mut cx, RestgeldApp::submit_login);
    view.update(&mut cx, RestgeldApp::close_connect);
    // A new dialog for the other bank with another login, not submitted, when the answer arrives.
    type_login(&view, &mut cx, &banks, OTHER_BLZ, "musterfrau", "0815");
    assert_eq!(dialog_state(&view, &cx), (ConnectStep::Login, false, None));
    assert!(store_read(&view, &cx, |s| s.connections().unwrap()).is_empty(), "nothing was saved");
    assert_eq!(count(&banks.calls(), |c| *c == Call::End), 1, "the first bank's answer was ended");
    assert!(view.read_with(&cx, |a, _| a.error_log(crate::banking::LogSource::Connect).is_none()));
    // The new dialog takes its own answer.
    view.update(&mut cx, RestgeldApp::submit_login);
    cx.run_until_parked();
    let saved = store_read(&view, &cx, |s| s.connections().unwrap());
    let saved: Vec<_> = saved.iter().map(|c| (c.blz.as_str(), c.login_name.as_str())).collect();
    assert_eq!(saved, [(OTHER_BLZ, "musterfrau")]);
    assert_eq!(dialog_state(&view, &cx).0, ConnectStep::Accounts);
}

// bank-connection: Login (a failure of a closed connect does not show in a new dialog)
#[gpui::test]
fn a_closed_connect_does_not_fail_a_new_dialog(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(Script { methods_error: Some(BankError::Unreachable), ..script() }).bank(
        OTHER_BLZ,
        "Sparkasse Musterstadt",
        script(),
    );
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    type_login(&view, &mut cx, &banks, BLZ, "mustermann", "4711");
    view.update(&mut cx, RestgeldApp::submit_login);
    view.update(&mut cx, RestgeldApp::close_connect);
    type_login(&view, &mut cx, &banks, OTHER_BLZ, "musterfrau", "0815");
    assert_eq!(dialog_state(&view, &cx), (ConnectStep::Login, false, None));
    assert!(view.read_with(&cx, |a, _| a.error_log(crate::banking::LogSource::Connect).is_none()));
    let login = view.read_with(&cx, |a, cx| a.banks.connect.as_ref().unwrap().login.read(cx).text().to_owned());
    assert_eq!(login, "musterfrau");
}

/// Types login name and PIN into the open connect dialog.
fn fill_login(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, login: &str, pin: &str) {
    let (l, p) = view.read_with(cx, |a, _| {
        let d = a.banks.connect.as_ref().unwrap();
        (d.login.clone(), d.pin.clone())
    });
    l.update(cx, |i, cx| i.set_text(login, cx));
    p.update(cx, |i, cx| i.set_text(pin, cx));
    cx.run_until_parked();
}

/// Search text, number of banks listed, login name and PIN of the connect dialog.
fn wizard_fields(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> (String, usize, String, String) {
    view.read_with(cx, |a, cx| {
        let d = a.banks.connect.as_ref().unwrap();
        let text = |input: &Entity<crate::text_input::TextInput>| input.read(cx).text().to_owned();
        (text(&d.search), d.results.len(), text(&d.login), text(&d.pin))
    })
}

// bank-connection: Login (a PIN goes only to the bank it was typed for); Bank search
#[gpui::test]
fn another_bank_gets_neither_login_nor_pin_of_the_first(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &other_bank(), cx);
    view.update(&mut cx, RestgeldApp::open_connect);
    search(&view, &mut cx, "musterbank");
    click(&mut cx, "connect-result-12345678");
    fill_login(&view, &mut cx, "mustermann", "4711");
    // "Other bank" starts the search over.
    click(&mut cx, "connect-change-bank");
    assert_eq!(view.read_with(&cx, |a, _| a.banks.connect.as_ref().unwrap().step), ConnectStep::Bank);
    assert_eq!(wizard_fields(&view, &cx), (String::new(), 2, "mustermann".into(), "4711".into()));
    // The same bank again keeps what was typed for it.
    click(&mut cx, "connect-result-12345678");
    assert_eq!(wizard_fields(&view, &cx).2, "mustermann");
    // Another bank gets an empty form.
    click(&mut cx, "connect-change-bank");
    click(&mut cx, "connect-result-87654321");
    assert_eq!(wizard_fields(&view, &cx), (String::new(), 2, String::new(), String::new()));
}

// bank-sync: Error log / Copy after a failed connect (each failure offers its own log)
#[gpui::test]
fn a_new_connect_error_offers_its_own_log(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let not_ready = Script { open_error: Some(BankError::NotRegistered), ..script() };
    let banks = service(script()).bank(OTHER_BLZ, "Sparkasse Musterstadt", not_ready);
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    let copied = |cx: &VisualTestContext| view.read_with(cx, |a, _| a.banks.copied);
    type_login(&view, &mut cx, &banks, OTHER_BLZ, "musterfrau", "0815");
    click(&mut cx, "connect-submit");
    click(&mut cx, "connect-copy-log");
    assert_eq!(copied(&cx), Some(crate::banking::LogSource::Connect));
    // The same failure again: a new log, offered with the plain label.
    click(&mut cx, "connect-submit");
    assert!(cx.debug_bounds("connect-copy-log").is_some());
    assert_eq!(copied(&cx), None);
    click(&mut cx, "connect-copy-log");
    // Another bank refuses before anything is sent: the first bank's log is not offered.
    click(&mut cx, "connect-change-bank");
    click(&mut cx, "connect-result-12345678");
    fill_login(&view, &mut cx, "mustermann", "4711");
    click(&mut cx, "connect-submit");
    assert!(dialog_error(&view, &cx).contains("schon verbunden"), "{}", dialog_error(&view, &cx));
    assert_eq!(copied(&cx), None);
    assert!(cx.debug_bounds("connect-copy-log").is_none());
}

// bank-connection: Accounts of a connection / Pick accounts
#[gpui::test]
fn unavailable_account_cannot_be_ticked(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        s.report_accounts(ID, &[reported("DE00123456780000000009", "Depot", None)]).unwrap();
    });
    let (_f, view, mut cx) = open(f, &service(script()), cx);
    click(&mut cx, "bank-accounts-1");
    click(&mut cx, "bank-account-1-1");
    assert!(!store_read(&view, &cx, |s| s.connection_accounts(ID).unwrap()[1].selected));
    let availability = view.read_with(&cx, |a, _| a.banks.connections[0].accounts[1].availability);
    assert_eq!(availability, crate::banking::Availability::NoFormat);
}

// bank-sync: Either fetch or files for MT940 accounts / MT940 for an account with files
#[gpui::test]
fn mt940_account_with_files_names_its_reason(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        let id = account(s, SAVINGS, "Tagesgeld");
        let file = [booking(day(1), 10_000, "Erika Mustermann", "Einzahlung")];
        s.import_batch(id, &ImportBatch { file_name: "export.xml", transactions: &file, ..ImportBatch::default() })
            .unwrap();
        s.report_accounts(ID, &[reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Mt940))]).unwrap();
    });
    let (_f, view, mut cx) = open(f, &service(script()), cx);
    click(&mut cx, "bank-accounts-1");
    let availability = view.read_with(&cx, |a, _| a.banks.connections[0].accounts[1].availability);
    assert_eq!(availability, crate::banking::Availability::FileBookings);
    click(&mut cx, "bank-account-1-1");
    assert!(!store_read(&view, &cx, |s| s.connection_accounts(ID).unwrap()[1].selected));
    assert!(rust_i18n::t!("connect.accounts.files").contains("Export-Dateien"));
}

// bank-connection: Accounts of a connection (the selection is changeable on the card and kept)
#[gpui::test]
fn selection_survives_reload(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        s.report_accounts(ID, &[reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Mt940))]).unwrap();
    });
    let (f, _view, mut cx) = open(f, &service(script()), cx);
    click(&mut cx, "bank-accounts-1");
    click(&mut cx, "bank-account-1-1");
    drop(cx);
    let store = Store::open(&f.data_dir, None).unwrap();
    let accounts = store.connection_accounts(ID).unwrap();
    assert!(accounts[0].selected && accounts[1].selected);
}

// bank-connection: Disconnect / Remove a connection
#[gpui::test]
fn remove_connection_keeps_account(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        let giro = s.account_by_identifier(GIRO).unwrap().unwrap().id;
        let entries = giro_bookings();
        s.import_batch(
            giro,
            &ImportBatch { file_name: "export.xml", transactions: &entries, ..ImportBatch::default() },
        )
        .unwrap();
    });
    let (_f, view, mut cx) = open(f, &service(script()), cx);
    click(&mut cx, "bank-remove-1");
    click(&mut cx, "bank-remove-confirm-1");
    assert!(store_read(&view, &cx, |s| s.connections().unwrap().is_empty()));
    assert_eq!(store_read(&view, &cx, |s| s.transactions(None).unwrap().len()), 2);
    assert_eq!(view.read_with(&cx, |a, _| a.ledger.accounts.len()), 1);
}

// bank-connection: Bank search / Bank left the directory
#[gpui::test]
fn bank_missing_from_directory_sends_nothing(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::seeded(|s| {
        s.add_connection("99999999", "Fusionierte Bank", "mustermann").unwrap();
    });
    let banks = service(script());
    let (_f, view, mut cx) = open(f, &banks, cx);
    assert!(cx.debug_bounds("bank-missing-1").is_some());
    assert!(cx.debug_bounds("bank-fetch-1").is_none());
    view.update(&mut cx, |a, cx| a.fetch_now(ID, cx));
    cx.run_until_parked();
    assert_eq!(banks.calls(), []);
    assert!(view.read_with(&cx, |a, _| a.banks.pin_prompt.is_none()));
}

// add-fints-sync task 4.7: the demo has the Musterbank, and fetching it works
#[gpui::test]
fn demo_has_a_bank_connection(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = std::cell::RefCell::new(None);
    let f = Fixture::seeded(|s| {
        crate::demo::seed(s, today()).unwrap();
        crate::demo::seed_bank(s).unwrap();
        *banks.borrow_mut() = Some(crate::demo::bank_service(s, today(), Duration::ZERO).unwrap());
    });
    let banks = banks.into_inner().unwrap();
    let (_f, view, mut cx) = open(f, &banks, cx);
    assert!(cx.debug_bounds("bank-card-1").is_some());
    fetch(&view, &mut cx);
    // The Musterbank asks for approval in its app.
    assert_eq!(view.read_with(&cx, |a, _| a.banks.run.as_ref().map(|r| r.phase)), Some(Phase::Approval));
    for _ in 0..2 {
        cx.executor().advance_clock(crate::motion::DEMO_APPROVAL_WAIT);
        cx.run_until_parked();
    }
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()), "the fetch is done");
    let row = rows(&view, &cx).remove(0);
    assert!(row.fetched && row.errors.is_empty(), "{row:?}");
    // The bookings of the last weeks are known from the seeded export; three are new.
    assert_eq!(row.new, 3, "{row:?}");
    assert!(row.duplicate > 0, "{row:?}");
    assert_eq!(row.pending_skipped, 1);
    // In English too.
    view.update(&mut cx, |a, cx| a.set_language(crate::i18n::Language::En, cx));
    cx.run_until_parked();
    assert_eq!(rust_i18n::t!("bank.fetch_now"), "Fetch now");
    crate::i18n::Language::De.activate();
}

// ---------------------------------------------------------------------------- approval

fn approving(approval: ApprovalScript) -> Script {
    Script { approvals: vec![("921".into(), approval)], ..script() }
}

fn polls(banks: &ScriptedService) -> usize {
    count(&banks.calls(), |c| *c == Call::Poll)
}

// bank-connection: Approval in the banking app / Approved
#[gpui::test]
fn app_approval_continues_when_approved(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let wait = Duration::from_secs(3);
    let banks =
        service(approving(ApprovalScript::App { message: "Bitte freigeben".into(), automatic: true, wait, polls: 2 }));
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    assert!(cx.debug_bounds("approval-dialog").is_some());
    assert!(cx.debug_bounds("approval-message").is_some(), "the bank's message");
    cx.executor().advance_clock(wait);
    cx.run_until_parked();
    assert_eq!(polls(&banks), 1);
    assert!(cx.debug_bounds("approval-dialog").is_some(), "not approved yet");
    cx.executor().advance_clock(wait);
    cx.run_until_parked();
    assert_eq!(polls(&banks), 2);
    assert!(cx.debug_bounds("approval-dialog").is_none(), "the dialog closed by itself");
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
    assert_eq!(rows(&view, &cx)[0].new, 2);
}

// bank-connection: Approval in the banking app (no sooner than the bank allows)
#[gpui::test]
fn app_approval_respects_not_before(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let wait = Duration::from_secs(10);
    let banks = service(approving(ApprovalScript::App { message: String::new(), automatic: true, wait, polls: 1 }));
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    cx.executor().advance_clock(Duration::from_secs(9));
    cx.run_until_parked();
    assert_eq!(polls(&banks), 0, "too early");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(polls(&banks), 1);
}

// bank-connection: Approval in the banking app (where the bank forbids asking automatically)
#[gpui::test]
fn manual_poll_button_when_auto_polling_forbidden(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let wait = Duration::from_secs(2);
    let banks = service(approving(ApprovalScript::App { message: String::new(), automatic: false, wait, polls: 1 }));
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(polls(&banks), 0, "never by itself");
    click(&mut cx, "approval-manual");
    assert_eq!(polls(&banks), 1);
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
}

// bank-connection: Approval in the banking app / Not approved in time
#[gpui::test]
fn approval_timeout_is_reported(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let wait = Duration::from_secs(2);
    let banks = service(approving(ApprovalScript::AppTimeout { message: String::new(), wait }));
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    cx.executor().advance_clock(wait);
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
    let failure = view.read_with(&cx, |a, _| a.banks.last_failure.get(&ID).cloned()).unwrap();
    assert!(failure.contains("nicht rechtzeitig"), "{failure}");
    assert!(cx.debug_bounds("bank-failure-1").is_some());
    assert_eq!(count(&banks.calls(), |c| *c == Call::End), 1);
    assert!(store_read(&view, &cx, |s| s.transactions(None).unwrap().is_empty()));
}

/// A bank that asks for a TAN with the method the stored session chose.
fn tan_script(tan: &str, picture: Option<Picture>, flicker: Option<String>) -> Script {
    approving(ApprovalScript::Tan { message: "TAN eingeben".into(), tan: tan.into(), picture, flicker, attempts: 3 })
}

fn type_tan(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, tan: &str) {
    let input = view.read_with(cx, |a, _| a.banks.approval().and_then(|(_, v)| v.tan.clone())).unwrap();
    type_into(cx, &input, tan);
    cx.run_until_parked();
}

// bank-connection: Typed TAN / Correct TAN
#[gpui::test]
fn typed_tan_continues(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(tan_script("123456", None, None));
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    assert!(cx.debug_bounds("approval-tan").is_some());
    type_tan(&view, &mut cx, "123456");
    click(&mut cx, "approval-tan-submit");
    assert!(banks.calls().contains(&Call::Tan("123456".into())));
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
    assert_eq!(rows(&view, &cx)[0].new, 2);
}

// bank-connection: Typed TAN / Wrong TAN
#[gpui::test]
fn wrong_tan_shows_remaining_attempts(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(tan_script("123456", None, None));
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    type_tan(&view, &mut cx, "000000");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("approval-wrong").is_some());
    let (left, field) = view.read_with(&cx, |a, cx| {
        let (_, v) = a.banks.approval().unwrap();
        let left = match &v.approval {
            restgeld_fints::Approval::Tan { wrong, .. } => wrong.and_then(|w| w.attempts_left),
            restgeld_fints::Approval::App { .. } => None,
        };
        (left, v.tan.as_ref().unwrap().read(cx).text().to_owned())
    });
    assert_eq!((left, field.as_str()), (Some(2), ""), "two attempts remain and the field is empty again");
    assert!(rust_i18n::t!("approval.tan.attempts", n = 2).contains('2'));
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::GrayImage::from_fn(width, height, |x, y| image::Luma([if (x + y) % 2 == 0 { 0 } else { 255 }]));
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

// bank-connection: Picture to scan / photoTAN
#[gpui::test]
fn picture_challenge_shows_image(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let picture = Picture { mime: "image/png".into(), data: png(25, 25) };
    let (_f, view, mut cx) = open(connected(|_| {}), &service(tan_script("", Some(picture), None)), cx);
    fetch(&view, &mut cx);
    assert!(cx.debug_bounds("approval-picture").is_some());
    let shown = view.read_with(&cx, |a, _| match &a.banks.approval().unwrap().1.picture {
        Some(crate::banking::PictureView::Shown { width, height, .. }) => Some((*width, *height)),
        _ => None,
    });
    // Enlarged by the whole factor 12 (300 px), not stretched to the 320 px it could have.
    assert_eq!(shown, Some((300., 300.)));
    assert!(cx.debug_bounds("approval-tan").is_some(), "with the TAN field");
}

// bank-connection: Picture to scan (a format restgeld cannot show)
#[gpui::test]
fn unknown_picture_format_is_reported(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let picture = Picture { mime: "image/x-musterformat".into(), data: vec![1, 2, 3] };
    let (_f, view, mut cx) = open(connected(|_| {}), &service(tan_script("", Some(picture), None)), cx);
    fetch(&view, &mut cx);
    assert!(cx.debug_bounds("approval-picture-unknown").is_some());
    // A PNG that does not decode is no better.
    let broken = Picture { mime: "image/png".into(), data: vec![0; 16] };
    assert!(matches!(crate::banking::picture_view(&broken, 320.), crate::banking::PictureView::Unknown));
}

// bank-connection: Flicker code / chipTAN optical
#[gpui::test]
fn flicker_width_is_remembered(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let flicker = Some("0248A0120452019980812345678".to_owned());
    let (f, view, mut cx) = open(connected(|_| {}), &service(tan_script("", None, flicker)), cx);
    fetch(&view, &mut cx);
    assert!(cx.debug_bounds("approval-flicker").is_some());
    let frame = |cx: &VisualTestContext| view.read_with(cx, |a, _| a.banks.approval().unwrap().1.frame);
    let first = frame(&cx);
    let speed = view.read_with(&cx, |a, _| a.settings.flicker.speed);
    cx.executor().advance_clock(crate::motion::flicker_frame(speed));
    cx.run_until_parked();
    assert_ne!(frame(&cx), first, "the bars step on");
    click(&mut cx, "flicker-wider");
    let width = view.read_with(&cx, |a, _| a.settings.flicker.width);
    assert_eq!(width, crate::settings::FlickerPrefs::default().width + crate::settings::FlickerPrefs::WIDTH_STEP);
    assert_eq!(crate::settings::SettingsFile::new(&f.settings_path).load().flicker.width, width, "saved");
}

// bank-connection: PIN for one fetch / Ask every time
#[gpui::test]
fn fetch_asks_for_pin_each_time(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(script());
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    for round in 1..=2 {
        click(&mut cx, "bank-fetch-1");
        assert!(cx.debug_bounds("pin-prompt").is_some(), "round {round}");
        answer_pin(&view, &mut cx, "4711");
        assert_eq!(count(&banks.calls(), |c| matches!(c, Call::Connect { .. })), round);
    }
    // Cancelling the question cancels the fetch.
    click(&mut cx, "bank-fetch-1");
    click(&mut cx, "pin-prompt-cancel");
    assert_eq!(count(&banks.calls(), |c| matches!(c, Call::Connect { .. })), 2);
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none() && a.banks.queue.is_empty()));
}

// bank-connection: PIN rejected / PIN changed at the bank
#[gpui::test]
fn wrong_pin_deletes_remembered_pin_and_does_not_retry(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = encrypted(|s| {
        account(s, GIRO, "Girokonto");
        connect(s, &[reported(GIRO, "Girokonto", Some(FetchFormat::Camt))]);
        s.set_pin(ID, "1111").unwrap();
    });
    let banks = service(Script { pin: Some("2222".into()), ..script() });
    let (_f, view, mut cx) = open(f, &banks, cx);
    unlock(&view, &mut cx);
    view.update(&mut cx, |a, cx| a.fetch_now(ID, cx));
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.banks.pin_prompt.is_none()), "the remembered PIN is used");
    assert_eq!(count(&banks.calls(), |c| *c == Call::Open), 1, "one attempt only");
    assert_eq!(store_read(&view, &cx, |s| s.pin(ID).unwrap()), None, "the remembered PIN is gone");
    let failure = view.read_with(&cx, |a, _| a.banks.last_failure.get(&ID).cloned()).unwrap();
    assert!(failure.contains("nicht angenommen") && failure.contains("gelöscht"), "{failure}");
    // The next fetch asks for the PIN.
    view.update(&mut cx, |a, cx| a.fetch_now(ID, cx));
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.banks.pin_prompt.is_some()));
}

// bank-connection: PIN rejected (also when the bank rejects it while fetching an account)
#[gpui::test]
fn a_pin_rejected_while_fetching_an_account_is_forgotten(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = encrypted(|s| {
        account(s, GIRO, "Girokonto");
        connect(
            s,
            &[
                reported(GIRO, "Girokonto", Some(FetchFormat::Camt)),
                reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Mt940)),
            ],
        );
        s.select_account(ID, SAVINGS, true).unwrap();
        s.set_pin(ID, "4711").unwrap();
    });
    let mut s = script();
    s.accounts.push(savings(Err(BankError::PinRejected)));
    let banks = service(s);
    let (_f, view, mut cx) = open(f, &banks, cx);
    unlock(&view, &mut cx);
    view.update(&mut cx, |a, cx| a.fetch_now(ID, cx));
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
    assert_eq!(store_read(&view, &cx, |s| s.pin(ID).unwrap()), None, "the remembered PIN is gone");
    assert_eq!(count(&banks.calls(), |c| matches!(c, Call::Fetch { .. })), 2, "no retry");
    let failure = view.read_with(&cx, |a, _| a.banks.last_failure.get(&ID).cloned()).unwrap();
    assert!(failure.contains("nicht angenommen") && failure.contains("gelöscht"), "{failure}");
    // The account fetched before is stored.
    let giro = store_read(&view, &cx, |s| s.account_by_identifier(GIRO).unwrap().unwrap().id);
    assert_eq!(store_read(&view, &cx, |s| s.transactions(Some(giro)).unwrap().len()), 2);
}

// ---------------------------------------------------------------------------- fetching

// add-fints-sync design D7: a login name the bank assigns anew is stored
#[gpui::test]
fn login_name_assigned_by_the_bank_is_adopted(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(Script { new_login_name: Some("mustermann-neu".into()), ..script() });
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    assert_eq!(store_read(&view, &cx, |s| s.connections().unwrap()[0].login_name.clone()), "mustermann-neu");
}

// bank-sync: Fetch now (unavailable while one runs)
#[gpui::test]
fn fetch_now_is_disabled_while_running(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(approving(ApprovalScript::App {
        message: String::new(),
        automatic: false,
        wait: Duration::ZERO,
        polls: 1,
    }));
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    assert!(cx.debug_bounds("bank-fetch-1").is_none());
    assert!(cx.debug_bounds("bank-cancel-1").is_some());
    view.update(&mut cx, |a, cx| a.fetch_now(ID, cx));
    cx.run_until_parked();
    assert_eq!(count(&banks.calls(), |c| matches!(c, Call::Connect { .. })), 1);
    assert!(view.read_with(&cx, |a, _| a.banks.pin_prompt.is_none()));
}

// bank-sync: Progress and cancel / Cancel while waiting for approval
#[gpui::test]
fn cancel_ends_the_dialog_and_stores_nothing_of_the_account(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let manual = ApprovalScript::App { message: String::new(), automatic: false, wait: Duration::ZERO, polls: 1 };
    let banks = service(Script { approve_fetch: true, ..approving(manual) });
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    // The opening is approved; the fetch of the account waits for its own approval.
    click(&mut cx, "approval-manual");
    assert!(banks.calls().iter().any(|c| matches!(c, Call::Fetch { .. })));
    assert!(cx.debug_bounds("approval-dialog").is_some());
    click(&mut cx, "approval-cancel");
    let calls = banks.calls();
    assert!(calls.contains(&Call::Cancel) && calls.last() == Some(&Call::End), "{calls:?}");
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
    assert!(store_read(&view, &cx, |s| s.transactions(None).unwrap().is_empty()));
    assert_eq!(
        store_read(&view, &cx, |s| s.connections().unwrap()[0].last_fetch_outcome.clone()).as_deref(),
        Some("cancelled")
    );
    assert!(cx.debug_bounds("bank-failure-1").is_some(), "the card says it was cancelled");
}

/// The checking account and the savings account (MT940, not in restgeld yet) ticked.
fn two_accounts() -> Fixture {
    connected(|s| {
        s.report_accounts(ID, &[reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Mt940))]).unwrap();
        s.select_account(ID, SAVINGS, true).unwrap();
    })
}

fn savings_bookings() -> Vec<TransactionData> {
    vec![booking(day(1), 500_000, "Erika Mustermann", "Einzahlung"), booking(day(14), 410, "Musterbank eG", "Zinsen")]
}

// bank-sync: Dialogs are ended / Failure in the middle; Atomic per account / One account fails
#[gpui::test]
fn dialog_is_ended_after_a_failure(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let refused = Err(BankError::Bank { code: "9010".into(), message: "Auftrag abgelehnt".into() });
    let mut s = script();
    s.accounts.push(savings(refused.clone()));
    let banks = service(s);
    let (_f, view, mut cx) = open(two_accounts(), &banks, cx);
    fetch(&view, &mut cx);
    let calls = banks.calls();
    assert_eq!(count(&calls, |c| *c == Call::End), 1);
    assert_eq!(calls.last(), Some(&Call::End), "ended before the result: {calls:?}");
    let rows = rows(&view, &cx);
    assert_eq!(rows.len(), 2);
    assert!(rows[0].errors.is_empty() && rows[0].new == 2, "{:?}", rows[0]);
    assert!(rows[1].errors[0].contains("9010") && rows[1].errors[0].contains("Auftrag abgelehnt"), "{:?}", rows[1]);
    assert_eq!(
        store_read(&view, &cx, |s| s.connections().unwrap()[0].last_fetch_outcome.clone()).as_deref(),
        Some("partial")
    );
}

// bank-sync: Atomic per account / One account fails
#[gpui::test]
fn one_account_failing_keeps_the_other(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut s = script();
    s.accounts.push(savings(Err(BankError::Incomplete)));
    let (_f, view, mut cx) = open(two_accounts(), &service(s), cx);
    fetch(&view, &mut cx);
    let giro = store_read(&view, &cx, |s| s.account_by_identifier(GIRO).unwrap().unwrap().id);
    assert_eq!(store_read(&view, &cx, |s| s.transactions(Some(giro)).unwrap().len()), 2);
    assert!(store_read(&view, &cx, |s| s.account_by_identifier(SAVINGS).unwrap()).is_none(), "nothing of the other");
}

// bank-sync: Statement format / Bank adds CAMT later
#[gpui::test]
fn mt940_account_stays_mt940(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        let id = account(s, SAVINGS, "Tagesgeld");
        s.report_accounts(ID, &[reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Camt))]).unwrap();
        s.select_account(ID, SAVINGS, true).unwrap();
        let first = [booking(day(1), 500_000, "Erika Mustermann", "Einzahlung")];
        fetched_before(s, id, SAVINGS, FetchFormat::Mt940, &first);
    });
    let mut s = script();
    s.accounts.push(ScriptedAccount {
        account: bank_account(SAVINGS, "Tagesgeld", Some(Format::Camt)),
        ..savings(Ok(Fetched::Mt940 { booked: savings_bookings(), pending: 0 }))
    });
    let banks = service(s);
    let (_f, view, mut cx) = open(f, &banks, cx);
    fetch(&view, &mut cx);
    let asked: Vec<Format> = banks
        .calls()
        .iter()
        .filter_map(|c| match c {
            Call::Fetch { identifier, format, .. } if identifier == SAVINGS => Some(*format),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [Format::Mt940]);
    assert!(rows(&view, &cx).iter().all(|r| r.errors.is_empty()));
}

// bank-sync: Statement format (the bank no longer offers the account's format)
#[gpui::test]
fn dropped_format_fails_the_account(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        let giro = s.account_by_identifier(GIRO).unwrap().unwrap().id;
        fetched_before(s, giro, GIRO, FetchFormat::Camt, &giro_bookings());
    });
    let mut s = script();
    s.accounts[0].account.format = Some(Format::Mt940);
    let banks = service(s);
    let (_f, view, mut cx) = open(f, &banks, cx);
    fetch(&view, &mut cx);
    assert!(!banks.calls().iter().any(|c| matches!(c, Call::Fetch { .. })), "nothing asked");
    let row = rows(&view, &cx).remove(0);
    assert!(row.errors[0].contains("Format"), "{row:?}");
    // statement-import: Problem report / Failed fetch (the bank card has the error log)
    assert!(view.read_with(&cx, |a, _| a.import.report()).is_none());
}

// bank-sync: Complete or failed / One part unreadable
#[gpui::test]
fn unparsable_camt_document_fails_the_account(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut s = script();
    let good = camt(GIRO, &giro_bookings(), None);
    s.accounts[0].fetched =
        Ok(Fetched::Camt { booked: vec![good.clone(), b"<Document><broken".to_vec(), good], pending: vec![] });
    let (_f, view, mut cx) = open(connected(|_| {}), &service(s), cx);
    fetch(&view, &mut cx);
    let row = rows(&view, &cx).remove(0);
    assert!(row.errors[0].contains("nicht vollständig"), "{row:?}");
    assert!(store_read(&view, &cx, |s| s.transactions(None).unwrap().is_empty()), "none of the three parts");
}

// bank-sync: Same import as files / New account from the bank
#[gpui::test]
fn fetched_account_goes_through_new_account_dialog(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut s = script();
    s.accounts.push(savings(Ok(Fetched::Mt940 { booked: savings_bookings(), pending: 1 })));
    let (_f, view, mut cx) = open(two_accounts(), &service(s), cx);
    fetch(&view, &mut cx);
    let name = view.read_with(&cx, |a, cx| a.import.asking.as_ref().map(|d| d.name.read(cx).text().to_owned()));
    assert_eq!(name.as_deref(), Some("Tagesgeld"), "prefilled from the bank's name");
    // The bank's name stays when the kind changes.
    view.update(&mut cx, |a, cx| a.set_draft_kind(AccountKind::Other, cx));
    click(&mut cx, "new-account-ok");
    let savings = store_read(&view, &cx, |s| s.account_by_identifier(SAVINGS).unwrap().unwrap());
    assert_eq!((savings.name.as_str(), savings.kind), ("Tagesgeld", AccountKind::Other));
    assert_eq!(store_read(&view, &cx, |s| s.fetched_as(savings.id).unwrap()), Some(FetchFormat::Mt940));
    assert_eq!(store_read(&view, &cx, |s| s.transactions(Some(savings.id)).unwrap().len()), 2);
    // Balance asked from the bank, as MT940 carries none.
    let balance = store_read(&view, &cx, |s| s.current_balance(savings.id).unwrap().unwrap());
    assert_eq!((balance.amount.cents(), balance.date), (520_000, day(14)));
    let row = rows(&view, &cx).into_iter().find(|r| r.accounts == ["Tagesgeld"]).unwrap();
    assert_eq!((row.new, row.pending_skipped), (2, 1));
}

/// The summary of the result line of the savings account.
fn savings_line(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> String {
    let row = rows(view, cx).into_iter().find(|r| r.accounts == ["Tagesgeld"]).expect("its line");
    RestgeldApp::result_summary(&row).to_string()
}

// bank-sync: Fetch result (a new account's line waits for the new-account dialog)
#[gpui::test]
fn a_fetched_new_accounts_line_waits_for_the_dialog(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut s = script();
    s.accounts.push(savings(Ok(Fetched::Mt940 { booked: savings_bookings(), pending: 0 })));
    let (_f, view, mut cx) = open(two_accounts(), &service(s), cx);
    fetch(&view, &mut cx);
    assert!(view.read_with(&cx, |a, _| a.import.asking.is_some()));
    assert_eq!(savings_line(&view, &cx), "Neue Konten warten");
    click(&mut cx, "new-account-cancel");
    assert_eq!(savings_line(&view, &cx), "Konto nicht angelegt, nichts übernommen");
    // Fetched again and added: the real counts.
    fetch(&view, &mut cx);
    assert_eq!(savings_line(&view, &cx), "Neue Konten warten");
    click(&mut cx, "new-account-ok");
    assert_eq!(savings_line(&view, &cx), "2 Umsätze, 2 neu, 0 schon vorhanden");
}

// bank-sync: Same import as files (a document of another account is refused)
#[gpui::test]
fn document_of_another_account_is_refused(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut s = script();
    s.accounts[0].fetched = Ok(Fetched::Camt { booked: vec![camt(SAVINGS, &giro_bookings(), None)], pending: vec![] });
    let (_f, view, mut cx) = open(connected(|_| {}), &service(s), cx);
    fetch(&view, &mut cx);
    let row = rows(&view, &cx).remove(0);
    assert!(row.errors[0].contains("anderen Kontos"), "{row:?}");
    assert!(store_read(&view, &cx, |s| s.transactions(None).unwrap().is_empty()));
}

// bank-sync: MT940 bookings (linking, detection and forecast run as after a file import)
#[gpui::test]
fn mt940_fetch_runs_linking_and_detection(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut giro = giro_bookings();
    let mut to_savings = booking(day(13), -20_000, "Erika Mustermann", "Umbuchung");
    to_savings.counterparty_iban = Some(SAVINGS.into());
    giro.push(to_savings);
    let mut from_giro = booking(day(13), 20_000, "Erika Mustermann", "Umbuchung");
    from_giro.counterparty_iban = Some(GIRO.into());
    let mut s = script();
    s.accounts[0].fetched =
        Ok(Fetched::Camt { booked: vec![camt(GIRO, &giro, Some((day(14), 100_000)))], pending: vec![] });
    s.accounts.push(savings(Ok(Fetched::Mt940 { booked: vec![from_giro], pending: 0 })));
    let f = connected(|s| {
        account(s, SAVINGS, "Tagesgeld");
        s.report_accounts(ID, &[reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Mt940))]).unwrap();
        s.select_account(ID, SAVINGS, true).unwrap();
    });
    let (_f, view, mut cx) = open(f, &service(s), cx);
    fetch(&view, &mut cx);
    assert_eq!(view.read_with(&cx, |a, _| a.import.transfers_linked), 1);
    // The screens' data was read anew and the analysis recomputed with it.
    assert_eq!(view.read_with(&cx, |a, _| a.ledger.transactions.len()), 4);
    assert!(view.read_with(&cx, |a, _| a.analysis.forecast.is_some()));
}

// bank-sync: Balance after fetch / Balance in the statements
#[gpui::test]
fn balance_from_statements(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(script());
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    assert!(!banks.calls().iter().any(|c| matches!(c, Call::Balance(_))), "not asked");
    let giro = store_read(&view, &cx, |s| s.account_by_identifier(GIRO).unwrap().unwrap().id);
    let balance = store_read(&view, &cx, |s| s.current_balance(giro).unwrap().unwrap());
    assert_eq!((balance.amount.cents(), balance.date), (197_743, day(14)));
}

// bank-sync: Balance after fetch / No balance in the statements
#[gpui::test]
fn balance_asked_when_statements_have_none(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut s = script();
    s.accounts[0].fetched = Ok(Fetched::Camt { booked: vec![camt(GIRO, &giro_bookings(), None)], pending: vec![] });
    s.accounts[0].balance =
        Ok(Some(restgeld_fints::Balance { cents: 197_743, currency: "EUR".into(), date: Some(day(14)) }));
    let banks = service(s);
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    assert!(banks.calls().contains(&Call::Balance(GIRO.into())));
    let giro = store_read(&view, &cx, |s| s.account_by_identifier(GIRO).unwrap().unwrap().id);
    let balance = store_read(&view, &cx, |s| s.current_balance(giro).unwrap().unwrap());
    assert_eq!((balance.amount.cents(), balance.date), (197_743, day(14)));
}

// bank-sync: Balance after fetch (a balance that is no whole number of cents fails the account;
// the adapter turns it into `Incomplete`, see `balance_with_a_fraction_of_a_cent_is_refused`)
#[gpui::test]
fn fractional_cent_balance_fails_the_account(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut s = script();
    s.accounts[0].fetched = Ok(Fetched::Camt { booked: vec![camt(GIRO, &giro_bookings(), None)], pending: vec![] });
    s.accounts[0].balance = Err(BankError::Incomplete);
    let (_f, view, mut cx) = open(connected(|_| {}), &service(s), cx);
    fetch(&view, &mut cx);
    assert!(rows(&view, &cx)[0].errors[0].contains("nicht vollständig"));
    assert!(store_read(&view, &cx, |s| s.transactions(None).unwrap().is_empty()), "statements and balance together");
}

// bank-sync: Progress and cancel / Slow bank
#[gpui::test]
fn progress_steps_are_shown(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let manual = ApprovalScript::App { message: String::new(), automatic: false, wait: Duration::ZERO, polls: 1 };
    let (_f, view, mut cx) = open(connected(|_| {}), &service(approving(manual)), cx);
    fetch(&view, &mut cx);
    assert_eq!(view.read_with(&cx, |a, _| a.banks.run.as_ref().map(|r| r.phase)), Some(Phase::Approval));
    assert!(cx.debug_bounds("bank-status-1").is_some());
    // Every screen stays usable meanwhile.
    view.update(&mut cx, |a, cx| a.select(Tab::Transactions, cx));
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Transactions);
    view.update(&mut cx, |a, cx| a.poll_approval(crate::banking::Job::Fetch(ID), cx));
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
    // The texts of every step, in both languages.
    for language in [crate::i18n::Language::De, crate::i18n::Language::En] {
        language.activate();
        for key in ["bank.step.connecting", "bank.step.approval", "bank.step.ending", "bank.step.storing"] {
            assert!(!rust_i18n::t!(key).contains("bank.step"));
        }
        assert!(rust_i18n::t!("bank.step.fetching", n = 1, total = 2).contains('2'));
    }
    crate::i18n::Language::De.activate();
}

// bank-sync: Fetch result / Result line
#[gpui::test]
fn result_line_per_account(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        account(s, SAVINGS, "Tagesgeld");
        s.report_accounts(ID, &[reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Mt940))]).unwrap();
        s.select_account(ID, SAVINGS, true).unwrap();
    });
    let mut s = script();
    s.accounts.push(savings(Ok(Fetched::Mt940 { booked: savings_bookings(), pending: 0 })));
    let (_f, view, mut cx) = open(f, &service(s), cx);
    fetch(&view, &mut cx);
    let rows = rows(&view, &cx);
    let lines: Vec<_> = rows.iter().map(|r| (r.name.as_str(), r.accounts.clone(), r.read, r.new, r.fetched)).collect();
    assert_eq!(
        lines,
        [
            ("Musterbank eG", vec!["Girokonto".to_owned()], 2, 2, true),
            ("Musterbank eG", vec!["Tagesgeld".to_owned()], 2, 2, true)
        ]
    );
    assert_eq!(RestgeldApp::result_summary(&rows[0]).to_string(), "2 Umsätze, 2 neu, 0 schon vorhanden");
    // The account card says where its last import came from.
    let giro = store_read(&view, &cx, |s| s.account_by_identifier(GIRO).unwrap().unwrap().id);
    assert!(view.read_with(&cx, |a, _| a.ledger.last_import(giro).unwrap().from_bank));
    // A second fetch adds nothing.
    fetch(&view, &mut cx);
    assert!(rows_new(&view, &cx).iter().all(|n| *n == 0));
}

fn rows_new(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> Vec<usize> {
    rows(view, cx).iter().map(|r| r.new).collect()
}

/// The periods the fetches so far asked the bank for.
fn fetch_periods(banks: &ScriptedService) -> Vec<restgeld_fints::Period> {
    banks
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Fetch { period, .. } => Some(period),
            _ => None,
        })
        .collect()
}

// bank-sync: Fetch period / Later fetch (counted from the app's date, noted with the bookings)
#[gpui::test]
fn the_fetch_of_an_account_is_noted_on_the_apps_date(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(script());
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    let at = store_read(&view, &cx, |s| s.connection_accounts(ID).unwrap()[0].last_fetch_at.clone()).unwrap();
    assert!(at.starts_with("2026-12-15T"), "{at}");
    fetch(&view, &mut cx);
    assert_eq!(fetch_periods(&banks)[1].from, Some(day(1)), "14 days before the app's today");
}

// bank-sync: Either fetch or files for MT940 accounts / Start over from the bank
#[gpui::test]
fn deleting_an_account_starts_it_over_from_the_bank(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(script());
    let (_f, view, mut cx) = open(connected(|_| {}), &banks, cx);
    fetch(&view, &mut cx);
    let giro = store_read(&view, &cx, |s| s.account_by_identifier(GIRO).unwrap().unwrap().id);
    view.update(&mut cx, |a, cx| a.delete_account(giro, cx));
    cx.run_until_parked();
    let listed = store_read(&view, &cx, |s| s.connection_accounts(ID).unwrap()).remove(0);
    assert_eq!((listed.selected, listed.last_fetch_at), (false, None), "unticked, its fetches forgotten");
    // Ticked again, the next fetch asks for everything the bank keeps and creates the account anew.
    view.update(&mut cx, |a, cx| a.select_bank_account(ID, GIRO, true, cx));
    fetch(&view, &mut cx);
    let periods = fetch_periods(&banks);
    assert_eq!(periods.len(), 2);
    assert_eq!(periods[1].from, None, "a first fetch again");
    click(&mut cx, "new-account-ok");
    let giro = store_read(&view, &cx, |s| s.account_by_identifier(GIRO).unwrap()).expect("created anew");
    assert_eq!(store_read(&view, &cx, |s| s.transactions(Some(giro.id)).unwrap().len()), 2);
}

// currency: Import in the app's currency (a fetch for an account of another currency fails)
#[gpui::test]
fn fetched_account_in_another_currency_counts_as_failed(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = Fixture::seeded(|s| {
        s.create_account(&NewAccount {
            identifier: GIRO.into(),
            name: "Girokonto".into(),
            kind: AccountKind::Checking,
            settlement_account: None,
            currency: Currency::from_code("USD").unwrap(),
        })
        .unwrap();
        connect(s, &[reported(GIRO, "Girokonto", Some(FetchFormat::Camt))]);
    });
    let (_f, view, mut cx) = open(f, &service(script()), cx);
    fetch(&view, &mut cx);
    let row = rows(&view, &cx).remove(0);
    let wanted = rust_i18n::t!(
        "import.fetch_account_currency",
        account = "Girokonto",
        account_currency = "USD",
        currency = "EUR"
    );
    assert_eq!(row.errors, [wanted.to_string()]);
    assert!(!wanted.contains("%{") && !wanted.starts_with(':'), "{wanted}");
    assert!(store_read(&view, &cx, |s| s.transactions(None).unwrap().is_empty()));
    assert_eq!(
        store_read(&view, &cx, |s| s.connections().unwrap()[0].last_fetch_outcome.clone()).as_deref(),
        Some("partial")
    );
    assert!(cx.debug_bounds("bank-copy-log-1").is_some());
    crate::i18n::Language::En.activate();
    let english =
        rust_i18n::t!("import.fetch_account_currency", account = "Giro", account_currency = "USD", currency = "EUR");
    assert!(english.contains("USD") && english.contains("EUR") && !english.contains("%{"), "{english}");
    crate::i18n::Language::De.activate();
}

// bank-sync: Fetch now / Fetch all
#[gpui::test]
fn fetch_all_runs_connections_in_turn(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = connected(|s| {
        let other = s.add_connection(OTHER_BLZ, "Sparkasse Musterstadt", "musterfrau").unwrap();
        s.report_accounts(other, &[reported(GIRO, "Girokonto", Some(FetchFormat::Camt))]).unwrap();
        s.select_account(other, GIRO, true).unwrap();
        s.set_session(other, Some(&ScriptedService::session(OTHER_BLZ, "921"))).unwrap();
    });
    let refused = Script { open_error: Some(BankError::Unreachable), ..script() };
    let banks =
        ScriptedService::new().bank(BLZ, "Musterbank eG", refused).bank(OTHER_BLZ, "Sparkasse Musterstadt", script());
    let (_f, view, mut cx) = open(f, &banks, cx);
    click(&mut cx, "bank-fetch-all");
    answer_pin(&view, &mut cx, "4711");
    answer_pin(&view, &mut cx, "0815");
    let connects: Vec<String> = banks
        .calls()
        .iter()
        .filter_map(|c| match c {
            Call::Connect { blz, .. } => Some(blz.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(connects, [BLZ, OTHER_BLZ], "one after the other, whatever the first one's outcome");
    let calls = banks.calls();
    let first_end = calls.iter().position(|c| *c == Call::End).unwrap();
    let second_connect = calls.iter().rposition(|c| matches!(c, Call::Connect { .. })).unwrap();
    assert!(first_end < second_connect, "{calls:?}");
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none() && a.banks.queue.is_empty()));
}

// ---------------------------------------------------------------------------- start and settings

fn remembered(with_second: bool) -> Fixture {
    encrypted(move |s| {
        account(s, GIRO, "Girokonto");
        connect(s, &[reported(GIRO, "Girokonto", Some(FetchFormat::Camt))]);
        s.set_pin(ID, "4711").unwrap();
        if with_second {
            let other = s.add_connection(OTHER_BLZ, "Sparkasse Musterstadt", "musterfrau").unwrap();
            s.report_accounts(other, &[reported(GIRO, "Girokonto", Some(FetchFormat::Camt))]).unwrap();
        }
    })
}

// bank-sync: Fetch at start / Default
#[gpui::test]
fn fetch_at_start_is_off_by_default(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(script());
    let (_f, view, mut cx) = open(remembered(false), &banks, cx);
    unlock(&view, &mut cx);
    assert_eq!(banks.calls(), []);
    assert!(!crate::settings::Settings::default().fetch_at_start);
}

// bank-sync: Fetch at start (connections without a remembered PIN are skipped)
#[gpui::test]
fn fetch_at_start_skips_connections_without_pin(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks =
        ScriptedService::new().bank(BLZ, "Musterbank eG", script()).bank(OTHER_BLZ, "Sparkasse Musterstadt", script());
    let mut f = remembered(true);
    f.settings.fetch_at_start = true;
    let (_f, view, mut cx) = open(f, &banks, cx);
    unlock(&view, &mut cx);
    let connects = count(&banks.calls(), |c| matches!(c, Call::Connect { .. }));
    assert_eq!(connects, 1);
    assert!(banks.calls().contains(&Call::Connect {
        blz: BLZ.into(),
        login_name: "mustermann".into(),
        with_session: true
    }));
    assert!(view.read_with(&cx, |a, _| a.banks.pin_prompt.is_none()), "never a dialog by itself");
}

// bank-sync: Fetch at start / Approval needed at start
#[gpui::test]
fn approval_at_start_is_a_notice(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let manual = ApprovalScript::App { message: String::new(), automatic: false, wait: Duration::ZERO, polls: 1 };
    let mut f = remembered(false);
    f.settings.fetch_at_start = true;
    let (_f, view, mut cx) = open(f, &service(approving(manual)), cx);
    unlock(&view, &mut cx);
    assert!(cx.debug_bounds("bank-approval-notice").is_some());
    assert!(cx.debug_bounds("approval-dialog").is_none(), "no dialog by itself");
    // The notice stands above every screen.
    view.update(&mut cx, |a, cx| a.select(Tab::Overview, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("bank-approval-notice").is_some());
    click(&mut cx, "bank-approve-notice");
    assert!(cx.debug_bounds("approval-dialog").is_some());
    click(&mut cx, "approval-manual");
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
}

/// An encrypted database with the checking account; the savings account is ticked but not in
/// restgeld yet, the PIN is remembered and fetching at start is on.
fn new_account_at_start() -> Fixture {
    let mut f = encrypted(|s| {
        account(s, GIRO, "Girokonto");
        connect(
            s,
            &[
                reported(GIRO, "Girokonto", Some(FetchFormat::Camt)),
                reported(SAVINGS, "Tagesgeld", Some(FetchFormat::Mt940)),
            ],
        );
        s.select_account(ID, SAVINGS, true).unwrap();
        s.set_pin(ID, "4711").unwrap();
    });
    f.settings.fetch_at_start = true;
    f
}

/// The bank of [`script`] with the savings account as MT940.
fn with_savings() -> ScriptedService {
    let mut s = script();
    s.accounts.push(savings(Ok(Fetched::Mt940 { booked: savings_bookings(), pending: 0 })));
    service(s)
}

const NEW_ACCOUNTS: &str = "bank-new-accounts-notice-1";

// bank-sync: Fetch at start (never a dialog by itself: new accounts wait apart for a click on a
// notice, and the import of the others ends as usual)
#[gpui::test]
fn fetch_at_start_parks_new_accounts_until_added(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(new_account_at_start(), &with_savings(), cx);
    unlock(&view, &mut cx);
    assert!(view.read_with(&cx, |a, _| a.import.asking.is_none()), "no dialog by itself");
    assert!(cx.debug_bounds("new-account-ok").is_none());
    assert!(cx.debug_bounds(NEW_ACCOUNTS).is_some());
    let text = rust_i18n::t!("bank.notice.new_accounts", bank = "Musterbank eG");
    assert_eq!(text, "Der Abruf beim Start hat neue Konten bei Musterbank eG gefunden.");
    // The fetch and its import ended as usual; the known account's bookings show.
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none() && !a.import.running && !a.database_in_use()));
    assert_eq!(view.read_with(&cx, |a, _| a.ledger.transactions.len()), 2);
    assert_eq!(store_read(&view, &cx, |s| s.connections().unwrap()[0].last_fetch_outcome.clone()).as_deref(), Some(""));
    assert!(cx.debug_bounds("bank-failure-1").is_none());
    let waiting = rows(&view, &cx).into_iter().find(|r| r.accounts == ["Tagesgeld"]).unwrap();
    assert_eq!(RestgeldApp::result_summary(&waiting).to_string(), "Neue Konten warten");

    // A file import runs meanwhile, and the notice stays.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.xml");
    std::fs::write(&file, camt(GIRO, &[booking(day(14), -1_250, "Bäckerei Muster", "Brötchen")], None)).unwrap();
    cx.executor().allow_parking();
    view.update(&mut cx, |a, cx| a.import_paths(vec![file], cx));
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| !a.import.running));
    assert_eq!(view.read_with(&cx, |a, _| a.ledger.transactions.len()), 3);
    // The notice stands above every screen.
    view.update(&mut cx, |a, cx| a.select(Tab::Overview, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(NEW_ACCOUNTS).is_some());

    click(&mut cx, "bank-new-accounts-add-1");
    let name = view.read_with(&cx, |a, cx| a.import.asking.as_ref().map(|d| d.name.read(cx).text().to_owned()));
    assert_eq!(name.as_deref(), Some("Tagesgeld"), "the click opens the new-account dialog");
    assert!(cx.debug_bounds(NEW_ACCOUNTS).is_none());
    click(&mut cx, "new-account-ok");
    let savings = store_read(&view, &cx, |s| s.account_by_identifier(SAVINGS).unwrap()).expect("created");
    assert_eq!(store_read(&view, &cx, |s| s.transactions(Some(savings.id)).unwrap().len()), 2);
    assert!(view.read_with(&cx, |a, _| !a.import.running && a.banks.parked.is_empty()));
    let row = rows(&view, &cx).into_iter().find(|r| r.accounts == ["Tagesgeld"]).unwrap();
    assert_eq!((row.new, row.waiting), (2, None));
    // Noted with the time of the fetch at start: the next fetch counts from it.
    let listed = store_read(&view, &cx, |s| s.connection_accounts(ID).unwrap()).remove(1);
    assert!(listed.last_fetch_at.is_some_and(|at| at.starts_with("2026-12-15T")));

    crate::i18n::Language::En.activate();
    assert_eq!(
        rust_i18n::t!("bank.notice.new_accounts", bank = "Musterbank eG"),
        "The fetch at start found new accounts at Musterbank eG."
    );
    assert_eq!(rust_i18n::t!("bank.notice.new_accounts.button"), "Add");
    assert_eq!(RestgeldApp::result_summary(&waiting).to_string(), "New accounts waiting");
    crate::i18n::Language::De.activate();
    assert_eq!(rust_i18n::t!("bank.notice.new_accounts.button"), "Hinzufügen");
}

// bank-sync: Fetch at start (the connection's next fetch brings parked new accounts again)
#[gpui::test]
fn the_next_fetch_drops_parked_new_accounts(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = with_savings();
    let (_f, view, mut cx) = open(new_account_at_start(), &banks, cx);
    unlock(&view, &mut cx);
    assert!(cx.debug_bounds(NEW_ACCOUNTS).is_some());
    view.update(&mut cx, |a, cx| a.fetch_now(ID, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds(NEW_ACCOUNTS).is_none());
    assert!(view.read_with(&cx, |a, _| a.banks.parked.is_empty()));
    // Not at start, the fetch asks for the account it brought again, as a first fetch of it.
    let asked: Vec<_> = banks
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Fetch { identifier, period, .. } if identifier == SAVINGS => Some(period.from),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [None, None]);
    let name = view.read_with(&cx, |a, cx| a.import.asking.as_ref().map(|d| d.name.read(cx).text().to_owned()));
    assert_eq!(name.as_deref(), Some("Tagesgeld"));
    click(&mut cx, "new-account-ok");
    let savings = store_read(&view, &cx, |s| s.account_by_identifier(SAVINGS).unwrap()).expect("created");
    assert_eq!(store_read(&view, &cx, |s| s.transactions(Some(savings.id)).unwrap().len()), 2);
}

// bank-sync: Fetch at start ("Add" waits while an import runs)
#[gpui::test]
fn adding_parked_accounts_waits_for_a_running_import(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(new_account_at_start(), &with_savings(), cx);
    unlock(&view, &mut cx);
    // A file of an account restgeld does not know: its import waits for the new-account answer.
    let mut inputs = restgeld_camt::Inputs::default();
    let other = "DE00123456780000000003";
    restgeld_camt::add_bytes(&mut inputs, "export.xml".into(), &camt(other, &giro_bookings(), None));
    view.update(&mut cx, |a, cx| a.import_inputs(inputs, cx));
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.import.running));
    view.update(&mut cx, |a, cx| a.add_new_accounts(ID, cx));
    assert!(view.read_with(&cx, |a, _| a.banks.parked.len() == 1), "kept for later");
    click(&mut cx, "new-account-cancel");
    click(&mut cx, "bank-new-accounts-add-1");
    let name = view.read_with(&cx, |a, cx| a.import.asking.as_ref().map(|d| d.name.read(cx).text().to_owned()));
    assert_eq!(name.as_deref(), Some("Tagesgeld"));
}

/// The note under the buttons of Settings, Security while they are disabled.
fn security_busy(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("sec-busy").is_some()
}

/// Opens the form to encrypt or change the password, types the password twice and submits.
fn submit_password_form(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, form: crate::app::SecurityForm) {
    view.update(cx, |a, cx| a.open_security_form(form, cx));
    let (pw1, pw2) = view.read_with(cx, |a, _| (a.pw1.clone(), a.pw2.clone()));
    pw1.update(cx, |i, cx| i.set_text("anderes-geheim", cx));
    pw2.update(cx, |i, cx| i.set_text("anderes-geheim", cx));
    view.update(cx, RestgeldApp::submit_security_form);
    cx.run_until_parked();
}

// bank-sync: Progress and cancel (the database stays as it is while a fetch runs; Settings,
// Security says why its buttons wait)
#[gpui::test]
fn encryption_waits_while_a_fetch_runs(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let manual = ApprovalScript::App { message: String::new(), automatic: false, wait: Duration::ZERO, polls: 1 };
    let mut f = remembered(false);
    f.settings.fetch_at_start = true;
    let (_f, view, mut cx) = open(f, &service(approving(manual)), cx);
    unlock(&view, &mut cx);
    // The fetch at start waits for its approval, without a dialog over the window.
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_some()));
    view.update(&mut cx, |a, cx| a.select(Tab::Settings, cx));
    cx.run_until_parked();
    assert!(security_busy(&mut cx));
    let note = rust_i18n::t!("security.busy");
    assert_eq!(note, "Während ein Abruf oder Import läuft, lässt sich die Verschlüsselung nicht ändern.");
    click(&mut cx, "sec-change");
    assert_eq!(view.read_with(&cx, |a, _| a.security_form), crate::app::SecurityForm::None, "disabled");
    // Refused also without the button.
    submit_password_form(&view, &mut cx, crate::app::SecurityForm::ChangePassword);
    assert_eq!(view.read_with(&cx, |a, _| a.gate().clone()), Gate::Ready);
    assert!(view.read_with(&cx, |a, _| a.store.is_some() && a.banks.run.is_some()));
    assert!(cx.debug_bounds("sec-save").is_some() && cx.debug_bounds("sec-notice").is_none());
    // Once the fetch has ended, the form works again.
    click(&mut cx, "bank-approve-notice");
    click(&mut cx, "approval-manual");
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()));
    assert!(!security_busy(&mut cx));
    click(&mut cx, "sec-save");
    assert!(cx.debug_bounds("sec-notice").is_some(), "the password was changed");
    crate::i18n::Language::En.activate();
    assert_eq!(rust_i18n::t!("security.busy"), "Encryption can't be changed while a fetch or import is running.");
    crate::i18n::Language::De.activate();
}

// bank-sync: Progress and cancel (encrypting is refused while a fetch is on its way)
#[gpui::test(iterations = 10)]
fn encrypting_while_a_fetch_is_on_its_way_is_refused(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(connected(|_| {}), &service(script()), cx);
    view.update(&mut cx, |a, cx| a.fetch_now(ID, cx));
    let input = view.read_with(&cx, |a, _| a.banks.pin_prompt.as_ref().map(|p| p.input.clone())).unwrap();
    input.update(&mut cx, |i, cx| i.set_text("4711", cx));
    view.update(&mut cx, RestgeldApp::submit_pin);
    submit_password_form(&view, &mut cx, crate::app::SecurityForm::Encrypt);
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none() && !a.import.running), "the fetch ended");
    assert!(!store_read(&view, &cx, Store::is_encrypted), "refused");
    assert_eq!(store_read(&view, &cx, |s| s.transactions(None).unwrap().len()), 2);
}

// bank-sync: Same import as files (the database stays as it is while an import runs)
#[gpui::test]
fn encryption_waits_while_an_import_runs(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &service(script()), cx);
    let mut inputs = restgeld_camt::Inputs::default();
    restgeld_camt::add_bytes(&mut inputs, "export.xml".into(), &camt(GIRO, &giro_bookings(), None));
    view.update(&mut cx, |a, cx| a.import_inputs(inputs, cx));
    cx.run_until_parked();
    // The import waits for the new-account answer.
    assert!(view.read_with(&cx, |a, _| a.import.asking.is_some() && a.import.running));
    view.update(&mut cx, |a, cx| a.select(Tab::Settings, cx));
    cx.run_until_parked();
    assert!(security_busy(&mut cx));
    submit_password_form(&view, &mut cx, crate::app::SecurityForm::Encrypt);
    assert!(!store_read(&view, &cx, Store::is_encrypted), "refused");
    click(&mut cx, "new-account-ok");
    assert!(!security_busy(&mut cx));
    submit_password_form(&view, &mut cx, crate::app::SecurityForm::Encrypt);
    assert!(store_read(&view, &cx, Store::is_encrypted));
    assert_eq!(store_read(&view, &cx, |s| s.transactions(None).unwrap().len()), 2);
}

// bank-sync: Fetch at start (the setting needs a remembered PIN as the switch does)
#[gpui::test]
fn fetch_at_start_turns_off_with_the_last_remembered_pin(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let mut f = remembered(false);
    f.settings.fetch_at_start = true;
    let (f, view, mut cx) = open(f, &service(script()), cx);
    unlock(&view, &mut cx);
    assert!(view.read_with(&cx, |a, _| a.banks.run.is_none()), "the fetch at start is done");
    click(&mut cx, "bank-remember-1");
    assert_eq!(store_read(&view, &cx, |s| s.pin(ID).unwrap()), None);
    assert!(!view.read_with(&cx, |a, _| a.settings.fetch_at_start), "off with the last remembered PIN");
    assert!(!crate::settings::SettingsFile::new(&f.settings_path).load().fetch_at_start, "saved");
    // Remembering a PIN again does not turn it on by itself.
    click(&mut cx, "bank-remember-1");
    answer_pin(&view, &mut cx, "4711");
    assert!(store_read(&view, &cx, |s| s.pin(ID).unwrap()).is_some());
    assert!(!view.read_with(&cx, |a, _| a.settings.fetch_at_start));
    view.update(&mut cx, |a, cx| a.select(Tab::Settings, cx));
    click(&mut cx, "fetch-at-start");
    assert!(view.read_with(&cx, |a, _| a.settings.fetch_at_start), "the user turns it on again");
}

// bank-connection: Encryption turned off / Two remembered PINs
#[gpui::test]
fn turning_encryption_off_warns_about_pins(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = encrypted(|s| {
        let first = s.add_connection(BLZ, "Musterbank eG", "mustermann").unwrap();
        let second = s.add_connection(OTHER_BLZ, "Sparkasse Musterstadt", "musterfrau").unwrap();
        s.set_pin(first, "4711").unwrap();
        s.set_pin(second, "0815").unwrap();
    });
    let (_f, view, mut cx) = open(f, &service(script()), cx);
    unlock(&view, &mut cx);
    view.update(&mut cx, |a, cx| a.select(Tab::Settings, cx));
    click(&mut cx, "sec-decrypt");
    assert!(cx.debug_bounds("sec-decrypt-question").is_some());
    let question = view.read_with(&cx, |a, _| crate::screens::settings::decrypt_question(a));
    assert!(question.contains("von 2 Bankverbindungen"), "{question}");
    click(&mut cx, "sec-decrypt-confirm");
    cx.run_until_parked();
    assert_eq!(store_read(&view, &cx, |s| s.remembered_pins().unwrap()), 0);
    assert!(view.read_with(&cx, |a, _| a.banks.connections.iter().all(|c| !c.connection.pin_remembered)));
}

// ---------------------------------------------------------------------------- error log

/// What "Copy error log" put on the clipboard.
fn clipboard(cx: &mut VisualTestContext) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

/// Everything personal the tests' banks, accounts and logins hold: none of it may be in a log.
const PERSONAL: [&str; 12] = [
    "mustermann",
    "Mustermann",
    "Erika",
    "4711",
    GIRO,
    SAVINGS,
    "Girokonto",
    "Tagesgeld",
    "Stadtwerke",
    "Gehalt",
    "gesperrt",
    "Musterbank-App",
];

// bank-sync: Error log / Copy after a failed fetch, Nothing personal in the log
#[gpui::test]
fn partly_failed_fetch_offers_an_error_log_without_personal_data(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let refused = Err(BankError::Bank { code: "9010".into(), message: "Konto von Erika Mustermann gesperrt".into() });
    let mut s = script();
    s.accounts.push(savings(refused));
    let (_f, view, mut cx) = open(two_accounts(), &service(s), cx);
    assert!(cx.debug_bounds("bank-copy-log-1").is_none(), "no log before a fetch");
    fetch(&view, &mut cx);
    assert!(cx.debug_bounds("bank-failure-1").is_some(), "the card says the fetch was partial");
    click(&mut cx, "bank-copy-log-1");
    assert_eq!(view.read_with(&cx, |a, _| a.banks.copied), Some(crate::banking::LogSource::Card(ID)));

    let log = clipboard(&mut cx);
    for wanted in [
        "bank code 12345678",
        "the stored bank session is used",
        "open the dialog",
        "sent: scripted open",
        "fetch account 1 as CAMT",
        "account 1: read 2 bookings, 0 pending left out, with a balance",
        "fetch account 2 as MT940",
        "the bank refused (9010)",
        "account 2: the bank refused (9010)",
        "end the dialog",
        "imported an account: 2 read, 2 new, 0 already there, 0 pending left out",
        "an account was not imported (1 problems)",
        "result: partial, accounts failed: 1",
    ] {
        assert!(log.contains(wanted), "{wanted:?} missing in\n{log}");
    }
    for personal in PERSONAL {
        assert!(!log.contains(personal), "{personal:?} in\n{log}");
    }
}

// bank-sync: Error log / Copy after a failed connect, Nothing personal in the log
#[gpui::test]
fn failed_connect_offers_an_error_log(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let banks = service(Script { open_error: Some(BankError::Library("Camt")), ..script() });
    let (_f, view, mut cx) = open(Fixture::with_plain_db(), &banks, cx);
    connect_dialog(&view, &mut cx, "mustermann", "4711");
    assert_ne!(dialog_error(&view, &cx), "");
    click(&mut cx, "connect-copy-log");
    let log = clipboard(&mut cx);
    for wanted in [
        "connect, bank code 12345678",
        "set up the bank session",
        "approval methods: 921 (app)",
        "open the dialog with approval method 921",
        "failed: the FinTS library failed (Camt)",
    ] {
        assert!(log.contains(wanted), "{wanted:?} missing in\n{log}");
    }
    for personal in PERSONAL {
        assert!(!log.contains(personal), "{personal:?} in\n{log}");
    }
}
