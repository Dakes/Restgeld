//! GPUI tests of the "Detected" screen (detection-review spec). They run on the demo household as
//! of 10 Dec 2026: "To review" holds Spotify and the REWE, Shell and EDEKA groups; rent, salary,
//! Stadtwerke, o2 and the sports club are certain; the gym has ended.

use chrono::NaiveDate;
use gpui::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size};
use restgeld_core::{
    Money,
    detect::{Anchor, Cadence, DetectionMode, EstimateChoice, SeriesKey, UserDecision},
};
use restgeld_store::Store;

use crate::{
    analysis::Section,
    app::{RestgeldApp, Tab},
    format,
    i18n::Language,
    motion,
    screens::review::{UNDO_WINDOW, card::card_id},
    tests::{Fixture, click, type_into},
    text_input::TextInput,
};

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()
}

fn demo() -> Fixture {
    let mut f = Fixture::seeded(|s| {
        crate::demo::seed(s, today()).unwrap();
    });
    f.today = Some(today());
    f
}

/// Opens the demo on "Detected" in a window tall enough to show every card.
fn open(f: &Fixture, cx: &mut TestAppContext) -> (Entity<RestgeldApp>, VisualTestContext) {
    let (view, mut vcx) = f.open(cx);
    vcx.simulate_resize(size(px(1500.), px(4000.)));
    vcx.simulate_keystrokes("ctrl-2");
    vcx.run_until_parked();
    assert_eq!(view.read_with(&vcx, |a, _| a.tab()), Tab::Detected);
    (view, vcx)
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn sel(prefix: &str, key: &SeriesKey) -> &'static str {
    leak(format!("{prefix}-{}", card_id(key)))
}

/// Key of the series whose name starts with `name`.
fn key(view: &Entity<RestgeldApp>, cx: &VisualTestContext, name: &str) -> SeriesKey {
    view.read_with(cx, |a, _| {
        a.analysis
            .series
            .iter()
            .find(|s| s.name.starts_with(name))
            .unwrap_or_else(|| panic!("no series {name}"))
            .key()
            .clone()
    })
}

/// A text drawn in the last frame.
fn text(view: &Entity<RestgeldApp>, cx: &VisualTestContext, selector: &str) -> Option<String> {
    view.read_with(cx, |a, _| a.review.text(selector))
}

fn card_text(view: &Entity<RestgeldApp>, cx: &VisualTestContext, key: &SeriesKey, part: &str) -> String {
    let s = format!("card-{}.{part}", card_id(key));
    text(view, cx, &s).unwrap_or_else(|| panic!("{s} not drawn"))
}

fn section_of(view: &Entity<RestgeldApp>, cx: &VisualTestContext, key: &SeriesKey) -> Option<Section> {
    view.read_with(cx, |a, _| a.analysis.series_by_key(key).map(|s| s.section))
}

fn decision(view: &Entity<RestgeldApp>, cx: &VisualTestContext, key: &SeriesKey) -> restgeld_store::SeriesDecision {
    view.read_with(cx, |a, _| a.store.as_ref().unwrap().series_decision(key).unwrap())
}

/// Draws a new frame (animations request frames, which the test platform does not deliver).
fn redraw(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

/// Moves the fake clock and draws.
fn advance(view: &Entity<RestgeldApp>, cx: &mut VisualTestContext, by: std::time::Duration) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
    redraw(view, cx);
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} not drawn"))
}

fn input_of(
    view: &Entity<RestgeldApp>,
    cx: &VisualTestContext,
    pick: impl Fn(&RestgeldApp) -> Entity<TextInput>,
) -> Entity<TextInput> {
    view.read_with(cx, |a, _| pick(a))
}

fn retype(cx: &mut VisualTestContext, input: &Entity<TextInput>, text: &str) {
    input.update(cx, TextInput::clear);
    type_into(cx, input, text);
}

// ------------------------------------------------------------------ card

#[gpui::test]
fn stadtwerke_card_texts(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let sw = key(&view, &cx, "Stadtwerke");
    let (n, conf) = view.read_with(&cx, |a, _| {
        let s = a.analysis.series_by_key(&sw).unwrap();
        (s.detected.members.len(), s.detected.confidence)
    });
    assert!(cx.debug_bounds(sel("card", &sw)).is_some());
    assert_eq!(card_text(&view, &cx, &sw, "name"), "Stadtwerke Musterstadt");
    assert_eq!(card_text(&view, &cx, &sw, "rhythm"), "monatlich, um den 15.");
    assert_eq!(card_text(&view, &cx, &sw, "basis"), format!("{n} Vorkommen, immer gleich"));
    assert_eq!(card_text(&view, &cx, &sw, "confidence"), format!("Konfidenz {conf} %"));
    assert_eq!(card_text(&view, &cx, &sw, "amount"), "−85 €");
    assert_eq!(card_text(&view, &cx, &sw, "period"), "pro Monat");
    assert_eq!(card_text(&view, &cx, &sw, "tag"), "Sicher, zählt automatisch");

    // The salary shows its raise; Spotify keeps its cents.
    let salary = key(&view, &cx, "Muster Software");
    assert_eq!(card_text(&view, &cx, &salary, "amount"), "+3\u{a0}620 €");
    assert!(card_text(&view, &cx, &salary, "basis").contains("von 3\u{a0}450 € gestiegen"));
    let spotify = key(&view, &cx, "SPOTIFY");
    assert_eq!(card_text(&view, &cx, &spotify, "amount"), "−10,99 €");

    // English follows at once.
    view.update(&mut cx, |a, cx| a.set_language(Language::En, cx));
    cx.run_until_parked();
    assert_eq!(card_text(&view, &cx, &sw, "rhythm"), "monthly, around the 15th");
    assert_eq!(card_text(&view, &cx, &sw, "period"), "per month");
    assert_eq!(card_text(&view, &cx, &sw, "amount"), "−€85");
    Language::De.activate();
}

#[gpui::test]
fn status_tags_follow_mode_and_threshold(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let spotify = key(&view, &cx, "SPOTIFY");
    let edeka = key(&view, &cx, "EDEKA");
    assert_eq!(card_text(&view, &cx, &spotify, "tag"), "Zählt mit, noch nicht bestätigt");

    view.update(&mut cx, |a, cx| a.update_forecast_prefs(|p| p.detection_mode = DetectionMode::OnlyConfirmed, cx));
    cx.run_until_parked();
    let review: Vec<SeriesKey> = view.read_with(&cx, |a, _| {
        a.analysis.series.iter().filter(|s| s.section == Section::Review).map(|s| s.key().clone()).collect()
    });
    assert_ne!(review.len(), 0);
    for k in &review {
        assert_eq!(card_text(&view, &cx, k, "tag"), "Zählt noch nicht mit");
    }

    // Automatic mode with a threshold between Spotify (75) and EDEKA (56).
    view.update(&mut cx, |a, cx| {
        a.update_forecast_prefs(
            |p| {
                p.detection_mode = DetectionMode::Automatic;
                p.threshold = 70;
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(card_text(&view, &cx, &spotify, "tag"), "Zählt mit, noch nicht bestätigt");
    assert_eq!(card_text(&view, &cx, &edeka, "tag"), "Zählt noch nicht mit");
}

#[gpui::test]
fn cards_fit_a_half_screen_window(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let keys: Vec<SeriesKey> = view.read_with(&cx, |a, _| {
        a.analysis.series.iter().filter(|s| s.section != Section::Ended).map(|s| s.key().clone()).collect()
    });
    let mut heights = vec![];
    for width in [1500., 1000., 760., 560.] {
        cx.simulate_resize(size(px(width), px(4000.)));
        cx.run_until_parked();
        let screen = bounds(&mut cx, "screen-detected");
        assert!(screen.right() <= px(width), "no horizontal overflow at {width}");
        for k in &keys {
            let card = bounds(&mut cx, sel("card", k));
            if width >= 1500. {
                // One flat row each at full width, groups with their estimate choice included.
                assert!(card.size.height < px(130.), "tall card at full width: {card:?}");
            }
            assert!(card.right() <= screen.right() + px(0.5), "card wider than the screen at {width}: {card:?}");
            let inside = |b: Bounds<Pixels>| {
                b.left() >= card.left() && b.right() <= card.right() + px(0.5) && b.bottom() <= card.bottom()
            };
            assert!(inside(bounds(&mut cx, sel("edit", k))), "edit button outside its card at {width}");
            if section_of(&view, &cx, k) == Some(Section::Review) {
                assert!(inside(bounds(&mut cx, sel("accept", k))), "✓ outside its card at {width}");
                assert!(inside(bounds(&mut cx, sel("reject", k))), "✗ outside its card at {width}");
            }
        }
        let spotify = key(&view, &cx, "SPOTIFY");
        heights.push(bounds(&mut cx, sel("card", &spotify)).size.height);
    }
    // Wide windows give flat one-line cards; narrow ones wrap instead of overflowing.
    assert!(heights[0] < px(120.), "flat card at full width: {heights:?}");
    assert!(heights[3] > heights[0], "wraps when narrow: {heights:?}");
}

// ------------------------------------------------------------------ sections

#[gpui::test]
fn mixed_state_sections(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let spotify = key(&view, &cx, "SPOTIFY");
    let tsv = key(&view, &cx, "TSV");
    let o2 = key(&view, &cx, "Telefonica");
    view.update(&mut cx, |a, cx| {
        a.decide_series(&spotify, true, cx);
        a.decide_series(&tsv, false, cx);
        a.decide_series(&o2, false, cx);
    });
    advance(&view, &mut cx, motion::ACTION_BUDGET);

    // 4 undecided (REWE, EDEKA, Shell, ARAL), 4 certain (rent, salary, Stadtwerke, savings plan)
    // + 1 confirmed, 2 rejected, 1 ended.
    assert_eq!(text(&view, &cx, "count-review").as_deref(), Some("4"));
    assert_eq!(text(&view, &cx, "count-sure").as_deref(), Some("5"));
    assert_eq!(text(&view, &cx, "count-rejected").as_deref(), Some("2"));
    assert_eq!(text(&view, &cx, "count-ended").as_deref(), Some("1"));
    assert_eq!(card_text(&view, &cx, &spotify, "tag"), "Bestätigt");

    // "To review" is sorted by confidence (highest first), "Detected with certainty" comes after it.
    let review: Vec<(SeriesKey, u8)> = view.read_with(&cx, |a, _| {
        a.analysis
            .series
            .iter()
            .filter(|s| s.section == Section::Review)
            .map(|s| (s.key().clone(), s.detected.confidence))
            .collect()
    });
    let tops: Vec<_> = review.iter().map(|(k, _)| bounds(&mut cx, sel("card", k)).top()).collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "drawn in list order");
    assert!(review.windows(2).all(|w| w[0].1 >= w[1].1), "highest confidence first: {review:?}");
    let last_review = *tops.last().unwrap();
    assert!(
        last_review < bounds(&mut cx, sel("card", &spotify)).top(),
        "\"Detected with certainty\" comes after \"To review\""
    );

    // "Rejected" and "Ended" are collapsed until opened.
    let gym = key(&view, &cx, "FitX");
    assert!(cx.debug_bounds(sel("card", &tsv)).is_none());
    assert!(cx.debug_bounds(sel("card", &gym)).is_none());
    click(&mut cx, "toggle-rejected");
    click(&mut cx, "toggle-ended");
    assert!(cx.debug_bounds(sel("card", &tsv)).is_some());
    assert!(cx.debug_bounds(sel("card", &o2)).is_some());
    assert!(cx.debug_bounds(sel("card", &gym)).is_some());
    assert!(card_text(&view, &cx, &gym, "tag").starts_with("Beendet, zuletzt am "));
    click(&mut cx, "toggle-rejected");
    assert!(cx.debug_bounds(sel("card", &tsv)).is_none());

    // Transfers (card settlements) never show here.
    let names: Vec<String> = view.read_with(&cx, |a, _| a.analysis.series.iter().map(|s| s.name.clone()).collect());
    assert!(names.iter().all(|n| !n.contains("Kreditkarte")), "{names:?}");
}

// ------------------------------------------------------------------ accept, reject, undo

#[gpui::test]
fn confirm_flies_right_within_the_budget(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let spotify = key(&view, &cx, "SPOTIFY");
    let badge = view.read_with(&cx, |a, _| a.review_count());
    let start = bounds(&mut cx, sel("card", &spotify));

    click(&mut cx, sel("accept", &spotify));
    // Stored at once: confirmed, listed under "Detected with certainty", badge one lower, still on
    // "Detected".
    assert_eq!(decision(&view, &cx, &spotify).decision, UserDecision::Confirmed);
    assert_eq!(section_of(&view, &cx, &spotify), Some(Section::Sure));
    assert_eq!(card_text(&view, &cx, &spotify, "tag"), "Bestätigt");
    assert_eq!(view.read_with(&cx, |a, _| a.review_count()), badge - 1);
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Detected, "buttons do not open Umsätze");
    assert_eq!(text(&view, &cx, "review-toast").as_deref(), Some("Bestätigt: SPOTIFY AB"));

    // The old card flies out to the right where it was ...
    let leaving = sel("leaving", &spotify);
    assert_eq!(bounds(&mut cx, leaving).origin, start.origin);
    advance(&view, &mut cx, motion::FLY / 2);
    assert!(bounds(&mut cx, leaving).left() > start.left() + px(10.), "moves right");
    // ... then its gap closes ...
    advance(&view, &mut cx, motion::FLY / 2 + motion::COLLAPSE / 2);
    let gap = bounds(&mut cx, leaving);
    assert!(gap.size.height > px(0.) && gap.size.height < start.size.height, "collapsing: {gap:?}");
    // ... and everything is over within 250 ms.
    advance(&view, &mut cx, motion::COLLAPSE / 2);
    assert!(motion::FLY + motion::COLLAPSE <= motion::ACTION_BUDGET);
    assert!(cx.debug_bounds(leaving).is_none(), "gone after {:?}", motion::ACTION_BUDGET);
    assert!(view.read_with(&cx, |a, _| a.review.leaving.is_empty()));
}

#[gpui::test]
fn reject_flies_left_and_undo_brings_it_back_from_the_left(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let shell = key(&view, &cx, "Shell");
    let start = bounds(&mut cx, sel("card", &shell));

    click(&mut cx, sel("reject", &shell));
    assert_eq!(section_of(&view, &cx, &shell), Some(Section::Rejected));
    assert!(!view.read_with(&cx, |a, _| a.analysis.series_by_key(&shell).unwrap().counts), "stops counting");
    assert_eq!(text(&view, &cx, "review-toast").as_deref(), Some("Verworfen: Shell Station"));
    advance(&view, &mut cx, motion::FLY / 2);
    assert!(bounds(&mut cx, sel("leaving", &shell)).left() < start.left() - px(10.), "moves left");
    advance(&view, &mut cx, motion::ACTION_BUDGET);
    assert!(cx.debug_bounds(sel("leaving", &shell)).is_none());
    assert!(cx.debug_bounds(sel("card", &shell)).is_none(), "Verworfen is collapsed");

    // Undo within 5 seconds: undecided again, the card returns from the left.
    advance(&view, &mut cx, UNDO_WINDOW / 2);
    click(&mut cx, "toast-undo");
    assert_eq!(decision(&view, &cx, &shell).decision, UserDecision::None);
    assert_eq!(section_of(&view, &cx, &shell), Some(Section::Review));
    assert!(cx.debug_bounds("review-toast").is_none());
    advance(&view, &mut cx, motion::COLLAPSE + motion::FLY / 4);
    assert!(bounds(&mut cx, sel("card", &shell)).left() < start.left() - px(10.), "slides in from the left");
    advance(&view, &mut cx, motion::FLY);
    assert_eq!(bounds(&mut cx, sel("card", &shell)), start, "back in place");
    assert!(view.read_with(&cx, |a, _| a.review.entering.is_empty()));
}

#[gpui::test]
fn quick_decisions_keep_their_places(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    // The first two cards under "To review", top one first.
    let (rewe, shell) = view.read_with(&cx, |a, _| {
        let mut review = a.analysis.series.iter().filter(|s| s.section == Section::Review).map(|s| s.key().clone());
        (review.next().unwrap(), review.next().unwrap())
    });
    click(&mut cx, sel("accept", &rewe));
    advance(&view, &mut cx, motion::FLY / 4);
    click(&mut cx, sel("reject", &shell));
    advance(&view, &mut cx, motion::FLY / 4);
    assert!(
        bounds(&mut cx, sel("leaving", &rewe)).top() < bounds(&mut cx, sel("leaving", &shell)).top(),
        "the second card leaves from below the first"
    );
    // The first is gone, the second still flies from its own place: above EDEKA.
    advance(&view, &mut cx, motion::FLY / 2 + motion::COLLAPSE);
    assert!(cx.debug_bounds(sel("leaving", &rewe)).is_none());
    let edeka = key(&view, &cx, "EDEKA");
    assert!(bounds(&mut cx, sel("leaving", &shell)).top() < bounds(&mut cx, sel("card", &edeka)).top());
    // The toast names the latest action.
    assert_eq!(text(&view, &cx, "review-toast").as_deref(), Some("Verworfen: Shell Station"));
}

#[gpui::test]
fn undo_toast_lasts_five_seconds(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let spotify = key(&view, &cx, "SPOTIFY");
    click(&mut cx, sel("accept", &spotify));
    advance(&view, &mut cx, UNDO_WINDOW.saturating_sub(motion::FAST));
    assert!(cx.debug_bounds("toast-undo").is_some(), "still offered");
    advance(&view, &mut cx, motion::FAST);
    assert!(cx.debug_bounds("review-toast").is_none(), "gone after 5 s");
    assert!(view.read_with(&cx, |a, _| a.review.toast.is_none()));
    assert_eq!(decision(&view, &cx, &spotify).decision, UserDecision::Confirmed, "decision kept");
}

#[gpui::test]
fn reduced_motion_removes_cards_at_once(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let spotify = key(&view, &cx, "SPOTIFY");
    click(&mut cx, sel("accept", &spotify));
    assert!(cx.debug_bounds(sel("leaving", &spotify)).is_none());
    assert!(cx.debug_bounds("toast-undo").is_some());
}

// ------------------------------------------------------------------ estimate choice

#[gpui::test]
fn group_estimate_switch_updates_the_amount(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let rewe = key(&view, &cx, "REWE");
    let (average, cautious) =
        view.read_with(&cx, |a, _| match a.analysis.series_by_key(&rewe).unwrap().detected.kind {
            restgeld_core::detect::SeriesKind::Group { average, cautious, .. } => (average, cautious),
            restgeld_core::detect::SeriesKind::Fixed { .. } => panic!("REWE is a group"),
        });
    let whole = |m: Money| format::money_whole(m, restgeld_core::Currency::EUR, Language::De);
    assert_eq!(card_text(&view, &cx, &rewe, "estimate-average"), format!("Durchschnitt {}", whole(-average)));
    assert_eq!(card_text(&view, &cx, &rewe, "estimate-cautious"), format!("Vorsichtig {}", whole(-cautious)));
    assert_eq!(card_text(&view, &cx, &rewe, "amount"), whole(cautious), "default Vorsichtig");

    click(&mut cx, sel("estimate-average", &rewe));
    assert_eq!(card_text(&view, &cx, &rewe, "amount"), whole(average));
    assert_eq!(decision(&view, &cx, &rewe).estimate, EstimateChoice::Average, "kept");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Detected);

    click(&mut cx, sel("estimate-cautious", &rewe));
    assert_eq!(card_text(&view, &cx, &rewe, "amount"), whole(cautious));
}

// ------------------------------------------------------------------ edit, merge, restore, click-through

#[gpui::test]
fn edit_salary_amount_survives_recompute_and_restart(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    {
        let (view, mut vcx) = open(&f, cx);
        let salary = key(&view, &vcx, "Muster Software");
        click(&mut vcx, sel("edit", &salary));
        assert!(vcx.debug_bounds("edit-dialog").is_some());
        let amount = input_of(&view, &vcx, |a| a.review.edit.as_ref().unwrap().amount.clone().unwrap());
        assert_eq!(amount.read_with(&vcx, |i, _| i.text().to_owned()), "3620");
        retype(&mut vcx, &amount, "3700");
        click(&mut vcx, "edit-save");
        assert!(vcx.debug_bounds("edit-dialog").is_none());
        let d = decision(&view, &vcx, &salary);
        assert_eq!(d.user_amount, Some(Money::euros(3_700)));
        assert_eq!(card_text(&view, &vcx, &salary, "amount"), "+3\u{a0}700 €");
        assert_eq!(card_text(&view, &vcx, &salary, "basis"), "14 Vorkommen, Betrag von dir festgelegt");
        view.update(&mut vcx, |a, _| a.after_data_change());
        let amount = view.read_with(&vcx, |a, _| a.analysis.series_by_key(&salary).unwrap().amount);
        assert_eq!(amount, Money::euros(3_700), "kept after re-detection");
        view.update(&mut vcx, |a, _| a.store = None);
    }
    let (view, vcx) = open(&f, cx);
    let salary = key(&view, &vcx, "Muster Software");
    assert_eq!(view.read_with(&vcx, |a, _| a.analysis.series_by_key(&salary).unwrap().amount), Money::euros(3_700));
}

#[gpui::test]
fn a_group_offers_only_weekly_and_monthly(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let rewe = key(&view, &cx, "REWE");
    let before = view.read_with(&cx, |a, _| a.analysis.series_by_key(&rewe).unwrap().clone());
    click(&mut cx, sel("edit", &rewe));
    let selectors =
        ["edit-cadence-0", "edit-cadence-1", "edit-cadence-2", "edit-cadence-3", "edit-cadence-4", "edit-cadence-5"];
    let offered: Vec<bool> = selectors.iter().map(|s| cx.debug_bounds(s).is_some()).collect();
    assert_eq!(offered, [true, false, true, false, false, false], "weekly and monthly only");
    // Switched to the other period, the group is summed per that period and keeps it.
    let (other, selector) = if before.detected.cadence == Cadence::Weekly {
        (Cadence::Monthly, "edit-cadence-2")
    } else {
        (Cadence::Weekly, "edit-cadence-0")
    };
    click(&mut cx, selector);
    click(&mut cx, "edit-save");
    cx.run_until_parked();
    let after = view.read_with(&cx, |a, _| a.analysis.series_by_key(&rewe).unwrap().clone());
    assert_eq!(after.detected.cadence, other);
    assert_ne!(after.amount, before.amount, "summed per the new period");
    assert_eq!(decision(&view, &cx, &rewe).user_cadence, Some(other));
}

#[gpui::test]
fn edit_confirms_and_reset_restores_the_detected_values(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let spotify = key(&view, &cx, "SPOTIFY");
    click(&mut cx, sel("edit", &spotify));
    let name = input_of(&view, &cx, |a| a.review.edit.as_ref().unwrap().name.clone());
    let day = input_of(&view, &cx, |a| a.review.edit.as_ref().unwrap().day.clone());
    retype(&mut cx, &name, "Spotify");
    click(&mut cx, "edit-cadence-5"); // yearly
    click(&mut cx, "edit-cadence-2"); // back to monthly
    retype(&mut cx, &day, "6");
    cx.simulate_keystrokes("enter"); // Enter saves
    cx.run_until_parked();
    let d = decision(&view, &cx, &spotify);
    assert_eq!(d.decision, UserDecision::Confirmed, "editing an undecided series confirms it");
    assert_eq!(d.user_name.as_deref(), Some("Spotify"));
    assert_eq!(d.user_cadence, None, "unchanged cadence is not stored as an edit");
    assert_eq!(d.user_anchor, Some(Anchor::Day(6)));
    assert_eq!(section_of(&view, &cx, &spotify), Some(Section::Sure));
    assert_eq!(card_text(&view, &cx, &spotify, "name"), "Spotify");
    assert_eq!(card_text(&view, &cx, &spotify, "rhythm"), "monatlich, um den 6.");

    // A weekly rhythm takes a weekday.
    click(&mut cx, sel("edit", &spotify));
    click(&mut cx, "edit-cadence-0");
    click(&mut cx, "edit-weekday-4");
    click(&mut cx, "edit-save");
    let d = decision(&view, &cx, &spotify);
    assert_eq!((d.user_cadence, d.user_anchor), (Some(Cadence::Weekly), Some(Anchor::Weekday(chrono::Weekday::Fri))));
    assert_eq!(card_text(&view, &cx, &spotify, "rhythm"), "wöchentlich, freitags");

    // Saved again unchanged, the edit stays (detection already shows the edited rhythm).
    click(&mut cx, sel("edit", &spotify));
    click(&mut cx, "edit-save");
    let d = decision(&view, &cx, &spotify);
    assert_eq!((d.user_cadence, d.user_anchor), (Some(Cadence::Weekly), Some(Anchor::Weekday(chrono::Weekday::Fri))));
    assert_eq!(card_text(&view, &cx, &spotify, "rhythm"), "wöchentlich, freitags");

    // Invalid input stays in the dialog with a message.
    click(&mut cx, sel("edit", &spotify));
    let name = input_of(&view, &cx, |a| a.review.edit.as_ref().unwrap().name.clone());
    name.update(&mut cx, TextInput::clear);
    click(&mut cx, "edit-save");
    assert!(view.read_with(&cx, |a, _| a.review.edit.as_ref().unwrap().error.is_some()));

    click(&mut cx, "edit-reset");
    let d = decision(&view, &cx, &spotify);
    assert!(!d.is_edited());
    assert_eq!(d.decision, UserDecision::Confirmed, "reset keeps the decision");
    assert_eq!(card_text(&view, &cx, &spotify, "name"), "SPOTIFY AB");
    assert_eq!(card_text(&view, &cx, &spotify, "rhythm"), "monatlich, um den 5.");

    // The name field has focus; Escape closes without saving.
    click(&mut cx, sel("edit", &spotify));
    cx.simulate_keystrokes("x escape");
    cx.run_until_parked();
    assert!(view.read_with(&cx, |a, _| a.review.edit.is_none()));
    assert_eq!(decision(&view, &cx, &spotify).user_name, None);
    // The keyboard is back with the window.
    cx.simulate_keystrokes("ctrl-4");
    assert_eq!(view.read_with(&cx, |a, _| a.tab()), Tab::Transactions);
}

#[gpui::test]
fn reject_inside_the_edit_dialog_also_for_certain_series(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let sw = key(&view, &cx, "Stadtwerke");
    click(&mut cx, sel("edit", &sw));
    click(&mut cx, "edit-reject");
    assert_eq!(section_of(&view, &cx, &sw), Some(Section::Rejected));
    assert_eq!(text(&view, &cx, "review-toast").as_deref(), Some("Verworfen: Stadtwerke Musterstadt"));
    click(&mut cx, "toast-undo");
    assert_eq!(section_of(&view, &cx, &sw), Some(Section::Sure));
}

// app-shell: Nested scrolling / Merge list in a low window
#[gpui::test]
fn the_mouse_wheel_scrolls_the_merge_list_not_the_dialog(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let edeka = key(&view, &cx, "EDEKA");
    click(&mut cx, sel("merge", &edeka));
    // Low enough that the dialog scrolls too.
    cx.simulate_resize(size(px(1320.), px(560.)));
    cx.run_until_parked();
    let row = sel("merge-target", &key(&view, &cx, "REWE"));
    let list = cx.debug_bounds("merge-list").unwrap();
    let row_before = cx.debug_bounds(row).unwrap().origin.y;
    cx.simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Lines(gpui::point(0., -3.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("merge-list").unwrap().origin.y, list.origin.y, "the dialog stays");
    assert!(cx.debug_bounds(row).unwrap().origin.y < row_before, "the list scrolls");
}

#[gpui::test]
fn merge_groups_under_a_chosen_name(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let edeka = key(&view, &cx, "EDEKA");
    let rewe = key(&view, &cx, "REWE");
    let members: Vec<_> = view.read_with(&cx, |a, _| {
        let m = |k: &SeriesKey| a.analysis.series_by_key(k).unwrap().detected.members.clone();
        let mut all = m(&edeka);
        all.extend(m(&rewe));
        all
    });

    click(&mut cx, sel("merge", &edeka));
    assert!(cx.debug_bounds("merge-dialog").is_some());
    assert!(cx.debug_bounds(sel("merge-target", &edeka)).is_none(), "not with itself");
    assert!(cx.debug_bounds(sel("merge-target", &key(&view, &cx, "Shell"))).is_some(), "other groups listed");
    click(&mut cx, "merge-ok");
    assert!(view.read_with(&cx, |a, _| a.review.merge.as_ref().unwrap().error.is_some()), "needs a target");
    click(&mut cx, sel("merge-target", &rewe));
    let name = input_of(&view, &cx, |a| a.review.merge.as_ref().unwrap().name.clone());
    retype(&mut cx, &name, "Supermarkt");
    click(&mut cx, "merge-ok");

    assert!(cx.debug_bounds("merge-dialog").is_none());
    assert!(view.read_with(&cx, |a, _| a.analysis.series_by_key(&edeka).is_none()), "one group left");
    let (name, merged) = view.read_with(&cx, |a, _| {
        let s = a.analysis.series_by_key(&rewe).unwrap();
        (s.name.clone(), s.detected.members.clone())
    });
    assert_eq!(name, "Supermarkt");
    assert!(members.iter().all(|m| merged.contains(m)), "amounts over both shops' transactions");
    assert_eq!(card_text(&view, &cx, &rewe, "name"), "Supermarkt");

    // Stored: a fresh analysis from the database keeps the merge.
    let stored = view.read_with(&cx, |a, _| a.store.as_ref().unwrap().series_merges().unwrap());
    assert_eq!(stored.get(&edeka), Some(&rewe));
}

#[gpui::test]
fn restore_rejected_and_ended(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let spotify = key(&view, &cx, "SPOTIFY");
    view.update(&mut cx, |a, cx| a.decide_series(&spotify, false, cx));
    advance(&view, &mut cx, motion::ACTION_BUDGET);
    click(&mut cx, "toggle-rejected");
    click(&mut cx, sel("restore", &spotify));
    assert_eq!(section_of(&view, &cx, &spotify), Some(Section::Review), "back under \"To review\"");
    assert!(cx.debug_bounds(sel("accept", &spotify)).is_some());

    let gym = key(&view, &cx, "FitX");
    click(&mut cx, "toggle-ended");
    click(&mut cx, sel("restore", &gym));
    let last_gym_booking = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
    assert_eq!(decision(&view, &cx, &gym).restored_at, Some(last_gym_booking));
    assert_ne!(section_of(&view, &cx, &gym), Some(Section::Ended), "active again");
    assert!(view.read_with(&cx, |a, _| a.analysis.series_by_key(&gym).unwrap().counts));
}

/// The bank data ends two days before today, so the next booking of a restored series can be
/// dated before the day of the restore. It still ends the restore: otherwise the series could
/// never end again (recurrence-detection: Ended series).
#[gpui::test]
fn restore_ends_with_the_next_booking_even_if_dated_before_the_restore(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let gym = key(&view, &cx, "FitX");
    click(&mut cx, "toggle-ended");
    click(&mut cx, sel("restore", &gym));
    assert!(decision(&view, &cx, &gym).restored_at.is_some());

    // The gym books again on 9 Dec: after the data date (8 Dec), before the restore (10 Dec).
    view.update(&mut cx, |a, _| {
        let latest = *a.analysis.series_by_key(&gym).unwrap().detected.members.last().unwrap();
        let store = a.store.as_mut().unwrap();
        let t = store.transaction(latest).unwrap().unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let moved = restgeld_core::TransactionData { booking_date: date, value_date: Some(date), ..t.data };
        let batch = restgeld_store::ImportBatch {
            file_name: "gym.xml",
            file_sha256: "gym",
            transactions: &[moved],
            ..restgeld_store::ImportBatch::default()
        };
        assert_eq!(store.import_batch(t.account_id, &batch).unwrap().new, 1);
        a.reload_ledger();
    });
    assert_eq!(decision(&view, &cx, &gym).restored_at, None, "the new booking ends the restore");
    assert_ne!(section_of(&view, &cx, &gym), Some(Section::Ended));
}

#[gpui::test]
fn card_click_opens_its_transactions(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let rewe = key(&view, &cx, "REWE");
    let card = bounds(&mut cx, sel("card", &rewe));
    cx.simulate_click(card.origin + gpui::point(px(30.), px(30.)), gpui::Modifiers::none());
    cx.run_until_parked();
    let (tab, filter) = view.read_with(&cx, |a, _| (a.tab(), a.tx_series.clone()));
    assert_eq!(tab, Tab::Transactions);
    assert_eq!(filter, Some(rewe.clone()));
    let only_rewe = view.read_with(&cx, |a, _| {
        a.ledger.transactions.iter().filter(|t| a.analysis.series_of(t.id).is_some_and(|s| s.key() == &rewe)).count()
    });
    assert!(only_rewe > 0);
}

// ------------------------------------------------------------------ badge

#[gpui::test]
fn confirming_the_last_card_hides_the_badge(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let (view, mut cx) = open(&f, cx);
    let review: Vec<SeriesKey> = view.read_with(&cx, |a, _| {
        a.analysis.series.iter().filter(|s| s.section == Section::Review).map(|s| s.key().clone()).collect()
    });
    let (last, rest) = review.split_last().unwrap();
    view.update(&mut cx, |a, cx| {
        for k in rest {
            a.decide_series(k, true, cx);
        }
    });
    advance(&view, &mut cx, motion::ACTION_BUDGET);
    assert!(cx.debug_bounds("review-badge").is_some());
    assert!(cx.debug_bounds("review-empty").is_none());

    click(&mut cx, sel("accept", last));
    assert!(cx.debug_bounds("review-badge").is_none(), "badge gone");
    assert_eq!(view.read_with(&cx, |a, _| a.review_count()), 0);
    // The empty state takes the card's place once it has left.
    advance(&view, &mut cx, motion::ACTION_BUDGET);
    assert_eq!(text(&view, &cx, "review-empty").as_deref(), Some("Alles geprüft."));
    assert!(cx.debug_bounds("review-empty").is_some());
}

#[gpui::test]
fn decisions_are_stored(cx: &mut TestAppContext) {
    let _lock = crate::i18n::locale_lock();
    let f = demo();
    let rejected = {
        let (view, mut vcx) = open(&f, cx);
        let shell = key(&view, &vcx, "Shell");
        click(&mut vcx, sel("reject", &shell));
        view.update(&mut vcx, |a, _| a.store = None);
        shell
    };
    let store = Store::open(&f.data_dir, None).unwrap();
    assert_eq!(store.series_decision(&rejected).unwrap().decision, UserDecision::Rejected);
}
