//! "Detected" (detection-review spec): series cards to confirm or reject, sections, undo, the
//! group estimate choice, edit and merge dialogs, restore and the click-through to "Transactions".
//!
//! The screen keeps only view state here ([`ReviewState`]); every decision is written to the store
//! at once and the analysis recomputed (design D6). Cards that leave or come back are drawn from
//! this state: a leaving card is a snapshot of its series inserted where it was, so the motion can
//! play while the series already sits in its new section.

mod actions;
pub(crate) mod card;
mod dialogs;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use chrono::{NaiveDate, Weekday};
use gpui::{
    AnimationExt, AnyElement, Context, Entity, FontWeight, IntoElement, Pixels, SharedString, Subscription, Window,
    anchored, deferred, div, point, prelude::*, px, relative,
};
use restgeld_core::{
    Money, TransactionId,
    detect::{Cadence, DetectionMode, SeriesKey},
};
use rust_i18n::t;

use crate::{
    analysis::{Section, SeriesView},
    app::RestgeldApp,
    motion,
    scrollbar::ScrollArea,
    text_input::TextInput,
    theme::Theme,
    ui,
};

use card::card_texts;

/// How long the undo toast stays (detection-review: Undo). Not an animation, so it does not
/// live in [`motion`].
pub const UNDO_WINDOW: Duration = Duration::new(5, 0);

/// Gap between cards; a collapsing card also pulls this gap in.
const CARD_GAP: f32 = 12.;

/// Height used for a card that was never drawn (reduced motion, other tab).
const FALLBACK_HEIGHT: f32 = 96.;

/// Which way a card flies: accepted cards to the right, rejected ones to the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}

impl Side {
    fn sign(self) -> f32 {
        match self {
            Side::Left => -1.,
            Side::Right => 1.,
        }
    }
}

/// A card flying out of its section after ✓ or ✗.
#[derive(Clone, Debug)]
pub(crate) struct Leaving {
    serial: u64,
    pub(crate) key: SeriesKey,
    /// The series as it looked before the decision.
    view: SeriesView,
    section: Section,
    /// Where it was drawn in its section (counting other leaving cards).
    index: usize,
    side: Side,
    started: Instant,
    height: Pixels,
}

/// A card coming back after undo, from the side it left.
#[derive(Clone, Debug)]
pub(crate) struct Entering {
    serial: u64,
    pub(crate) key: SeriesKey,
    side: Side,
    started: Instant,
    height: Pixels,
}

/// What "Undo" restores.
#[derive(Clone, Debug)]
pub(crate) struct Undo {
    pub(crate) key: SeriesKey,
    pub(crate) previous: restgeld_store::SeriesDecision,
    side: Side,
    height: Pixels,
}

/// The toast at the bottom of the window.
#[derive(Clone, Debug)]
pub(crate) struct Toast {
    serial: u64,
    pub(crate) text: String,
    pub(crate) undo: Option<Undo>,
}

/// Subscriptions of an open dialog's text fields (dropped with the dialog).
pub(crate) struct Subs(pub(crate) Vec<Subscription>);

impl std::fmt::Debug for Subs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Subs").field(&self.0.len()).finish()
    }
}

/// The open "Edit" dialog.
#[derive(Debug)]
pub(crate) struct EditForm {
    pub(crate) key: SeriesKey,
    pub(crate) name: Entity<TextInput>,
    pub(crate) day: Entity<TextInput>,
    /// Fixed series only.
    pub(crate) amount: Option<Entity<TextInput>>,
    pub(crate) cadence: Cadence,
    pub(crate) weekday: Weekday,
    pub(crate) end_of_month: bool,
    pub(crate) error: Option<SharedString>,
    /// Scroll position of the dialog.
    pub(crate) scroll: ScrollArea,
    _subs: Subs,
}

/// The open "Merge with…" dialog.
#[derive(Debug)]
pub(crate) struct MergeForm {
    /// The card the dialog was opened on; it is merged into `target`.
    pub(crate) key: SeriesKey,
    pub(crate) target: Option<SeriesKey>,
    pub(crate) name: Entity<TextInput>,
    pub(crate) error: Option<SharedString>,
    /// Scroll positions of the dialog and of its candidate list.
    pub(crate) scroll: ScrollArea,
    pub(crate) list_scroll: ScrollArea,
    _subs: Subs,
}

/// Screen state kept on the app (cards flying out, undo toast, open dialogs, ...).
#[derive(Debug, Default)]
pub struct ReviewState {
    pub(crate) leaving: Vec<Leaving>,
    pub(crate) entering: Vec<Entering>,
    pub(crate) toast: Option<Toast>,
    pub(crate) show_rejected: bool,
    pub(crate) show_ended: bool,
    pub(crate) edit: Option<EditForm>,
    pub(crate) merge: Option<MergeForm>,
    /// Focus the first field of a dialog on the next render (needs a `Window`).
    focus_dialog: Cell<bool>,
    /// Last drawn height of every card, for the collapse.
    heights: Rc<RefCell<HashMap<SeriesKey, Pixels>>>,
    serial: u64,
    /// Texts of the last frame by selector, so tests can read what was drawn.
    #[cfg(test)]
    pub(crate) texts: RefCell<HashMap<String, String>>,
}

impl ReviewState {
    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    fn height(&self, key: &SeriesKey) -> Pixels {
        self.heights.borrow().get(key).copied().unwrap_or(px(FALLBACK_HEIGHT))
    }

    /// Remembers a drawn text for tests; free in release builds.
    fn note(&self, selector: &str, text: &str) {
        #[cfg(test)]
        self.texts.borrow_mut().insert(selector.to_owned(), text.to_owned());
        #[cfg(not(test))]
        let _ = (self, selector, text);
    }

    /// Where `key` is drawn in `section` right now: its place among the live cards of that
    /// section with the cards still leaving it in between.
    fn drawn_index(&self, series: &[SeriesView], section: Section, key: &SeriesKey) -> usize {
        let live: Vec<Option<&SeriesKey>> =
            series.iter().filter(|s| s.section == section).map(|s| Some(s.key())).collect();
        let leaving = self.leaving.iter().filter(|l| l.section == section).map(|l| (l.index, None)).collect();
        interleave(live, leaving).iter().position(|k| *k == Some(key)).unwrap_or(0)
    }

    /// Forgets a card that has left; cards leaving below it move up one place.
    fn finish_leaving(&mut self, serial: u64) {
        let Some(pos) = self.leaving.iter().position(|l| l.serial == serial) else { return };
        let done = self.leaving.remove(pos);
        for l in &mut self.leaving {
            if l.section == done.section && l.index > done.index {
                l.index -= 1;
            }
        }
    }

    /// The text drawn under `selector` in the last frame.
    #[cfg(test)]
    pub(crate) fn text(&self, selector: &str) -> Option<String> {
        self.texts.borrow().get(selector).cloned()
    }
}

/// How a card is drawn in this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Motion {
    Still,
    /// Moved sideways by `offset` times its width (negative = left), faded to `opacity`.
    Shifted {
        offset: f32,
        opacity: f32,
        ring: Option<Ring>,
    },
    /// Only the space of the card, `fraction` of its height (collapsing or opening).
    Gap {
        height: Pixels,
        fraction: f32,
    },
}

/// Coloured ring around a card that was just decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ring {
    Accept,
    Reject,
}

/// How far a card flies before it is gone (design D6: ±70 % of its width).
const FLY_DISTANCE: f32 = 0.7;

fn ease_in(p: f32) -> f32 {
    p * p
}

fn ease_out(p: f32) -> f32 {
    1. - (1. - p) * (1. - p)
}

fn progress(elapsed: Duration, of: Duration) -> f32 {
    (elapsed.as_secs_f32() / of.as_secs_f32()).clamp(0., 1.)
}

/// A leaving card `elapsed` after the click: flies out (ease-in) in [`motion::FLY`], then its gap
/// closes (ease-out) in [`motion::COLLAPSE`]. `None` once it is gone.
pub(crate) fn leaving_motion(elapsed: Duration, side: Side, height: Pixels) -> Option<Motion> {
    let ring = Some(if side == Side::Right { Ring::Accept } else { Ring::Reject });
    if elapsed < motion::FLY {
        let e = ease_in(progress(elapsed, motion::FLY));
        Some(Motion::Shifted { offset: side.sign() * FLY_DISTANCE * e, opacity: 1. - e, ring })
    } else if elapsed < motion::FLY + motion::COLLAPSE {
        let e = ease_out(progress(elapsed.saturating_sub(motion::FLY), motion::COLLAPSE));
        Some(Motion::Gap { height, fraction: 1. - e })
    } else {
        None
    }
}

/// A card coming back: its gap opens in [`motion::COLLAPSE`], then it slides in from `side` in
/// [`motion::FLY`]. [`Motion::Still`] once it is in place.
pub(crate) fn entering_motion(elapsed: Duration, side: Side, height: Pixels) -> Motion {
    if elapsed < motion::COLLAPSE {
        Motion::Gap { height, fraction: ease_out(progress(elapsed, motion::COLLAPSE)) }
    } else if elapsed < motion::COLLAPSE + motion::FLY {
        let e = ease_out(progress(elapsed.saturating_sub(motion::COLLAPSE), motion::FLY));
        Motion::Shifted { offset: side.sign() * FLY_DISTANCE * (1. - e), opacity: e, ring: None }
    } else {
        Motion::Still
    }
}

/// Selector of a section's count, e.g. `count-review`.
fn section_slug(section: Section) -> &'static str {
    match section {
        Section::Review => "review",
        Section::Sure => "sure",
        Section::Rejected => "rejected",
        Section::Ended => "ended",
    }
}

/// Member `(date, amount)` pairs of every series, oldest first, for the basis lines.
fn member_amounts(app: &RestgeldApp) -> HashMap<TransactionId, (NaiveDate, Money)> {
    app.ledger.transactions.iter().map(|tx| (tx.id, (tx.data.booking_date, tx.data.amount))).collect()
}

/// One entry of a section list: a live series or a card that is leaving it.
enum Entry<'a> {
    Live(&'a SeriesView),
    Leaving(&'a Leaving),
}

/// Live entries in order with the leaving ones put back at their drawn index.
fn interleave<T>(mut live: Vec<T>, mut leaving: Vec<(usize, T)>) -> Vec<T> {
    leaving.sort_by_key(|(i, _)| *i);
    for (i, item) in leaving {
        let at = i.min(live.len());
        live.insert(at, item);
    }
    live
}

/// The cards of one section with leaving cards at their old place. Sets `animating` while any
/// card moves.
fn section_cards(
    app: &RestgeldApp,
    section: Section,
    now: Instant,
    members: &HashMap<TransactionId, (NaiveDate, Money)>,
    animating: &mut bool,
    cx: &mut Context<RestgeldApp>,
) -> Vec<AnyElement> {
    let live = app.analysis.series.iter().filter(|s| s.section == section).map(Entry::Live).collect();
    let leaving =
        app.review.leaving.iter().filter(|l| l.section == section).map(|l| (l.index, Entry::Leaving(l))).collect();
    let lang = app.language;
    let mut out = vec![];
    for entry in interleave(live, leaving) {
        match entry {
            Entry::Live(view) => {
                let motion = app.review.entering.iter().find(|e| &e.key == view.key()).map_or(Motion::Still, |e| {
                    entering_motion(now.saturating_duration_since(e.started), e.side, e.height)
                });
                if motion != Motion::Still {
                    *animating = true;
                }
                let texts = card_texts(view, &series_members(view, members), app.currency(), lang);
                out.push(card::render(app, view, &texts, motion, false, cx));
            }
            Entry::Leaving(l) => {
                let Some(motion) = leaving_motion(now.saturating_duration_since(l.started), l.side, l.height) else {
                    continue;
                };
                *animating = true;
                let texts = card_texts(&l.view, &series_members(&l.view, members), app.currency(), lang);
                out.push(card::render(app, &l.view, &texts, motion, true, cx));
            }
        }
    }
    out
}

fn series_members(view: &SeriesView, members: &HashMap<TransactionId, (NaiveDate, Money)>) -> Vec<(NaiveDate, Money)> {
    view.detected.members.iter().filter_map(|id| members.get(id).copied()).collect()
}

fn section_header(app: &RestgeldApp, section: Section, title: String, extra: Option<String>) -> gpui::Div {
    let t = app.theme;
    let n = app.analysis.series.iter().filter(|s| s.section == section).count();
    let count_sel = format!("count-{}", section_slug(section));
    app.review.note(&count_sel, &n.to_string());
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(px(10.))
        .mt(px(28.))
        .mb(px(14.))
        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title))
        .child(
            div().debug_selector(move || count_sel.clone()).text_size(px(14.)).text_color(t.ink3).child(n.to_string()),
        )
        .children(extra.map(|e| div().text_size(px(14.)).text_color(t.ink3).child(e)))
}

/// "Rejected" / "Ended": a header that opens and closes the list.
fn collapsible(
    app: &RestgeldApp,
    section: Section,
    open: bool,
    cards: Vec<AnyElement>,
    cx: &mut Context<RestgeldApp>,
) -> Option<AnyElement> {
    let t = app.theme;
    let n = app.analysis.series.iter().filter(|s| s.section == section).count();
    if n == 0 {
        return None;
    }
    let slug = section_slug(section);
    let rejected = section == Section::Rejected;
    let title = if rejected { t!("review.section.rejected") } else { t!("review.section.ended") }.to_string();
    let count_sel = format!("count-{slug}");
    app.review.note(&count_sel, &n.to_string());
    let toggle_sel = format!("toggle-{slug}");
    let toggle = card::handler(cx, move |this, _, cx| {
        let open = if rejected { &mut this.review.show_rejected } else { &mut this.review.show_ended };
        *open = !*open;
        cx.notify();
    });
    let header = div()
        .id(SharedString::from(toggle_sel.clone()))
        .debug_selector(move || toggle_sel.clone())
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(px(10.))
        .mt(px(28.))
        .mb(px(14.))
        .cursor_pointer()
        .on_click(move |e, w, cx| toggle(e, w, cx))
        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title))
        .child(
            div().debug_selector(move || count_sel.clone()).text_size(px(14.)).text_color(t.ink3).child(n.to_string()),
        )
        .child(
            div()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.accent)
                .child(if open { t!("review.hide") } else { t!("review.show") }.to_string()),
        );
    Some(
        div()
            .child(header)
            .when(open, |d| d.child(div().flex().flex_col().gap(px(CARD_GAP)).children(cards)))
            .into_any_element(),
    )
}

/// Lead text per detection mode.
fn lead(app: &RestgeldApp) -> String {
    let prefs = app.settings.forecast;
    match prefs.detection_mode {
        DetectionMode::OnlyConfirmed => t!("review.lead.confirmed").to_string(),
        DetectionMode::Automatic if prefs.threshold > 0 => {
            t!("review.lead.auto_threshold", n = prefs.threshold).to_string()
        }
        DetectionMode::Automatic => t!("review.lead.auto").to_string(),
    }
}

fn empty_card(t: &Theme, selector: &'static str, text: String) -> AnyElement {
    ui::card(t)
        .debug_selector(move || selector.into())
        .p(px(28.))
        .flex()
        .justify_center()
        .text_color(t.ink2)
        .child(text)
        .into_any_element()
}

pub fn render(app: &RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    #[cfg(test)]
    app.review.texts.borrow_mut().clear();
    let now = cx.background_executor().now();
    let members = member_amounts(app);
    let mut animating = false;

    let review = section_cards(app, Section::Review, now, &members, &mut animating, cx);
    let sure = section_cards(app, Section::Sure, now, &members, &mut animating, cx);
    let rejected = if app.review.show_rejected {
        section_cards(app, Section::Rejected, now, &members, &mut animating, cx)
    } else {
        vec![]
    };
    let ended = if app.review.show_ended {
        section_cards(app, Section::Ended, now, &members, &mut animating, cx)
    } else {
        vec![]
    };
    if animating && !cx.reduce_motion() {
        window.request_animation_frame();
    }

    let review_list = if review.is_empty() {
        app.review.note("review-empty", &t!("review.empty"));
        vec![empty_card(&t, "review-empty", t!("review.empty").to_string())]
    } else {
        review
    };
    let sure_list =
        if sure.is_empty() { vec![empty_card(&t, "sure-empty", t!("review.sure_empty").to_string())] } else { sure };

    let toast = toast(app, window, cx);
    let dialog = dialogs::render(app, window, cx);
    div()
        .id("screen-detected")
        .debug_selector(|| "screen-detected".into())
        // As wide as the content area, but never wider: without this the lead text's width would
        // count as the screen's minimum and push it out of a narrow window.
        .w(px(0.))
        .min_w(relative(1.))
        .child(ui::screen_header(&t, t!("review.title").to_string(), Some(lead(app).into())))
        .child(section_header(app, Section::Review, t!("review.section.review").to_string(), None))
        .child(div().flex().flex_col().gap(px(CARD_GAP)).children(review_list))
        .child(section_header(
            app,
            Section::Sure,
            t!("review.section.sure").to_string(),
            Some(t!("review.section.sure_hint").to_string()),
        ))
        .child(div().flex().flex_col().gap(px(CARD_GAP)).children(sure_list))
        .children(collapsible(app, Section::Rejected, app.review.show_rejected, rejected, cx))
        .children(collapsible(app, Section::Ended, app.review.show_ended, ended, cx))
        .child(div().h(px(80.))) // room for the toast below the last card
        .children(toast)
        .children(dialog)
}

/// The undo toast, centred at the bottom of the window.
fn toast(app: &RestgeldApp, window: &Window, cx: &mut Context<RestgeldApp>) -> Option<AnyElement> {
    let toast = app.review.toast.as_ref()?;
    let t = app.theme;
    let viewport = window.viewport_size();
    app.review.note("review-toast", &toast.text);
    let undo = toast.undo.is_some().then(|| {
        let on_undo = card::handler(cx, |this, _, cx| this.undo_review(cx));
        div()
            .id("toast-undo")
            .debug_selector(|| "toast-undo".into())
            .px(px(10.))
            .py(px(6.))
            .rounded(px(9.))
            .bg(t.paper.opacity(0.16))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|s| s.bg(t.paper.opacity(0.26)))
            .on_click(move |e, w, cx| on_undo(e, w, cx))
            .child(t!("review.undo").to_string())
    });
    let body = div()
        .id(("review-toast", toast.serial))
        .debug_selector(|| "review-toast".into())
        .max_w(viewport.width - px(32.))
        .flex()
        .items_center()
        .gap(px(16.))
        .pl(px(18.))
        .pr(px(14.))
        .py(px(12.))
        .rounded(px(14.))
        .bg(t.ink)
        .text_color(t.paper)
        .text_size(px(14.))
        .shadow_md()
        .occlude() // clicks on the toast must not reach the card below
        .child(div().min_w(px(0.)).truncate().child(toast.text.clone()))
        .children(undo)
        .with_animation(
            ("review-toast-in", toast.serial),
            gpui::Animation::new(motion::FAST).with_easing(ease_out),
            |d, e| d.opacity(e).mt(px(24. * (1. - e))),
        );
    Some(
        deferred(
            anchored()
                .position(point(px(0.), viewport.height - px(88.)))
                .child(div().w(viewport.width).flex().justify_center().child(body)),
        )
        .with_priority(1)
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_card_flies_then_collapses_within_the_budget() {
        let h = px(100.);
        let Some(Motion::Shifted { offset, opacity, ring }) = leaving_motion(Duration::ZERO, Side::Right, h) else {
            panic!("starts in place")
        };
        assert!(offset.abs() < 1e-6 && (opacity - 1.).abs() < 1e-6 && ring == Some(Ring::Accept));
        let Some(Motion::Shifted { offset, .. }) = leaving_motion(motion::FLY / 2, Side::Left, h) else { panic!() };
        assert!(offset < 0., "rejected cards fly left");
        let Some(Motion::Gap { fraction, .. }) = leaving_motion(motion::FLY + motion::COLLAPSE / 2, Side::Left, h)
        else {
            panic!("collapsing after the fly")
        };
        assert!(fraction > 0. && fraction < 1.);
        assert_eq!(leaving_motion(motion::ACTION_BUDGET, Side::Right, h), None);
    }

    #[test]
    fn entering_card_opens_then_slides_in_from_its_side() {
        let h = px(100.);
        assert!(
            matches!(entering_motion(Duration::ZERO, Side::Left, h), Motion::Gap { fraction, .. } if fraction < 1e-6)
        );
        let Motion::Shifted { offset, .. } = entering_motion(motion::COLLAPSE + motion::FLY / 4, Side::Left, h) else {
            panic!("sliding")
        };
        assert!(offset < 0., "comes back from the left");
        assert_eq!(entering_motion(motion::ACTION_BUDGET, Side::Left, h), Motion::Still);
    }
}
