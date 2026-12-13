//! GPUI tests of "Planned" and the forecast settings (planned-entries, balance-forecast specs).

use chrono::NaiveDate;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use restgeld_core::{
    Money, TransactionData, TransactionId,
    detect::DetectionMode,
    forecast::{Cadence, Forecast, PlannedEntry, PlannedId, PlannedKind, PlannedStatus},
};
use restgeld_store::{ImportBatch, Store};

use crate::{
    analysis::Section,
    app::RestgeldApp,
    i18n::Language,
    motion,
    screens::planned::{Field, FormKind, Status, When, card_model},
    settings::SettingsFile,
    tests::{Fixture, click, type_into},
    text_input::TextInput,
};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

/// The demo's "today".
fn today() -> NaiveDate {
    d(2026, 12, 10)
}

fn demo() -> Fixture {
    let mut f = Fixture::seeded(|s| {
        crate::demo::seed(s, today()).unwrap();
    });
    f.today = Some(today());
    f
}

/// Demo data plus "Stromnachzahlung" (−200 to −600 €, 20 Nov to 20 Dec 2026) and a 412.50 €
/// debit from the Stadtwerke on 5 Dec that fits it.
fn demo_with_backpayment() -> Fixture {
    let mut f = Fixture::seeded(|s| {
        let (checking, _) = crate::demo::seed(s, today()).unwrap();
        let tx = TransactionData {
            booking_date: d(2026, 12, 5),
            value_date: Some(d(2026, 12, 5)),
            amount: Money::from_cents(-41_250),
            currency: "EUR".into(),
            counterparty_name: Some("Stadtwerke Abrechnung".into()),
            remittance: Some("Jahresabrechnung 2026".into()),
            ..TransactionData::default()
        };
        s.import_batch(
            checking,
            &ImportBatch {
                file_name: "nachzahlung.xml",
                file_sha256: "nachzahlung",
                balances: &[],
                transactions: &[tx],
                ..ImportBatch::default()
            },
        )
        .unwrap();
        s.insert_planned(
            &PlannedEntry {
                id: PlannedId(0),
                name: "Stromnachzahlung".into(),
                note: "Jahresabrechnung Stadtwerke".into(),
                account: checking,
                kind: PlannedKind::Range {
                    min: Money::euros(-200),
                    max: Money::euros(-600),
                    from: d(2026, 11, 20),
                    to: d(2026, 12, 20),
                },
                status: PlannedStatus::Open,
                matched_tx: None,
            },
            today(),
        )
        .unwrap();
    });
    f.today = Some(today());
    f
}

fn sel(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Runs every pending animation to its end and draws the next frame.
fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(motion::ACTION_BUDGET);
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
}

fn open_tab(f: &Fixture, keys: &str, cx: &mut TestAppContext) -> (Entity<RestgeldApp>, VisualTestContext) {
    let (view, mut vcx) = f.open(cx);
    vcx.simulate_keystrokes(keys);
    settle(&mut vcx);
    (view, vcx)
}

/// Settings in a window tall enough to show "Forecast" (the last section) without scrolling.
fn open_settings(f: &Fixture, cx: &mut TestAppContext) -> (Entity<RestgeldApp>, VisualTestContext) {
    let (view, mut vcx) = f.open(cx);
    vcx.simulate_resize(gpui::size(px(1600.), px(2400.)));
    vcx.simulate_keystrokes("ctrl-6");
    settle(&mut vcx);
    (view, vcx)
}

fn entry_named(view: &Entity<RestgeldApp>, cx: &VisualTestContext, name: &str) -> Option<PlannedEntry> {
    view.read_with(cx, |a, _| a.analysis.planned.iter().find(|r| r.entry.name == name).map(|r| r.entry.clone()))
}

fn forecast(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> Forecast {
    view.read_with(cx, |a, _| a.analysis.forecast.clone().unwrap())
}

fn panel_input(
    view: &Entity<RestgeldApp>,
    cx: &VisualTestContext,
    pick: impl Fn(&crate::screens::planned::EntryForm) -> &Entity<TextInput>,
) -> Entity<TextInput> {
    view.read_with(cx, |a, _| pick(a.planned.panel.as_ref().expect("panel open")).clone())
}

/// Types into one of the panel's fields (amounts without sign: the direction control decides).
fn fill(
    view: &Entity<RestgeldApp>,
    cx: &mut VisualTestContext,
    pick: impl Fn(&crate::screens::planned::EntryForm) -> &Entity<TextInput>,
    text: &str,
) {
    let input = panel_input(view, cx, pick);
    type_into(cx, &input, text);
}

fn open_panel(cx: &mut VisualTestContext) {
    click(cx, "planned-new");
    settle(cx);
}

// ------------------------------------------------------------------ entry cards

#[gpui::test]
fn range_card_shows_tag_amounts_bar_and_status(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    let e = entry_named(&view, &cx, "Nebenkosten-Nachzahlung").expect("demo range entry");
    let card = view.read_with(&cx, |a, _| {
        let r = a.analysis.planned.iter().find(|r| r.entry.id == e.id).unwrap();
        card_model(a, r)
    });
    assert_eq!(card.kind_label, "Spanne");
    assert_eq!(card.amount, "−200 bis −600 €");
    assert_eq!(card.status, Status::Waiting);
    assert_eq!(card.status.label(), "wartet auf Umsatz");
    let When::Bar(bar) = &card.when else { panic!("no range bar: {:?}", card.when) };
    assert_eq!((bar.from_label.as_str(), bar.to_label.as_str()), ("1. Mär", "31. Mai"));
    assert!(bar.start > 0.15 && bar.end < 0.5 && bar.start < bar.end, "{bar:?}");
    assert!(cx.debug_bounds(sel(format!("planned-card-{}", e.id.0))).is_some());
    assert!(cx.debug_bounds(sel(format!("planned-bar-{}", e.id.0))).is_some());

    // The other kinds: one-off on the card account, recurring with its rhythm.
    let holiday = entry_named(&view, &cx, "Urlaub").unwrap();
    let card = view
        .read_with(&cx, |a, _| card_model(a, a.analysis.planned.iter().find(|r| r.entry.id == holiday.id).unwrap()));
    assert_eq!((card.kind_label.as_str(), card.amount.as_str()), ("Einmalig", "−1\u{a0}200 €"));
    assert_eq!(card.status, Status::Planned);
    assert_eq!(card.account.as_deref(), Some("Kreditkarte"));
    let car_insurance = entry_named(&view, &cx, "Kfz-Versicherung").unwrap();
    let card = view.read_with(&cx, |a, _| {
        card_model(a, a.analysis.planned.iter().find(|r| r.entry.id == car_insurance.id).unwrap())
    });
    let When::Rhythm { rhythm, next } = &card.when else { panic!("no rhythm") };
    assert!(rhythm.starts_with("jährlich, ab 15. Feb 2027"), "{rhythm}");
    assert_eq!(next, "Nächster Termin: 15. Feb 2027");
}

#[gpui::test]
fn overdue_range_is_tagged_and_stays_in_the_forecast(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    // A window that ended on 15 Oct: 14 days later lies before the data date (8 Dec).
    let mut f = Fixture::seeded(|s| {
        let (checking, _) = crate::demo::seed(s, today()).unwrap();
        let entry = PlannedEntry {
            id: PlannedId(0),
            name: "Steuernachzahlung".into(),
            note: String::new(),
            account: checking,
            kind: PlannedKind::Range {
                min: Money::euros(-3_000),
                max: Money::euros(-5_000),
                from: d(2026, 9, 1),
                to: d(2026, 10, 15),
            },
            status: PlannedStatus::Open,
            matched_tx: None,
        };
        s.insert_planned(&entry, d(2026, 8, 1)).unwrap();
    });
    f.today = Some(today());
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    let e = entry_named(&view, &cx, "Steuernachzahlung").unwrap();
    let card =
        view.read_with(&cx, |a, _| card_model(a, a.analysis.planned.iter().find(|r| r.entry.id == e.id).unwrap()));
    assert_eq!(card.status, Status::Overdue);
    assert_eq!(card.status.label(), "überfällig");
    // It still books on the day after the data date until it is done.
    let before = forecast(&view, &cx);
    let day = |f: &Forecast, date| f.day(date).unwrap().total[0];
    click(&mut cx, sel(format!("planned-done-{}", e.id.0)));
    let after = forecast(&view, &cx);
    assert_eq!(day(&after, d(2026, 12, 8)) - day(&before, d(2026, 12, 8)), Money::ZERO);
    assert_eq!(day(&after, d(2026, 12, 9)) - day(&before, d(2026, 12, 9)), Money::euros(4_000));
}

#[gpui::test]
fn mark_done_edit_and_delete(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    let holiday = entry_named(&view, &cx, "Urlaub").unwrap();
    let before = forecast(&view, &cx);

    // Mark done: moves to the collapsed "Done" list and leaves the forecast.
    click(&mut cx, sel(format!("planned-done-{}", holiday.id.0)));
    let done = entry_named(&view, &cx, "Urlaub").unwrap();
    assert_eq!((done.status, done.matched_tx), (PlannedStatus::Done, None));
    let after = forecast(&view, &cx);
    assert_eq!(after.end[0] - before.end[0], Money::euros(1_200), "no longer in the forecast");
    assert!(cx.debug_bounds(sel(format!("planned-card-{}", holiday.id.0))).is_none());
    assert!(cx.debug_bounds("planned-done-list").is_none(), "collapsed");
    click(&mut cx, "planned-done-toggle");
    assert!(cx.debug_bounds(sel(format!("planned-done-card-{}", holiday.id.0))).is_some());
    click(&mut cx, sel(format!("planned-reopen-{}", holiday.id.0)));
    assert!(entry_named(&view, &cx, "Urlaub").unwrap().is_open());

    // Edit: the panel opens with the entry's values; saving keeps its id.
    click(&mut cx, sel(format!("planned-edit-{}", holiday.id.0)));
    settle(&mut cx);
    let amount = panel_input(&view, &cx, |p| &p.amount);
    assert_eq!(amount.read_with(&cx, |i, _| i.text().to_owned()), "1200");
    let date = panel_input(&view, &cx, |p| &p.date);
    assert_eq!(date.read_with(&cx, |i, _| i.text().to_owned()), "10.07.2027");
    cx.update(|window, cx| window.focus(&amount.read(cx).focus_handle_ref().clone(), cx));
    cx.simulate_keystrokes("ctrl-backspace");
    type_into(&mut cx, &amount, "1500");
    click(&mut cx, "planned-save");
    assert!(view.read_with(&cx, |a, _| a.planned.panel.is_none()));
    let edited = entry_named(&view, &cx, "Urlaub").unwrap();
    assert_eq!(edited.id, holiday.id);
    assert!(matches!(edited.kind, PlannedKind::Once { amount, .. } if amount == Money::euros(-1_500)));

    // Delete asks first.
    click(&mut cx, sel(format!("planned-delete-{}", holiday.id.0)));
    assert!(entry_named(&view, &cx, "Urlaub").is_some());
    click(&mut cx, sel(format!("planned-delete-confirm-{}", holiday.id.0)));
    assert!(entry_named(&view, &cx, "Urlaub").is_none());
    let stored = Store::open(&f.data_dir, None).unwrap().planned_entries().unwrap();
    assert!(stored.iter().all(|r| r.entry.name != "Urlaub"));
}

// ------------------------------------------------------------------ side panel

#[gpui::test]
fn panel_slides_in_and_closes_with_escape_or_backdrop(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    click(&mut cx, "planned-new");
    let start = cx.debug_bounds("planned-panel").unwrap();
    assert!(start.left() >= viewport.width - px(1.), "starts off-screen: {start:?}");
    cx.executor().advance_clock(motion::MOVE);
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
    let end = cx.debug_bounds("planned-panel").unwrap();
    assert!((end.right() - viewport.width).abs() < px(1.), "in place after MOVE: {end:?}");
    assert!(end.size.width <= px(440.));

    // Escape from the focused name field closes it.
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(&cx, |a, _| a.planned.panel.is_none()));

    // Also after a click inside the sheet (which moves the focus to the sheet itself).
    open_panel(&mut cx);
    click(&mut cx, "planned-kind-2");
    assert!(view.read_with(&cx, |a, _| a.planned.panel.as_ref().is_some_and(|p| p.kind == FormKind::Range)));
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(&cx, |a, _| a.planned.panel.is_none()));

    // A click on the dimmed backdrop closes it too.
    open_panel(&mut cx);
    let backdrop = cx.debug_bounds("planned-backdrop").unwrap();
    cx.simulate_click(point(backdrop.left() + px(20.), backdrop.center().y), Modifiers::none());
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.planned.panel.is_none()));
}

#[gpui::test]
fn creates_each_kind(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    let checking = view.read_with(&cx, |a, _| a.ledger.accounts.iter().find(|a| a.name == "Girokonto").unwrap().id);

    // One-off (the default kind).
    open_panel(&mut cx);
    fill(&view, &mut cx, |p| &p.name, "Sommerurlaub");
    fill(&view, &mut cx, |p| &p.amount, "1200");
    fill(&view, &mut cx, |p| &p.date, "10.07.2027");
    click(&mut cx, "planned-save");
    let e = entry_named(&view, &cx, "Sommerurlaub").expect("stored");
    assert_eq!(e.account, checking, "first checking account by default");
    assert_eq!(e.kind, PlannedKind::Once { amount: Money::euros(-1_200), date: d(2027, 7, 10) });

    // Recurring: −300 € on 12 Dec of every year in the horizon.
    let before = forecast(&view, &cx);
    open_panel(&mut cx);
    click(&mut cx, "planned-kind-1");
    click(&mut cx, "planned-cadence-3");
    fill(&view, &mut cx, |p| &p.name, "Weihnachtsgeschenke");
    fill(&view, &mut cx, |p| &p.amount, "300");
    fill(&view, &mut cx, |p| &p.date, "12.12.2026");
    click(&mut cx, "planned-save");
    let e = entry_named(&view, &cx, "Weihnachtsgeschenke").expect("stored");
    assert_eq!(
        e.kind,
        PlannedKind::Recurring {
            amount: Money::euros(-300),
            cadence: Cadence::Yearly,
            first: d(2026, 12, 12),
            end: None
        }
    );
    let after = forecast(&view, &cx);
    let delta = |date| after.day(date).unwrap().total[0] - before.day(date).unwrap().total[0];
    assert_eq!(delta(d(2026, 12, 11)), Money::ZERO);
    assert_eq!(delta(d(2026, 12, 12)), Money::euros(-300));
    assert_eq!(delta(d(2027, 12, 11)), Money::euros(-300));
    assert_eq!(delta(d(2027, 12, 12)), Money::euros(-600));

    // Range with the worst-case hint.
    open_panel(&mut cx);
    click(&mut cx, "planned-kind-2");
    fill(&view, &mut cx, |p| &p.name, "Stromnachzahlung");
    fill(&view, &mut cx, |p| &p.min, "200");
    fill(&view, &mut cx, |p| &p.max, "600");
    fill(&view, &mut cx, |p| &p.from, "1.3.2027");
    fill(&view, &mut cx, |p| &p.to, "31.5.2027");
    let hint = view.read_with(&cx, |a, cx| a.planned.panel.as_ref().unwrap().range_hint(Language::De, cx));
    assert!(hint.contains("ungünstigsten Fall: −600 € am 1. März 2027"), "{hint}");
    assert!(cx.debug_bounds("planned-range-hint").is_some());
    click(&mut cx, "planned-save");
    let e = entry_named(&view, &cx, "Stromnachzahlung").expect("stored");
    assert_eq!(
        e.kind,
        PlannedKind::Range {
            min: Money::euros(-200),
            max: Money::euros(-600),
            from: d(2027, 3, 1),
            to: d(2027, 5, 31)
        }
    );

    // Income range on the card: "Income" flips the sign, and "from" may be 0.
    open_panel(&mut cx);
    click(&mut cx, "planned-kind-2");
    click(&mut cx, "planned-dir-1");
    click(&mut cx, "planned-account-1");
    fill(&view, &mut cx, |p| &p.name, "Steuererstattung");
    fill(&view, &mut cx, |p| &p.min, "0");
    fill(&view, &mut cx, |p| &p.max, "900");
    fill(&view, &mut cx, |p| &p.from, "1.6.2027");
    fill(&view, &mut cx, |p| &p.to, "30.9.2027");
    let hint = view.read_with(&cx, |a, cx| a.planned.panel.as_ref().unwrap().range_hint(Language::De, cx));
    assert!(hint.contains("+0 € am 30. September 2027"), "{hint}");
    click(&mut cx, "planned-save");
    let e = entry_named(&view, &cx, "Steuererstattung").expect("stored");
    assert_ne!(e.account, checking);
    assert_eq!(
        e.kind,
        PlannedKind::Range { min: Money::ZERO, max: Money::euros(900), from: d(2027, 6, 1), to: d(2027, 9, 30) }
    );
    assert_eq!(Store::open(&f.data_dir, None).unwrap().planned_entries().unwrap().len(), 7);
}

#[gpui::test]
fn keyboard_only_entry(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    open_panel(&mut cx);
    // The name field has focus; Tab walks the visible fields, Enter saves.
    cx.simulate_keystrokes("z a h n a r z t tab 4 5 0 tab 1 5 . 2 . 2 0 2 7 enter");
    let e = entry_named(&view, &cx, "zahnarzt").expect("saved with Enter");
    assert_eq!(e.kind, PlannedKind::Once { amount: Money::euros(-450), date: d(2027, 2, 15) });
    assert!(view.read_with(&cx, |a, _| a.planned.panel.is_none()));
    // Focus is back on the app: Ctrl+1 switches tabs again.
    cx.simulate_keystrokes("ctrl-1");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), crate::app::Tab::Overview);
}

/// Saves a monthly (or, with `cadence`, another rhythm) expense and returns its card's hint.
fn similar_hint(
    view: &Entity<RestgeldApp>,
    cx: &mut VisualTestContext,
    name: &str,
    amount: &str,
    first: &str,
    cadence: Option<&'static str>,
) -> Option<String> {
    open_panel(cx);
    click(cx, "planned-kind-1");
    if let Some(c) = cadence {
        click(cx, c);
    }
    fill(view, cx, |p| &p.name, name);
    fill(view, cx, |p| &p.amount, amount);
    fill(view, cx, |p| &p.date, first);
    click(cx, "planned-save");
    let e = entry_named(view, cx, name).unwrap();
    view.read_with(cx, |a, _| card_model(a, a.analysis.planned.iter().find(|r| r.entry.id == e.id).unwrap())).similar
}

#[gpui::test]
fn recurring_entry_like_a_detected_series_gets_a_hint(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    // Stadtwerke books −85 € monthly on the 15th, the rent −1150 € on the 1st.
    let similar = similar_hint(&view, &mut cx, "strom", "86", "15.1.2027", None)
        .expect("same rhythm, day and amount within 10 % as the Stadtwerke");
    assert!(similar.starts_with("Stadtwerke"), "{similar}");
    let rent = similar_hint(&view, &mut cx, "miete", "1200", "1.2.2027", None).expect("like the rent");
    assert!(rent.starts_with("Hausverwaltung"), "{rent}");
}

#[gpui::test]
fn similar_amount_alone_gets_no_hint(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    // About the rent's amount, but on another day of the month.
    assert_eq!(similar_hint(&view, &mut cx, "kredit", "1200", "15.2.2027", None), None);
    // The Stadtwerke's amount and day, but yearly.
    assert_eq!(similar_hint(&view, &mut cx, "verein", "86", "15.1.2027", Some("planned-cadence-3")), None);
}

#[gpui::test]
fn swapped_range_is_refused_at_the_amount_fields(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    open_panel(&mut cx);
    click(&mut cx, "planned-kind-2");
    fill(&view, &mut cx, |p| &p.name, "Stromnachzahlung");
    fill(&view, &mut cx, |p| &p.min, "600");
    fill(&view, &mut cx, |p| &p.max, "200");
    fill(&view, &mut cx, |p| &p.from, "1.3.2027");
    fill(&view, &mut cx, |p| &p.to, "31.5.2027");
    click(&mut cx, "planned-save");
    let errors = view.read_with(&cx, |a, _| a.planned.panel.as_ref().expect("still open").errors.clone());
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, Field::RangeAmount);
    assert_eq!(errors[0].1.as_ref(), "„von“ darf nicht größer sein als „bis“.");
    assert!(entry_named(&view, &cx, "Stromnachzahlung").is_none());

    // Typing in the field clears its message.
    fill(&view, &mut cx, |p| &p.max, "0");
    assert!(view.read_with(&cx, |a, _| a.planned.panel.as_ref().unwrap().errors.is_empty()));
}

#[gpui::test]
fn empty_form_shows_every_message_at_its_field(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    open_panel(&mut cx);
    click(&mut cx, "planned-save");
    let fields: Vec<Field> =
        view.read_with(&cx, |a, _| a.planned.panel.as_ref().unwrap().errors.iter().map(|(f, _)| *f).collect());
    assert_eq!(fields, vec![Field::Name, Field::Amount, Field::Date]);

    // Recurring: an end before the first date.
    click(&mut cx, "planned-kind-1");
    fill(&view, &mut cx, |p| &p.name, "Garage");
    fill(&view, &mut cx, |p| &p.amount, "50");
    fill(&view, &mut cx, |p| &p.date, "1.3.2027");
    fill(&view, &mut cx, |p| &p.end, "28.2.2027");
    click(&mut cx, "planned-save");
    let errors = view.read_with(&cx, |a, _| a.planned.panel.as_ref().unwrap().errors.clone());
    assert_eq!(errors.iter().map(|(f, _)| *f).collect::<Vec<_>>(), vec![Field::End]);
    assert_eq!(errors[0].1.as_ref(), "Das Ende liegt vor dem Anfang.");

    // Range with "to" missing and the window reversed.
    click(&mut cx, "planned-kind-2");
    fill(&view, &mut cx, |p| &p.min, "200");
    fill(&view, &mut cx, |p| &p.from, "31.5.2027");
    fill(&view, &mut cx, |p| &p.to, "1.3.2027");
    click(&mut cx, "planned-save");
    let errors = view.read_with(&cx, |a, _| a.planned.panel.as_ref().unwrap().errors.clone());
    let texts: Vec<(Field, &str)> = errors.iter().map(|(f, e)| (*f, e.as_ref())).collect();
    assert_eq!(
        texts,
        vec![
            (Field::RangeAmount, "Der Betrag fehlt, ist 0 oder nicht lesbar."),
            (Field::RangeDate, "Das Ende liegt vor dem Anfang.")
        ]
    );
    assert_eq!(Store::open(&f.data_dir, None).unwrap().planned_entries().unwrap().len(), 3, "nothing saved");
}

// ------------------------------------------------------------------ match suggestions

fn backpayment(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> (PlannedId, TransactionId) {
    let e = entry_named(view, cx, "Stromnachzahlung").unwrap().id;
    let tx = view.read_with(cx, |a, _| {
        a.ledger.transactions.iter().find(|t| t.data.amount == Money::from_cents(-41_250)).unwrap().id
    });
    (e, tx)
}

#[gpui::test]
fn confirming_a_suggestion_marks_the_entry_done(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo_with_backpayment();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    let (e, tx) = backpayment(&view, &cx);
    assert!(view.read_with(&cx, |a, _| a.analysis.suggestions.contains(&(e, tx))));
    let question = view.read_with(&cx, |a, _| {
        crate::screens::planned::suggestion_views(a).into_iter().find(|v| v.entry == e && v.tx == tx).unwrap()
    });
    assert_eq!(question.question, "Gehört dieser Umsatz zu „Stromnachzahlung“?");
    assert_eq!(question.detail, "5. Dez 2026 · Stadtwerke Abrechnung");
    assert_eq!(question.amount, "−412,50 €");
    assert!(cx.debug_bounds(sel(format!("planned-suggest-{}-{}", e.0, tx.0))).is_some());
    let before = forecast(&view, &cx);

    click(&mut cx, sel(format!("planned-suggest-yes-{}-{}", e.0, tx.0)));
    let entry = entry_named(&view, &cx, "Stromnachzahlung").unwrap();
    assert_eq!((entry.status, entry.matched_tx), (PlannedStatus::Done, Some(tx)));
    assert!(!view.read_with(&cx, |a, _| a.analysis.suggestions.iter().any(|(x, _)| *x == e)));
    // The whole band loses it: expected −400 (mid), cautious −600, optimistic −200.
    let after = forecast(&view, &cx);
    let gain: Vec<Money> = (0..3).map(|i| after.end[i] - before.end[i]).collect();
    assert_eq!(gain, vec![Money::euros(400), Money::euros(600), Money::euros(200)]);

    // The card flies out to the right and is gone within the 250 ms budget.
    let leaving = view.read_with(&cx, |a, _| a.planned.leaving.iter().map(|l| l.accepted).collect::<Vec<_>>());
    assert_eq!(leaving, vec![true]);
    settle(&mut cx);
    assert!(view.read_with(&cx, |a, _| a.planned.leaving.is_empty()));
    assert!(cx.debug_bounds(sel(format!("planned-suggest-{}-{}", e.0, tx.0))).is_none());

    // It sits in "Done" with its transaction.
    click(&mut cx, "planned-done-toggle");
    assert!(cx.debug_bounds(sel(format!("planned-done-card-{}", e.0))).is_some());
}

#[gpui::test]
fn rejecting_a_suggestion_keeps_the_entry_open_for_good(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo_with_backpayment();
    let (e, tx) = {
        let (view, mut vcx) = open_tab(&f, "ctrl-3", cx);
        let (e, tx) = backpayment(&view, &vcx);
        click(&mut vcx, sel(format!("planned-suggest-no-{}-{}", e.0, tx.0)));
        let entry = entry_named(&view, &vcx, "Stromnachzahlung").unwrap();
        assert_eq!((entry.status, entry.matched_tx), (PlannedStatus::Open, None));
        assert!(!view.read_with(&vcx, |a, _| a.analysis.suggestions.contains(&(e, tx))));
        let leaving = view.read_with(&vcx, |a, _| a.planned.leaving.iter().map(|l| l.accepted).collect::<Vec<_>>());
        assert_eq!(leaving, vec![false], "flies out to the left");
        settle(&mut vcx);
        assert!(view.read_with(&vcx, |a, _| a.planned.leaving.is_empty()));
        (e, tx)
    };
    // Still not suggested after a restart.
    assert!(Store::open(&f.data_dir, None).unwrap().planned_rejections().unwrap().contains(&(e, tx)));
    let (view, vcx) = open_tab(&f, "ctrl-3", cx);
    assert!(!view.read_with(&vcx, |a, _| a.analysis.suggestions.contains(&(e, tx))));
}

// ------------------------------------------------------------------ unassigned estimate

#[gpui::test]
fn unassigned_switch_changes_the_forecast(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_tab(&f, "ctrl-3", cx);
    assert!(cx.debug_bounds("planned-unassigned").is_some());
    let per_month = view.read_with(&cx, |a, _| a.analysis.unassigned.clone().unwrap().per_month.expected);
    assert!(per_month.is_negative(), "{per_month:?}");
    // Off by default: the estimate is shown but not counted.
    assert!(!view.read_with(&cx, |a, _| a.settings.forecast.unassigned));
    let off = forecast(&view, &cx);

    click(&mut cx, "planned-unassigned-switch");
    assert!(view.read_with(&cx, |a, _| a.settings.forecast.unassigned));
    let on = forecast(&view, &cx);
    assert!(off.end[0] > on.end[0], "without the estimate more is left: {:?} vs {:?}", off.end, on.end);
    assert!(SettingsFile::new(&f.settings_path).load().forecast.unassigned);

    click(&mut cx, "planned-unassigned-switch");
    assert_eq!(forecast(&view, &cx).end, off.end);
}

// ------------------------------------------------------------------ forecast settings

#[gpui::test]
fn forecast_settings_persist(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_settings(&f, cx);
    let buffer = view.read_with(&cx, |a, _| a.planned.buffer.get().expect("buffer field rendered").input.clone());
    assert_eq!(buffer.read_with(&cx, |i, _| i.text().to_owned()), "1000");

    cx.update(|window, cx| window.focus(&buffer.read(cx).focus_handle_ref().clone(), cx));
    cx.simulate_keystrokes("ctrl-backspace");
    type_into(&mut cx, &buffer, "1500");
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.buffer_cents), 150_000);
    let fc = forecast(&view, &cx);
    let expected = (fc.lowest.1 - Money::euros(1_500)).floor_to(1000).max(Money::ZERO);
    assert_eq!(fc.free_to_spend, expected, "the forecast uses the new buffer");

    // Something that is not an amount is not saved.
    type_into(&mut cx, &buffer, "x");
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.buffer_cents), 150_000);

    click(&mut cx, "forecast-unassigned");
    click(&mut cx, "forecast-horizon-0");
    let saved = SettingsFile::new(&f.settings_path).load().forecast;
    assert_eq!((saved.buffer_cents, saved.unassigned, saved.horizon_months), (150_000, true, 6));
}

#[gpui::test]
fn horizon_24_extends_the_forecast(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_settings(&f, cx);
    assert_eq!(forecast(&view, &cx).horizon_end, d(2027, 12, 31));
    click(&mut cx, "forecast-horizon-2");
    let fc = forecast(&view, &cx);
    assert_eq!(fc.horizon_end, d(2028, 12, 31));
    assert_eq!(fc.days.last().unwrap().date, d(2028, 12, 31));
    assert_eq!(SettingsFile::new(&f.settings_path).load().forecast.horizon_months, 24);
}

// ------------------------------------------------------------------ detection settings

fn review_counts(view: &Entity<RestgeldApp>, cx: &VisualTestContext) -> Vec<(u8, bool)> {
    view.read_with(cx, |a, _| {
        a.analysis
            .series
            .iter()
            .filter(|s| s.section == Section::Review)
            .map(|s| (s.detected.confidence, s.counts))
            .collect()
    })
}

#[gpui::test]
fn detection_mode_switch_and_threshold(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open_settings(&f, cx);
    let initial = review_counts(&view, &cx);
    assert!(!initial.is_empty() && initial.iter().all(|(_, counts)| *counts), "{initial:?}");

    // "Only after confirmation": no undecided series counts any more.
    click(&mut cx, "forecast-mode-1");
    assert!(review_counts(&view, &cx).iter().all(|(_, counts)| !counts));
    assert_eq!(SettingsFile::new(&f.settings_path).load().forecast.detection_mode, DetectionMode::OnlyConfirmed);
    click(&mut cx, "forecast-mode-0");
    assert_eq!(review_counts(&view, &cx), initial);

    // The threshold hides under "Advanced".
    assert!(cx.debug_bounds("forecast-threshold").is_none());
    click(&mut cx, "forecast-advanced");
    let track = cx.debug_bounds("forecast-threshold").expect("slider shown");
    cx.simulate_click(point(track.left() + track.size.width * 0.8, track.center().y), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.threshold), 80);
    for (confidence, counts) in review_counts(&view, &cx) {
        assert_eq!(counts, confidence >= 80, "confidence {confidence}");
    }
    click(&mut cx, "forecast-threshold-up");
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.threshold), 81);
    click(&mut cx, "forecast-threshold-down");
    click(&mut cx, "forecast-threshold-down");
    assert_eq!(SettingsFile::new(&f.settings_path).load().forecast.threshold, 79);

    // Dragging only previews (no saving, no recompute per mouse move); release applies.
    let track = cx.debug_bounds("forecast-threshold").unwrap();
    let at = |f: f32| point(track.left() + track.size.width * f, track.center().y);
    cx.simulate_mouse_down(at(0.3), gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(0.45), Some(gpui::MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_move(at(0.6), Some(gpui::MouseButton::Left), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| a.planned.threshold_preview), Some(60));
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.threshold), 79, "not applied while dragging");
    assert_eq!(SettingsFile::new(&f.settings_path).load().forecast.threshold, 79);
    // Released outside the slider: still applied.
    cx.simulate_mouse_up(
        point(track.left() + track.size.width * 0.6, track.bottom() + px(80.)),
        gpui::MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| (a.settings.forecast.threshold, a.planned.threshold_preview)), (60, None));
    assert_eq!(SettingsFile::new(&f.settings_path).load().forecast.threshold, 60);
    click(&mut cx, "forecast-threshold-up");
    click(&mut cx, "forecast-threshold-down");
    cx.simulate_click(at(0.79), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.threshold), 79);

    // It applies only in "Automatic": in "Only after confirmation" the slider does nothing.
    click(&mut cx, "forecast-mode-1");
    let track = cx.debug_bounds("forecast-threshold").unwrap();
    cx.simulate_click(point(track.left() + track.size.width * 0.2, track.center().y), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view.read_with(&cx, |a, _| a.settings.forecast.threshold), 79);
}

// ------------------------------------------------------------------ layout

#[gpui::test]
fn narrow_window_keeps_everything_inside(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo_with_backpayment();
    let (view, mut cx) = f.open(cx);
    // Narrow, and tall enough to reach the last settings section without scrolling.
    cx.simulate_resize(gpui::size(px(620.), px(3000.)));
    cx.simulate_keystrokes("ctrl-3");
    settle(&mut cx);
    let width = cx.update(|window, _| window.viewport_size().width);
    let ids: Vec<i64> = view.read_with(&cx, |a, _| a.analysis.planned.iter().map(|r| r.entry.id.0).collect());
    let (e, tx) = backpayment(&view, &cx);
    for s in ids
        .iter()
        .map(|id| format!("planned-card-{id}"))
        .chain([format!("planned-suggest-{}-{}", e.0, tx.0), "planned-unassigned".into()])
    {
        if let Some(b) = cx.debug_bounds(sel(s.clone())) {
            assert!(b.right() <= width + px(0.5), "{s} sticks out: {b:?} in {width:?}");
        }
    }
    open_panel(&mut cx);
    let panel = cx.debug_bounds("planned-panel").unwrap();
    assert!(panel.left() >= px(0.) && panel.right() <= width + px(0.5), "{panel:?}");

    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("ctrl-6");
    click(&mut cx, "forecast-advanced");
    for s in ["forecast-mode-1", "forecast-horizon-2", "forecast-unassigned", "forecast-threshold-value"] {
        let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} missing"));
        assert!(b.right() <= width + px(0.5), "{s} sticks out: {b:?}");
    }
}
