//! GPUI tests of "Overview" (overview-screen spec scenarios).

use chrono::{Days, Months, NaiveDate};
use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
use restgeld_core::{
    AccountKind, Balance, BalanceKind, Currency, Money, TransactionData,
    detect::{DetectionMode, UserDecision},
    forecast::{DayPoint, Forecast},
};
use restgeld_store::{ImportBatch, NewAccount};

use crate::{
    analysis::Section,
    app::{RestgeldApp, Tab},
    format,
    i18n::Language,
    motion,
    screens::overview::{
        self, Tone,
        chart::{self, ChartData, Scale},
    },
    settings::SettingsFile,
    tests::{Fixture, click},
};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn eur(n: i64) -> Money {
    Money::euros(n)
}

/// The demo household (a checking account and a credit card, 14 months) seen on 10 Dec 2026.
fn demo() -> Fixture {
    let today = d(2026, 12, 10);
    let mut f = Fixture::seeded(|s| {
        crate::demo::seed(s, today).unwrap();
    });
    f.today = Some(today);
    f
}

/// Lets every running animation (count-up, draw-in) reach its end.
fn finish_animations(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(motion::CHART);
    cx.update(gpui::Window::simulate_next_frame);
    cx.run_until_parked();
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn read<T>(view: &Entity<RestgeldApp>, cx: &VisualTestContext, f: impl FnOnce(&RestgeldApp) -> T) -> T {
    view.read_with(cx, |a, _| f(a))
}

/// A forecast with the spec's numbers: free 2,350 €, lowest 3,359 € on 27 Jan, horizon to
/// December 2027.
fn fixed_forecast(today: NaiveDate, accounts: usize) -> Forecast {
    let start = d(2026, 12, 8);
    let end = d(2027, 12, 31);
    let days = start
        .iter_days()
        .take_while(|x| *x <= end)
        .enumerate()
        .map(|(i, date)| {
            let e = eur(4_000) + Money::from_cents(i as i64 * 300);
            let total = [e, e - eur(600), e + eur(400)];
            DayPoint { date, per_account: vec![total; accounts], total }
        })
        .collect();
    Forecast {
        today,
        horizon_end: end,
        days,
        free_to_spend: eur(2_350),
        lowest: (d(2027, 1, 27), eur(3_359)),
        end: [eur(5_200), eur(4_100), eur(6_300)],
        tight: None,
        oldest_data_date: start,
        stale: false,
        next_events: vec![],
    }
}

/// The hero texts with their no-break spaces (in numbers, between number and unit) shown as plain
/// spaces.
fn hero_plain(app: &RestgeldApp) -> Option<overview::Hero> {
    let plain = |s: String| s.replace('\u{a0}', " ");
    overview::hero(app).map(|h| overview::Hero {
        sentence: plain(h.sentence),
        tight: h.tight.map(plain),
        stale: h.stale.map(plain),
        no_balance: h.no_balance.map(plain),
        ..h
    })
}

fn inject(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, forecast: Forecast) {
    view.update(cx, |a, cx| {
        a.analysis.forecast = Some(forecast);
        cx.notify();
    });
    cx.run_until_parked();
}

// ------------------------------------------------------------------ hero and facts

#[gpui::test]
fn hero_and_facts_in_german_and_english(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    inject(&view, &mut cx, fixed_forecast(d(2026, 12, 10), 2));
    for sel in ["ov-hero", "ov-free", "ov-fact-now", "ov-fact-low", "ov-fact-end"] {
        assert!(cx.debug_bounds(sel).is_some(), "{sel} rendered");
    }
    assert!(cx.debug_bounds("ov-tight").is_none() && cx.debug_bounds("ov-stale").is_none());
    let raw = read(&view, &cx, overview::hero).unwrap().sentence;
    assert!(raw.contains("1\u{a0}000\u{a0}€") && raw.contains("Dezember\u{a0}2027"), "no break inside: {raw}");

    let hero = read(&view, &cx, hero_plain).unwrap();
    assert_eq!(format::money_whole(hero.free, Currency::EUR, Language::De), "2\u{a0}350 €");
    assert_eq!(
        hero.sentence,
        "So viel kannst du jetzt ausgeben oder investieren und bleibst bis Dezember 2027 auch im vorsichtigen Fall \
         über deinem Puffer von 1 000 €."
    );
    let facts: Vec<_> = hero
        .facts
        .iter()
        .map(|f| (f.label.as_str(), f.value.replace('\u{a0}', " "), f.detail.replace('\u{a0}', " ")))
        .collect();
    assert_eq!(
        facts,
        [
            ("Kontostand heute", "4 000 €".into(), "alle Konten".into()),
            ("Tiefster Punkt", "3 359 €".into(), "27. Jan 2027, vorsichtig".into()),
            ("In 12 Monaten", "5 200 €".into(), "4 100 € – 6 300 €".into()),
        ]
    );

    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    let hero = read(&view, &cx, hero_plain).unwrap();
    assert_eq!(format::money_whole(hero.free, Currency::EUR, Language::En), "€2\u{a0}350");
    assert_eq!(
        hero.sentence,
        "You can spend or invest this much now and still stay above your €1 000 buffer until December 2027, even \
         in the cautious case."
    );
    let labels: Vec<_> = hero.facts.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(labels, ["Balance today", "Lowest point", "In 12 months"]);
    assert_eq!(hero.facts[1].detail, "27 Jan 2027, cautious");
    assert_eq!(hero.facts[2].detail, "€4\u{a0}100 – €6\u{a0}300");
    Language::De.activate();
}

#[gpui::test]
fn hero_counts_to_a_new_amount_within_450_ms(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    finish_animations(&mut cx);
    let shown = |cx: &VisualTestContext| read(&view, cx, |a| a.overview.shown_amount());
    let first = read(&view, &cx, |a| a.analysis.forecast.as_ref().unwrap().free_to_spend);
    assert_eq!(shown(&cx), Some(first));

    inject(&view, &mut cx, fixed_forecast(d(2026, 12, 10), 2));
    assert_ne!(shown(&cx), Some(eur(2_350)), "counts, does not jump");
    finish_animations(&mut cx);
    assert_eq!(shown(&cx), Some(eur(2_350)));
}

#[gpui::test]
fn tight_warning_and_stale_note_under_the_hero(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    let mut fc = fixed_forecast(d(2026, 12, 10), 2);
    fc.free_to_spend = Money::ZERO;
    fc.tight = Some((d(2027, 3, 2), eur(400)));
    fc.stale = true;
    fc.oldest_data_date = d(2026, 11, 20);
    inject(&view, &mut cx, fc);

    let hero = read(&view, &cx, hero_plain).unwrap();
    assert_eq!(
        hero.tight.as_deref(),
        Some("Es wird knapp: Am 2. Mär 2027 fehlen im vorsichtigen Fall 400 € bis zu deinem Puffer.")
    );
    assert!(hero.sentence.contains("Dezember 2027") && hero.sentence.contains("1 000 €"), "{}", hero.sentence);
    assert!(hero.stale.as_deref().unwrap().contains("20. Nov 2026"));
    assert_eq!(hero.facts[0].detail, "alle Konten, Stand 20. Nov 2026");
    assert!(cx.debug_bounds("ov-tight").is_some());
    assert!(cx.debug_bounds("ov-stale").is_some());

    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    let hero = read(&view, &cx, hero_plain).unwrap();
    assert_eq!(
        hero.tight.as_deref(),
        Some("It gets tight: on 2 Mar 2027 you are €400 short of your buffer in the cautious case.")
    );
    assert!(hero.stale.as_deref().unwrap().contains("20 Nov 2026"));
    Language::De.activate();

    click(&mut cx, "ov-stale-go");
    assert_eq!(read(&view, &cx, RestgeldApp::tab), Tab::Accounts);
}

#[gpui::test]
fn last_fact_follows_the_horizon(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    view.update(&mut cx, |a, cx| a.update_forecast_prefs(|p| p.horizon_months = 24, cx));
    let hero = read(&view, &cx, hero_plain).unwrap();
    assert_eq!(hero.facts[2].label, "In 24 Monaten");
    assert!(hero.sentence.contains("Dezember 2028"), "{}", hero.sentence);
}

// ------------------------------------------------------------------ chart

/// Ten days of past, then fifty days of forecast, in a chart whose plot is 600 × 200 px (10 px a
/// day).
fn fixed_chart() -> (ChartData, f32, f32) {
    let start = d(2026, 12, 1);
    let past = start.iter_days().take(10).map(|day| (day, eur(1_000))).collect();
    let future = d(2026, 12, 10)
        .iter_days()
        .take_while(|day| *day <= d(2027, 1, 30))
        .map(|day| (day, [eur(1_000), eur(800), eur(1_200)]))
        .collect();
    let data = ChartData {
        start,
        today: d(2026, 12, 11),
        end: d(2027, 1, 30),
        past,
        future,
        buffer: Some(eur(500)),
        lowest: Some((d(2026, 12, 11), eur(800))),
        currency: Currency::EUR,
    };
    (data, chart::PAD_LEFT + 600.0 + chart::PAD_RIGHT, chart::PAD_TOP + 200.0 + chart::PAD_BOTTOM)
}

#[gpui::test]
fn chart_geometry_for_a_fixed_dataset(_cx: &mut TestAppContext) {
    let (data, width, height) = fixed_chart();
    let geo = chart::geometry(&data, width, height);
    let close = |a: f32, b: f32| (a - b).abs() < 0.01;
    // Values 500 to 1,200 € plus 8 %: 444 to 1,256 €.
    let y_of = |euros: f32| 26.0 + (1_256.0 - euros) / 812.0 * 200.0;
    let sc = geo.scale;
    assert!(close(sc.left, 76.0) && close(sc.right, 676.0) && close(sc.top, 26.0) && close(sc.bottom, 226.0));

    // Nice ticks every 200 € (raw step 162.4 €).
    let ticks: Vec<_> = geo.y_ticks.iter().map(|t| t.1).collect();
    assert_eq!(ticks, [eur(600), eur(800), eur(1_000), eur(1_200)]);
    assert!(geo.y_ticks.iter().all(|&(py, m)| close(py, y_of(m.cents() as f32 / 100.0))));

    // Only January is labelled (every other month, December is odd), with its year.
    assert_eq!(geo.months, [(76.0 + 310.0, d(2027, 1, 1))]);
    assert_eq!(chart::month_label(d(2027, 1, 1), Language::De), "Jan \u{2019}27");

    // The past ends at the data date, the forecast and the band start there.
    assert_eq!(geo.past.len(), 10);
    assert!(close(geo.past[0].x, 76.0) && close(geo.past[0].y, y_of(1_000.0)));
    assert!(close(geo.past[9].x, 166.0));
    assert!(close(geo.expected[0].x, 166.0) && close(geo.expected[0].y, y_of(1_000.0)));
    assert!(close(geo.expected.last().unwrap().x, 676.0));
    assert_eq!(geo.band.len(), 2 * data.future.len());
    assert!(close(geo.band[0].x, 166.0) && close(geo.band[0].y, y_of(1_200.0)));
    let last = *geo.band.last().unwrap();
    assert!(close(last.x, 166.0) && close(last.y, y_of(800.0)));

    assert!(close(geo.today_x.unwrap(), 176.0));
    assert!(close(geo.buffer_y.unwrap(), y_of(500.0)));
    let (low, amount) = geo.lowest.unwrap();
    assert!(close(low.x, 176.0) && close(low.y, y_of(800.0)) && amount == eur(800));

    // Everything lies inside the plot; the buffer zone is below every line.
    for p in geo.past.iter().chain(&geo.expected).chain(&geo.band) {
        assert!((sc.left..=sc.right).contains(&p.x) && (sc.top..=sc.bottom).contains(&p.y), "{p:?}");
        assert!(p.y < geo.buffer_y.unwrap());
    }

    // Twice as wide: x stretches, y stays.
    let wide = chart::geometry(&data, chart::PAD_LEFT + 1_200.0 + chart::PAD_RIGHT, height);
    assert!(close(wide.today_x.unwrap(), 76.0 + 200.0));
    assert!(close(wide.past[0].y, geo.past[0].y));
    // Pointer back to the day.
    assert_eq!(sc.date_at(176.0), d(2026, 12, 11));
    assert_eq!(sc.date_at(0.0), d(2026, 12, 1));
    assert_eq!(sc.date_at(10_000.0), d(2027, 1, 30));
}

#[gpui::test]
fn chart_draws_in_within_450_ms(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    let progress = |cx: &VisualTestContext| read(&view, cx, |a| a.overview.probe.progress.get());
    assert!(progress(&cx) < 1.0, "starts drawing");
    finish_animations(&mut cx);
    assert!((progress(&cx) - 1.0).abs() < f32::EPSILON, "fully drawn after 450 ms");
}

#[gpui::test]
fn chart_appears_at_once_with_reduced_motion(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    cx.update(|cx| cx.set_reduce_motion(true));
    let f = demo();
    let (view, cx) = f.open(cx);
    assert!((read(&view, &cx, |a| a.overview.probe.progress.get()) - 1.0).abs() < f32::EPSILON);
    let free = read(&view, &cx, |a| a.analysis.forecast.as_ref().unwrap().free_to_spend);
    assert_eq!(read(&view, &cx, |a| a.overview.shown_amount()), Some(free));
}

#[gpui::test]
fn layout_follows_the_window_size(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (_view, mut cx) = f.open(cx);
    let wide = cx.debug_bounds("ov-chart").unwrap();
    let (hero, fact) = (cx.debug_bounds("ov-hero").unwrap(), cx.debug_bounds("ov-fact-now").unwrap());
    assert!(fact.left() > hero.left() + px(300.), "facts beside the hero when wide");
    let (next, hint) = (cx.debug_bounds("ov-next").unwrap(), cx.debug_bounds("ov-hint").unwrap());
    assert!(hint.left() >= next.right() && hint.top() == next.top(), "30 days and hint side by side");

    // Half a full-HD screen.
    cx.simulate_resize(size(px(960.), px(700.)));
    cx.run_until_parked();
    let narrow = cx.debug_bounds("ov-chart").unwrap();
    assert!(narrow.size.width < wide.size.width - px(200.), "{narrow:?} vs {wide:?}");
    assert!(narrow.size.height < wide.size.height, "height follows the window");
    let (hero, fact) = (cx.debug_bounds("ov-hero").unwrap(), cx.debug_bounds("ov-fact-now").unwrap());
    assert!(fact.top() >= hero.bottom(), "facts wrap below the hero when narrow");
    let card = cx.debug_bounds("ov-next").unwrap();
    assert!(card.right() <= px(960.), "nothing sticks out: {card:?}");
}

// ------------------------------------------------------------------ hover, account switch, past range

/// Moves the pointer onto `day` in the chart and returns the chart's bounds.
fn hover_day(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, day: NaiveDate) -> Bounds<Pixels> {
    let b = cx.debug_bounds("ov-chart").unwrap();
    let data = read(view, cx, |a| overview::chart_data(a).unwrap());
    let x = Scale::frame(data.start, data.end, f32::from(b.size.width), f32::from(b.size.height)).x(day);
    cx.simulate_mouse_move(point(b.origin.x + px(x), b.center().y), None, Modifiers::none());
    cx.run_until_parked();
    b
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

#[gpui::test]
fn tooltip_for_a_future_and_a_past_day(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    finish_animations(&mut cx);
    assert!(cx.debug_bounds("ov-tooltip").is_none());

    let june = d(2027, 6, 9);
    let chart = hover_day(&view, &mut cx, june);
    assert_eq!(read(&view, &cx, |a| a.overview.hover), Some(june));
    let total = read(&view, &cx, |a| a.analysis.forecast.as_ref().unwrap().day(june).unwrap().total);
    let lines = read(&view, &cx, |a| overview::tooltip(&overview::chart_data(a).unwrap(), june, Language::De));
    let w = |m: Money| format::money_whole(m, Currency::EUR, Language::De);
    assert_eq!(
        lines.unwrap(),
        [
            "Mi., 9. Juni 2027".to_owned(),
            format!("Erwartet {}", w(total[0])),
            format!("Spanne {} – {}", w(total[1]), w(total[2])),
        ]
    );
    let tip = cx.debug_bounds("ov-tooltip").expect("tooltip shown");
    assert!(inside(tip, chart), "{tip:?} inside {chart:?}");

    // A past day shows the real balance of both accounts together.
    let september = d(2026, 9, 9);
    hover_day(&view, &mut cx, september);
    let real: Money = read(&view, &cx, |a| {
        a.analysis.history.iter().filter_map(|(_, h)| h.iter().find(|p| p.0 == september)).map(|p| p.1).sum()
    });
    let lines = read(&view, &cx, |a| overview::tooltip(&overview::chart_data(a).unwrap(), september, Language::De));
    assert_eq!(lines.unwrap(), ["Mi., 9. September 2026".to_owned(), format!("Kontostand {}", w(real))]);
    assert!(inside(cx.debug_bounds("ov-tooltip").unwrap(), chart));

    // At the right edge the tooltip flips to the left and stays inside.
    let end = read(&view, &cx, |a| a.analysis.forecast.as_ref().unwrap().horizon_end);
    hover_day(&view, &mut cx, end);
    assert!(inside(cx.debug_bounds("ov-tooltip").unwrap(), chart));

    // In English.
    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    let lines = read(&view, &cx, |a| overview::tooltip(&overview::chart_data(a).unwrap(), june, Language::En));
    let w = |m: Money| format::money_whole(m, Currency::EUR, Language::En);
    assert_eq!(
        lines.unwrap()[1..],
        [format!("Expected {}", w(total[0])), format!("Range {} – {}", w(total[1]), w(total[2]))]
    );
    Language::De.activate();

    // Leaving the chart hides guide and tooltip.
    cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(read(&view, &cx, |a| a.overview.hover), None);
    assert!(cx.debug_bounds("ov-tooltip").is_none());
}

#[gpui::test]
fn checking_view_shows_settlement_drops_and_keeps_the_hero(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    let free = read(&view, &cx, |a| overview::hero(a).unwrap().free);
    let (checking, card) = read(&view, &cx, |a| (a.ledger.accounts[0].clone(), a.ledger.accounts[1].clone()));
    assert_eq!((checking.kind, card.kind), (AccountKind::Checking, AccountKind::CreditCard));

    click(&mut cx, "ov-view-1");
    assert_eq!(read(&view, &cx, |a| a.overview.view), Some(checking.id));
    let data = read(&view, &cx, |a| overview::chart_data(a).unwrap());
    let fc = read(&view, &cx, |a| a.analysis.forecast.clone().unwrap());
    for &(date, v) in data.future.iter().skip(1) {
        assert_eq!(v, fc.day(date).unwrap().per_account[0], "checking account values on {date}");
    }
    // Every month the card balance moves to the checking account on the settlement day: the card
    // rises (only a settlement does that) and the checking account drops by at least that balance.
    let mut drops = 0;
    for w in fc.days.windows(2).filter(|w| w[1].date > fc.today) {
        let (card_before, card_after) = (w[0].per_account[1][0], w[1].per_account[1][0]);
        if card_after > card_before {
            let checking_change = w[1].per_account[0][0] - w[0].per_account[0][0];
            assert!(card_before < eur(-100), "a month of card spending on {}", w[1].date);
            assert!(checking_change <= card_before, "settlement on {} drops the checking account", w[1].date);
            drops += 1;
        }
    }
    assert!(drops >= 12, "monthly settlement drops: {drops}");
    assert!(data.buffer.is_some() && data.lowest.is_some());
    assert!(cx.debug_bounds("ov-legend-buffer").is_some());
    // The hero still shows all accounts.
    assert_eq!(read(&view, &cx, |a| overview::hero(a).unwrap().free), free);

    // The card: a sawtooth that returns to about zero every month, no buffer.
    click(&mut cx, "ov-view-2");
    let data = read(&view, &cx, |a| overview::chart_data(a).unwrap());
    let resets = data.future.windows(2).filter(|w| w[1].1[0] > w[0].1[0] && w[1].1[0] > eur(-50)).count();
    assert!(resets >= 12, "card resets: {resets}");
    assert!(data.buffer.is_none() && data.lowest.is_none());
    assert!(cx.debug_bounds("ov-legend-buffer").is_none());

    click(&mut cx, "ov-view-0");
    assert_eq!(read(&view, &cx, |a| a.overview.view), None);
    let data = read(&view, &cx, |a| overview::chart_data(a).unwrap());
    assert_eq!(data.lowest, Some(fc.lowest));
}

#[gpui::test]
fn past_range_is_stored_and_limited_to_the_history(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let today = f.today.unwrap();
    let (view, mut cx) = f.open(cx);
    let start = |cx: &VisualTestContext| read(&view, cx, |a| overview::chart_data(a).unwrap().start);
    assert_eq!(start(&cx), today - Months::new(6), "6 months by default");
    click(&mut cx, "ov-past-2");
    assert_eq!(start(&cx), today - Months::new(12), "14 months imported, 12 shown");
    let data = read(&view, &cx, |a| overview::chart_data(a).unwrap());
    assert_eq!(data.past.first().map(|p| p.0), Some(today - Months::new(12)));
    click(&mut cx, "ov-past-0");
    assert_eq!(start(&cx), today - Months::new(3));
    assert_eq!(SettingsFile::new(&f.settings_path).load().forecast.past_months, 3);
}

/// An account without any balance counts from zero; the overview says so and names it.
#[gpui::test]
fn an_account_without_a_balance_is_named(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let today = d(2026, 12, 10);
    let mut f = Fixture::seeded(|s| {
        let acc = s
            .create_account(&NewAccount {
                identifier: "DE02120300000000202051".into(),
                name: "Girokonto".into(),
                kind: AccountKind::Checking,
                settlement_account: None,
                currency: Currency::EUR,
            })
            .unwrap()
            .id;
        let tx = TransactionData {
            booking_date: today - Days::new(3),
            amount: eur(-50),
            currency: "EUR".into(),
            ..TransactionData::default()
        };
        let batch = ImportBatch { file_name: "a.xml", file_sha256: "a", transactions: &[tx], ..ImportBatch::default() };
        s.import_batch(acc, &batch).unwrap();
    });
    f.today = Some(today);
    let (view, mut cx) = f.open(cx);
    let hero = read(&view, &cx, |a| hero_plain(a).unwrap());
    assert_eq!(
        hero.no_balance.as_deref(),
        Some(
            "Für Girokonto ist kein Kontostand bekannt, die Vorhersage beginnt dort bei 0 €. Trag den Kontostand unter Konten ein."
        )
    );
    assert!(cx.debug_bounds("ov-no-balance").is_some());
}

#[gpui::test]
fn past_range_stops_at_the_first_import(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let today = d(2026, 12, 10);
    let first = today - Days::new(60);
    let mut f = Fixture::seeded(|s| {
        let acc = s
            .create_account(&NewAccount {
                identifier: "DE02120300000000202051".into(),
                name: "Girokonto".into(),
                kind: AccountKind::Checking,
                settlement_account: None,
                currency: Currency::EUR,
            })
            .unwrap()
            .id;
        let tx = TransactionData {
            booking_date: first,
            amount: eur(-50),
            currency: "EUR".into(),
            ..TransactionData::default()
        };
        let balance = Balance { date: today - Days::new(2), amount: eur(1_000), kind: BalanceKind::ClosingBooked };
        s.import_batch(
            acc,
            &ImportBatch {
                file_name: "a.xml",
                file_sha256: "a",
                balances: &[balance],
                transactions: &[tx],
                ..ImportBatch::default()
            },
        )
        .unwrap();
    });
    f.today = Some(today);
    let (view, mut cx) = f.open(cx);
    click(&mut cx, "ov-past-2");
    assert_eq!(read(&view, &cx, |a| overview::chart_data(a).unwrap().start), first);
    // No series, nothing waiting: the hint is hidden and the list says so.
    assert!(cx.debug_bounds("ov-hint").is_none());
    assert!(cx.debug_bounds("ov-next").is_some());
}

// ------------------------------------------------------------------ next 30 days, review hint

#[gpui::test]
fn rent_row_in_the_next_30_days(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    let key = read(&view, &cx, |a| {
        a.analysis.series.iter().find(|s| s.name.starts_with("Hausverwaltung Berger")).unwrap().key().clone()
    });
    view.update(&mut cx, |a, cx| a.update_series_decision(&key, |d| d.user_name = Some("Miete".into()), cx));
    cx.run_until_parked();

    let rows = read(&view, &cx, overview::upcoming);
    let (i, rent) = rows.iter().enumerate().find(|(_, r)| r.name == "Miete").expect("rent listed");
    assert_eq!(
        (rent.date.as_str(), rent.note.as_str(), rent.amount.as_str(), rent.tone),
        ("1. Jan", "sicher erkannt", "−1\u{a0}150 €", Tone::Out)
    );
    assert!(cx.debug_bounds(leak(format!("ov-row-{i}"))).is_some());
    let salary = rows.iter().find(|r| r.name.starts_with("Muster Software")).expect("salary listed");
    assert!(salary.amount.starts_with('+') && salary.tone == Tone::In, "{salary:?}");
    assert!(rows.iter().all(|r| r.tag.is_none() || r.name.contains("Abrechnung")));

    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    let rows = read(&view, &cx, overview::upcoming);
    let rent = rows.iter().find(|r| r.name == "Miete").unwrap();
    assert_eq!(
        (rent.date.as_str(), rent.note.as_str(), rent.amount.as_str()),
        ("1 Jan", "detected with certainty", "−€1\u{a0}150")
    );
    Language::De.activate();
}

#[gpui::test]
fn settlement_row_is_a_transfer_of_zero_in_the_total(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    let rows = read(&view, &cx, overview::upcoming);
    let (i, row) = rows.iter().enumerate().find(|(_, r)| r.tag.is_some()).expect("settlement listed");
    assert_eq!(row.name, "Kreditkarte Abrechnung");
    assert_eq!(row.tag.as_deref(), Some("Umbuchung"));
    assert_eq!(row.amount, "±0 €");
    assert_eq!(row.tone, Tone::Neutral);
    assert_eq!(row.note, "verschiebt nur Geld zwischen deinen Konten");
    assert!(cx.debug_bounds(leak(format!("ov-row-{i}"))).is_some());
    assert!(row.date.ends_with("Jan"), "settled early in January: {}", row.date);

    // Seen from the checking account the money leaves; seen from the card it arrives.
    click(&mut cx, "ov-view-1");
    let checking_row = read(&view, &cx, overview::upcoming).into_iter().find(|r| r.tag.is_some()).unwrap();
    assert!(checking_row.amount.starts_with('\u{2212}') && checking_row.tone == Tone::Out, "{checking_row:?}");
    click(&mut cx, "ov-view-2");
    let card_rows = read(&view, &cx, overview::upcoming);
    let card_row = card_rows.iter().find(|r| r.tag.is_some()).unwrap();
    assert!(card_row.amount.starts_with('+') && card_row.tone == Tone::In, "{card_row:?}");
    assert_eq!(card_row.amount.trim_start_matches('+'), checking_row.amount.trim_start_matches('\u{2212}'));
    assert!(card_rows.iter().all(|r| r.tag.is_some() || !r.name.starts_with("Hausverwaltung")), "only card rows");

    click(&mut cx, "ov-view-0");
    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    let row = read(&view, &cx, overview::upcoming).into_iter().find(|r| r.tag.is_some()).unwrap();
    assert_eq!(
        (row.name.as_str(), row.tag.as_deref(), row.amount.as_str()),
        ("Kreditkarte settlement", Some("Transfer"), "±€0")
    );
    Language::De.activate();
}

#[gpui::test]
fn review_hint_counts_and_hides_at_zero(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = f.open(cx);
    let n = read(&view, &cx, RestgeldApp::review_count);
    assert!(n > 1, "the demo has detections to review");
    assert_eq!(
        read(&view, &cx, overview::review_hint).as_deref(),
        Some(format!("{n} erkannte Umsätze zählen schon mit, sind aber noch nicht bestätigt.").as_str())
    );
    assert!(cx.debug_bounds("ov-hint").is_some());

    view.update(&mut cx, |a, cx| a.update_forecast_prefs(|p| p.detection_mode = DetectionMode::OnlyConfirmed, cx));
    assert_eq!(
        read(&view, &cx, overview::review_hint).as_deref(),
        Some(format!("{n} erkannte Umsätze warten auf deine Bestätigung und zählen noch nicht mit.").as_str())
    );
    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    assert_eq!(
        read(&view, &cx, overview::review_hint).as_deref(),
        Some(format!("{n} detected transactions are waiting for your confirmation and do not count yet.").as_str())
    );
    view.update(&mut cx, |a, cx| a.set_language(Language::De, cx));

    click(&mut cx, "ov-hint-go");
    assert_eq!(read(&view, &cx, RestgeldApp::tab), Tab::Detected);
    cx.simulate_keystrokes("ctrl-1");

    // Confirm everything: nothing waits, the card disappears.
    let keys = read(&view, &cx, |a| {
        a.analysis.series.iter().filter(|s| s.section == Section::Review).map(|s| s.key().clone()).collect::<Vec<_>>()
    });
    for key in keys {
        view.update(&mut cx, |a, cx| a.update_series_decision(&key, |d| d.decision = UserDecision::Confirmed, cx));
    }
    cx.run_until_parked();
    assert_eq!(read(&view, &cx, RestgeldApp::review_count), 0);
    assert_eq!(read(&view, &cx, overview::review_hint), None);
    assert!(cx.debug_bounds("ov-hint").is_none());
    assert!(cx.debug_bounds("ov-next").is_some());
}
