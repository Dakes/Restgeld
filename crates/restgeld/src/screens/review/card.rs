//! One series card (detection-review: Series card, Status tag): its texts, computed purely so they
//! can be tested, and the wide flat row that shows them. The row wraps into two lines on narrow
//! windows instead of overflowing: info (name, sparkline, basis) left, figures and actions right.

use std::hash::{DefaultHasher, Hash, Hasher};

use chrono::{Datelike, NaiveDate, Weekday};
use gpui::{
    AnyElement, BoxShadow, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, SharedString, Window, canvas, div,
    prelude::*, px, relative,
};
use restgeld_core::{
    Currency, Money,
    detect::{Anchor, Cadence, EstimateChoice, SeriesKey, SeriesKind, UserDecision},
};
use rust_i18n::t;

use super::{Motion, Ring};
use crate::{
    analysis::{Section, SeriesView},
    app::RestgeldApp,
    format,
    i18n::Language,
    theme::Theme,
    ui,
};

/// Short stable id of a series for element ids and test selectors (`card-<id>`, `accept-<id>`, ...).
pub(crate) fn card_id(key: &SeriesKey) -> String {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Colour of the status tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagTone {
    Warn,
    Pos,
    Neutral,
}

/// Everything a card says, in the current language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CardTexts {
    pub name: String,
    pub rhythm: String,
    pub tag: String,
    pub tone: TagTone,
    /// Occurrence summary of fixed series.
    pub basis: Option<String>,
    /// Group options "Average …" and "Cautious …".
    pub estimate: Option<(String, String)>,
    pub confidence: String,
    pub amount: String,
    pub period: String,
}

fn weekday_key(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "mon",
        Weekday::Tue => "tue",
        Weekday::Wed => "wed",
        Weekday::Thu => "thu",
        Weekday::Fri => "fri",
        Weekday::Sat => "sat",
        Weekday::Sun => "sun",
    }
}

/// "samstags" / "on Saturdays".
pub(crate) fn weekday_adverb(w: Weekday) -> String {
    let key = format!("review.weekday.{}", weekday_key(w));
    t!(&key).into_owned()
}

/// "Sa" / "Sat".
pub(crate) fn weekday_short(w: Weekday) -> String {
    let key = format!("review.weekday_short.{}", weekday_key(w));
    t!(&key).into_owned()
}

/// Day of month as used after "um den" / "around the": `15` / `15th`.
fn day_word(day: u32, lang: Language) -> String {
    match lang {
        Language::De => day.to_string(),
        Language::En => {
            let suffix = match (day % 10, day % 100) {
                (_, 11..=13) => "th",
                (1, _) => "st",
                (2, _) => "nd",
                (3, _) => "rd",
                _ => "th",
            };
            format!("{day}{suffix}")
        }
    }
}

fn cadence_key(c: Cadence) -> &'static str {
    match c {
        Cadence::Weekly => "weekly",
        Cadence::Biweekly => "biweekly",
        Cadence::Monthly => "monthly",
        Cadence::Quarterly => "quarterly",
        Cadence::HalfYearly => "half_yearly",
        Cadence::Yearly => "yearly",
    }
}

/// "Monatlich" / "Monthly" (edit dialog).
pub(crate) fn cadence_label(c: Cadence) -> String {
    let key = format!("review.cadence.{}", cadence_key(c));
    t!(&key).into_owned()
}

/// "pro Monat" / "per month".
pub(crate) fn period_text(c: Cadence) -> String {
    let key = format!("review.period.{}", cadence_key(c));
    t!(&key).into_owned()
}

/// The rhythm in words: "monthly, around the 15th", "every 2 weeks, on Saturdays", "weekly,
/// mostly on Saturdays" (groups). `last` gives the month of yearly series.
pub(crate) fn rhythm_text(cadence: Cadence, anchor: Anchor, group: bool, last: NaiveDate, lang: Language) -> String {
    let day = |d: u32| day_word(d, lang);
    let text = match (group, cadence, anchor) {
        (true, Cadence::Weekly, Anchor::Weekday(w)) => t!("review.rhythm.group_weekly", day = weekday_adverb(w)),
        (true, Cadence::Monthly, Anchor::Day(d)) => t!("review.rhythm.group_monthly", day = day(d)),
        (true, Cadence::Monthly, Anchor::EndOfMonth) => t!("review.rhythm.group_monthly_end"),
        (_, Cadence::Weekly, Anchor::Weekday(w)) => t!("review.rhythm.weekly", day = weekday_adverb(w)),
        (_, Cadence::Biweekly, Anchor::Weekday(w)) => t!("review.rhythm.biweekly", day = weekday_adverb(w)),
        (_, Cadence::Monthly, Anchor::Day(d)) => t!("review.rhythm.monthly", day = day(d)),
        (_, Cadence::Monthly, Anchor::EndOfMonth) => t!("review.rhythm.monthly_end"),
        (_, Cadence::Quarterly, Anchor::Day(d)) => t!("review.rhythm.quarterly", day = day(d)),
        (_, Cadence::Quarterly, Anchor::EndOfMonth) => t!("review.rhythm.quarterly_end"),
        (_, Cadence::HalfYearly, Anchor::Day(d)) => t!("review.rhythm.half_yearly", day = day(d)),
        (_, Cadence::HalfYearly, Anchor::EndOfMonth) => t!("review.rhythm.half_yearly_end"),
        (_, Cadence::Yearly, Anchor::Day(d)) => {
            t!("review.rhythm.yearly", day = d, month = format::month_name(last.month0() as usize, lang))
        }
        (_, Cadence::Yearly, Anchor::EndOfMonth) => {
            t!("review.rhythm.yearly_end", month = format::month_name(last.month0() as usize, lang))
        }
        // An anchor that does not fit the cadence (never produced by the detector or the dialog).
        (_, c, _) => return cadence_label(c),
    };
    text.into_owned()
}

/// Signed amount: whole units when there are no cents (or for groups), `+` for income.
pub(crate) fn amount_text(m: Money, whole: bool, currency: Currency, lang: Language) -> String {
    let s = if whole || m.cents() % currency.unit() == 0 {
        format::money_whole(m, currency, lang)
    } else {
        format::money(m, currency, lang)
    };
    if m.cents() > 0 { format!("+{s}") } else { s }
}

/// Occurrence summary of a fixed series from its members `(date, amount)`, oldest first.
fn basis_text(view: &SeriesView, members: &[(NaiveDate, Money)], currency: Currency, lang: Language) -> String {
    let n = view.detected.members.len();
    if view.decision.user_amount.is_some() {
        return t!("review.basis.edited", n = n).into_owned();
    }
    let Some(&(_, last)) = members.last() else { return t!("review.basis.same", n = n).into_owned() };
    // Start of the trailing run at the latest amount.
    let run = members.iter().rposition(|(_, a)| *a != last).map_or(0, |i| i + 1);
    if run == 0 {
        return t!("review.basis.same", n = n).into_owned();
    }
    let old = members[run - 1].1;
    if members[..run].iter().all(|(_, a)| *a == old) {
        let month = format::month_name(members[run].0.month0() as usize, lang);
        let old = format::money_whole(old.abs(), currency, lang);
        return if last.abs() > members[run - 1].1.abs() {
            t!("review.basis.raised", n = n, month = month, old = old)
        } else {
            t!("review.basis.lowered", n = n, month = month, old = old)
        }
        .into_owned();
    }
    t!("review.basis.varies", n = n).into_owned()
}

/// The status tag (detection-review: Status tag; design D4).
fn tag(view: &SeriesView, lang: Language) -> (String, TagTone) {
    match view.section {
        Section::Review if view.counts => (t!("review.tag.counts").into_owned(), TagTone::Warn),
        Section::Review => (t!("review.tag.not_counting").into_owned(), TagTone::Neutral),
        Section::Sure if view.decision.decision == UserDecision::Confirmed => {
            (t!("review.tag.confirmed").into_owned(), TagTone::Pos)
        }
        Section::Sure => (t!("review.tag.certain").into_owned(), TagTone::Pos),
        Section::Rejected => (t!("review.tag.rejected").into_owned(), TagTone::Neutral),
        Section::Ended => {
            (t!("review.tag.ended", date = format::date(view.detected.last_date, lang)).into_owned(), TagTone::Neutral)
        }
    }
}

/// All texts of a card. `members` are the series' `(date, amount)` pairs, oldest first.
pub(crate) fn card_texts(
    view: &SeriesView,
    members: &[(NaiveDate, Money)],
    currency: Currency,
    lang: Language,
) -> CardTexts {
    let eff = view.effective();
    let group = view.is_group();
    let (tag, tone) = tag(view, lang);
    let whole = |m: Money| format::money_whole(m.abs(), currency, lang);
    let (basis, estimate) = match view.detected.kind {
        SeriesKind::Group { average, cautious, .. } => (
            None,
            Some((
                t!("review.estimate.average", amount = whole(average)).into_owned(),
                t!("review.estimate.cautious", amount = whole(cautious)).into_owned(),
            )),
        ),
        SeriesKind::Fixed { .. } => (Some(basis_text(view, members, currency, lang)), None),
    };
    CardTexts {
        name: view.name.clone(),
        rhythm: rhythm_text(eff.cadence, eff.anchor, group, view.detected.last_date, lang),
        tag,
        tone,
        basis,
        estimate,
        confidence: t!("review.confidence", n = view.detected.confidence).into_owned(),
        amount: amount_text(view.amount, group, currency, lang),
        period: period_text(eff.cadence),
    }
}

/// A click handler that updates the app and stops the click from reaching the card below.
pub(crate) fn handler(
    cx: &mut Context<RestgeldApp>,
    f: impl Fn(&mut RestgeldApp, &mut Window, &mut Context<RestgeldApp>) + 'static,
) -> ui::ClickHandler {
    let entity = cx.entity().downgrade();
    Box::new(move |_: &ClickEvent, window: &mut Window, app: &mut gpui::App| {
        app.stop_propagation();
        let _ = entity.update(app, |this, cx| f(this, window, cx));
    })
}

/// One option of a choice row (like `ui::segmented`, but wrapping and with test selectors).
pub(crate) struct Choice {
    pub selector: String,
    pub label: String,
    pub active: bool,
    pub on_click: Option<ui::ClickHandler>,
}

/// Options side by side on a pill background; wraps on narrow windows.
pub(crate) fn choice_row(t: &Theme, choices: Vec<Choice>) -> Div {
    let mut row = div().flex().flex_wrap().p(px(3.)).gap(px(2.)).rounded(px(12.)).bg(t.control_bg());
    for c in choices {
        let sel = c.selector.clone();
        row = row.child(
            div()
                .id(SharedString::from(c.selector))
                .debug_selector(move || sel.clone())
                .px(px(12.))
                .py(px(6.))
                .rounded(px(9.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(if c.active { t.ink } else { t.ink2 })
                .when(c.active, |d| d.bg(t.card).shadow_xs())
                .when_some(c.on_click, |d, f| {
                    d.cursor_pointer()
                        .when(!c.active, |d| d.hover(|s| s.text_color(t.ink)))
                        .on_click(move |e, w, cx| f(e, w, cx))
                })
                .child(c.label),
        );
    }
    row
}

/// Bars of the latest amounts (magnitudes), lowest bar 18 % high.
fn sparkline(t: &Theme, recent: &[Money]) -> Div {
    const HEIGHT: f32 = 34.;
    let max = recent.iter().map(|m| m.cents().abs()).max().unwrap_or(0).max(1);
    div().flex_none().h(px(HEIGHT)).flex().items_end().gap(px(4.)).children(recent.iter().map(|m| {
        let f = (m.cents().abs() as f32 / max as f32).max(0.18);
        div().w(px(9.)).h(px(HEIGHT * f)).rounded_t(px(3.)).rounded_b(px(1.)).bg(t.ink.opacity(0.18))
    }))
}

fn tone_color(t: &Theme, tone: TagTone) -> Option<Hsla> {
    match tone {
        TagTone::Warn => Some(t.warn),
        TagTone::Pos => Some(t.pos),
        TagTone::Neutral => None,
    }
}

/// The card of `view`. `leaving` cards are snapshots flying out: drawn without handlers.
pub(super) fn render(
    app: &RestgeldApp,
    view: &SeriesView,
    texts: &CardTexts,
    motion: Motion,
    leaving: bool,
    cx: &mut Context<RestgeldApp>,
) -> AnyElement {
    let t = app.theme;
    let id = card_id(view.key());
    let sel = format!("{}-{id}", if leaving { "leaving" } else { "card" });
    // Selectors inside a leaving card get a prefix: the series may already show elsewhere.
    let pre = if leaving { "leaving-" } else { "" };
    if let Motion::Gap { height, fraction } = motion {
        let s = sel.clone();
        return div()
            .id(SharedString::from(sel))
            .debug_selector(move || s.clone())
            .flex_none()
            .w_full()
            .h(height * fraction)
            .mb(px(-super::CARD_GAP * (1. - fraction)))
            .into_any_element();
    }
    let note = |part: &str, text: &str| app.review.note(&format!("{sel}.{part}"), text);
    note("name", &texts.name);
    note("rhythm", &texts.rhythm);
    note("tag", &texts.tag);
    note("confidence", &texts.confidence);
    note("amount", &texts.amount);
    note("period", &texts.period);
    if let Some(b) = &texts.basis {
        note("basis", b);
    }
    if let Some((avg, cautious)) = &texts.estimate {
        note("estimate-average", avg);
        note("estimate-cautious", cautious);
    }
    let interactive = !leaving;
    let key = view.key().clone();
    let on = |f: fn(&mut RestgeldApp, &SeriesKey, &mut Window, &mut Context<RestgeldApp>),
              cx: &mut Context<RestgeldApp>| {
        let k = key.clone();
        interactive.then(|| handler(cx, move |this, w, cx| f(this, &k, w, cx)))
    };

    // Name, rhythm, tag. Widths follow mockup v2 at full width, but every block may shrink and
    // the row wraps, so half a screen works too.
    let name_block = div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(2.))
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(px(180.))
        .min_w(px(0.))
        .child(div().w_full().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).truncate().child(texts.name.clone()))
        .child(div().w_full().text_size(px(13.5)).text_color(t.ink2).truncate().child(texts.rhythm.clone()))
        .child(div().mt(px(6.)).child(ui::tag(&t, texts.tag.clone(), tone_color(&t, texts.tone))));

    // Basis: occurrence summary, or the estimate choice of a group (wide enough for both options
    // on one line at full width).
    let basis_block = div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(5.))
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(px(280.))
        .min_w(px(0.))
        .text_size(px(13.))
        .text_color(t.ink2);
    let basis_block = match (&texts.basis, &texts.estimate) {
        (_, Some((avg, cautious))) => {
            let chosen = view.decision.estimate;
            let mut choice = |which: EstimateChoice, slug: &str, label: &String| {
                let k = key.clone();
                Choice {
                    selector: format!("{pre}estimate-{slug}-{id}"),
                    label: label.clone(),
                    active: chosen == which && view.decision.user_amount.is_none(),
                    on_click: interactive
                        .then(|| handler(cx, move |this, _, cx| this.set_series_estimate(&k, which, cx))),
                }
            };
            let choices = vec![
                choice(EstimateChoice::Average, "average", avg),
                choice(EstimateChoice::Cautious, "cautious", cautious),
            ];
            basis_block.child(t!("review.estimate.label").to_string()).child(choice_row(&t, choices))
        }
        (Some(b), None) => basis_block.child(b.clone()),
        (None, None) => basis_block,
    };
    // "Edit" and, for groups, "Merge with…" sit under the basis they change, so the
    // right side keeps the mockup's widths (confidence, amount, ✗ ✓).
    let basis_block = basis_block.when(matches!(view.section, Section::Review | Section::Sure), |d| {
        d.child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(16.))
                .child(link_button(
                    &t,
                    format!("{pre}edit-{id}"),
                    t!("review.edit").to_string(),
                    on(RestgeldApp::open_series_edit, cx),
                ))
                .when(view.is_group(), |d| {
                    d.child(link_button(
                        &t,
                        format!("{pre}merge-{id}"),
                        t!("review.merge").to_string(),
                        on(RestgeldApp::open_series_merge, cx),
                    ))
                }),
        )
    });

    let info = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(20.))
        .gap_y(px(12.))
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(px(600.))
        .min_w(px(0.))
        .child(name_block)
        .child(sparkline(&t, &view.recent))
        .child(basis_block);

    let conf = div()
        .flex()
        .flex_col()
        .items_end()
        .gap(px(5.))
        .w(px(120.))
        .flex_none()
        .child(div().text_size(px(13.)).text_color(t.ink2).whitespace_nowrap().child(texts.confidence.clone()))
        .child(div().w_full().h(px(6.)).rounded(px(3.)).bg(t.ink.opacity(0.10)).overflow_hidden().child(
            div().h_full().w(relative(f32::from(view.detected.confidence) / 100.)).rounded(px(3.)).bg(t.accent),
        ));
    let amount = div()
        .flex()
        .flex_col()
        .items_end()
        .min_w(px(120.))
        .flex_none()
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .text_color(if view.amount.cents() > 0 { t.pos } else { t.ink })
                .child(texts.amount.clone()),
        )
        .child(div().text_size(px(12.5)).text_color(t.ink3).whitespace_nowrap().child(texts.period.clone()));

    let mut actions = div().flex().flex_none().items_center().gap(px(8.));
    match view.section {
        Section::Review => {
            let noop = || Box::new(|_: &ClickEvent, _: &mut Window, _: &mut gpui::App| {}) as ui::ClickHandler;
            let reject = on(|this, k, _, cx| this.decide_series(k, false, cx), cx).unwrap_or_else(noop);
            let accept = on(|this, k, _, cx| this.decide_series(k, true, cx), cx).unwrap_or_else(noop);
            actions = actions
                .child(ui::decide_button(&t, false, format!("{pre}reject-{id}").into(), reject))
                .child(ui::decide_button(&t, true, format!("{pre}accept-{id}").into(), accept));
        }
        Section::Sure => {}
        Section::Rejected | Section::Ended => {
            actions = actions.child(ghost_button(
                &t,
                format!("{pre}restore-{id}"),
                t!("review.restore").to_string(),
                on(|this, k, _, cx| this.restore_series(k, cx), cx),
            ));
        }
    }

    let side = div()
        .ml_auto()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap_x(px(24.))
        .gap_y(px(12.))
        .min_w(px(0.))
        .child(conf)
        .child(amount)
        .when(view.section != Section::Sure, |d| d.child(actions));

    // Remember the drawn height for the collapse after a decision.
    let heights = app.review.heights.clone();
    let measured = key.clone();
    let measure = canvas(
        move |bounds, _, _| {
            heights.borrow_mut().insert(measured, bounds.size.height);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    let s = sel.clone();
    let mut card = ui::card(&t)
        .id(SharedString::from(sel))
        .debug_selector(move || s.clone())
        .relative()
        .w_full()
        .px(px(22.))
        .py(px(18.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(24.))
        .gap_y(px(14.))
        .child(measure)
        .child(info)
        .child(side);
    if interactive {
        let k = key.clone();
        let open = handler(cx, move |this, _, cx| this.show_series_transactions(k.clone(), cx));
        card = card
            .cursor_pointer()
            .hover(|s| s.bg(t.card.blend(t.ink.opacity(0.03))))
            .on_click(move |e, w, cx| open(e, w, cx));
    }
    if let Motion::Shifted { offset, opacity, ring } = motion {
        card = card.left(relative(offset)).opacity(opacity);
        if let Some(ring) = ring {
            let c = if ring == Ring::Accept { t.pos } else { t.neg };
            card = card.shadow(vec![BoxShadow::new(px(0.), px(0.), c).spread_radius(px(3.))]);
        }
    }
    card.into_any_element()
}

/// Text-only button in the accent colour, for actions that should not take a button's room.
fn link_button(t: &Theme, selector: String, label: String, on_click: Option<ui::ClickHandler>) -> AnyElement {
    let sel = selector.clone();
    div()
        .id(SharedString::from(selector))
        .debug_selector(move || sel.clone())
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.accent)
        .whitespace_nowrap()
        .when_some(on_click, |d, f| d.cursor_pointer().hover(|s| s.opacity(0.75)).on_click(move |e, w, cx| f(e, w, cx)))
        .child(label)
        .into_any_element()
}

/// Small secondary button with a label.
pub(crate) fn ghost_button(
    t: &Theme,
    selector: String,
    label: String,
    on_click: Option<ui::ClickHandler>,
) -> AnyElement {
    let sel = selector.clone();
    div()
        .id(SharedString::from(selector))
        .debug_selector(move || sel.clone())
        .flex_none()
        .px(px(12.))
        .py(px(6.))
        .rounded(px(10.))
        .bg(t.control_bg())
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .when_some(on_click, |d, f| d.cursor_pointer().hover(|s| s.opacity(0.85)).on_click(move |e, w, cx| f(e, w, cx)))
        .child(label)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use restgeld_core::{
        AccountId,
        detect::{DetectedSeries, Party, Sign},
    };
    use restgeld_store::SeriesDecision;

    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// The spec's Stadtwerke example: monthly around the 15th, −85 €, 7 occurrences, confidence 92.
    fn stadtwerke() -> (SeriesView, Vec<(NaiveDate, Money)>) {
        let members: Vec<_> = (6..=12).map(|m| (d(2026, m, 15), Money::euros(-85))).collect();
        let detected = DetectedSeries {
            key: SeriesKey {
                party: Party::Mandate {
                    creditor_id: "DE98ZZZ09999999999".into(),
                    mandate_ref: "SW-4711".into(),
                    via: None,
                },
                sign: Sign::Debit,
                part: None,
                currency: Some("EUR".into()),
            },
            kind: SeriesKind::Fixed { amount: Money::euros(-85) },
            cadence: Cadence::Monthly,
            anchor: Anchor::Day(15),
            members: (1..=7).map(restgeld_core::TransactionId).collect(),
            outliers: vec![],
            account: AccountId(1),
            confidence: 92,
            certain: false,
            ended: false,
            last_date: d(2026, 12, 15),
            display_name: "Stadtwerke".into(),
        };
        let view = SeriesView {
            name: "Stadtwerke".into(),
            amount: Money::euros(-85),
            counts: true,
            section: Section::Review,
            recent: members.iter().map(|m| m.1).collect(),
            decision: SeriesDecision::default(),
            detected,
            manual: false,
        };
        (view, members)
    }

    #[test]
    fn stadtwerke_card_reads_as_in_the_spec() {
        let _lock = crate::i18n::locale_lock();
        Language::De.activate();
        let (view, members) = stadtwerke();
        let texts = card_texts(&view, &members, Currency::EUR, Language::De);
        assert_eq!(texts.name, "Stadtwerke");
        assert_eq!(texts.rhythm, "monatlich, um den 15.");
        assert_eq!(texts.basis.as_deref(), Some("7 Vorkommen, immer gleich"));
        assert_eq!(texts.confidence, "Konfidenz 92 %");
        assert_eq!(texts.amount, "−85 €");
        assert_eq!(texts.period, "pro Monat");
        assert_eq!((texts.tag.as_str(), texts.tone), ("Zählt mit, noch nicht bestätigt", TagTone::Warn));

        Language::En.activate();
        let texts = card_texts(&view, &members, Currency::EUR, Language::En);
        assert_eq!(texts.rhythm, "monthly, around the 15th");
        assert_eq!(texts.basis.as_deref(), Some("7 occurrences, always the same"));
        assert_eq!(texts.confidence, "Confidence 92%");
        assert_eq!(texts.amount, "−€85");
        assert_eq!(texts.period, "per month");
        Language::De.activate();
    }

    #[test]
    fn tags_follow_counting_and_decision() {
        let _lock = crate::i18n::locale_lock();
        Language::De.activate();
        let (mut view, members) = stadtwerke();
        view.counts = false;
        assert_eq!(card_texts(&view, &members, Currency::EUR, Language::De).tag, "Zählt noch nicht mit");
        view.section = Section::Sure;
        view.detected.certain = true;
        assert_eq!(card_texts(&view, &members, Currency::EUR, Language::De).tag, "Sicher, zählt automatisch");
        view.decision.decision = UserDecision::Confirmed;
        assert_eq!(card_texts(&view, &members, Currency::EUR, Language::De).tag, "Bestätigt");
    }

    #[test]
    fn basis_describes_raises_and_variation() {
        let _lock = crate::i18n::locale_lock();
        Language::De.activate();
        let (mut view, mut members) = stadtwerke();
        for m in &mut members[4..] {
            m.1 = Money::euros(-92);
        }
        assert_eq!(
            card_texts(&view, &members, Currency::EUR, Language::De).basis.as_deref(),
            Some("7 Vorkommen, im Oktober von 85 € gestiegen")
        );
        members[1].1 = Money::euros(-80);
        assert_eq!(
            card_texts(&view, &members, Currency::EUR, Language::De).basis.as_deref(),
            Some("7 Vorkommen, Betrag schwankt")
        );
        view.decision.user_amount = Some(Money::euros(-90));
        assert_eq!(
            card_texts(&view, &members, Currency::EUR, Language::De).basis.as_deref(),
            Some("7 Vorkommen, Betrag von dir festgelegt")
        );
    }

    #[test]
    fn rhythm_phrases() {
        let _lock = crate::i18n::locale_lock();
        let last = d(2026, 3, 15);
        let cases = [
            (Cadence::Weekly, Anchor::Weekday(Weekday::Sat), false, "wöchentlich, samstags", "weekly, on Saturdays"),
            (
                Cadence::Biweekly,
                Anchor::Weekday(Weekday::Fri),
                false,
                "alle 2 Wochen, freitags",
                "every 2 weeks, on Fridays",
            ),
            (Cadence::Monthly, Anchor::Day(1), false, "monatlich, um den 1.", "monthly, around the 1st"),
            (Cadence::Monthly, Anchor::Day(22), false, "monatlich, um den 22.", "monthly, around the 22nd"),
            (Cadence::Monthly, Anchor::Day(13), false, "monatlich, um den 13.", "monthly, around the 13th"),
            (
                Cadence::Monthly,
                Anchor::EndOfMonth,
                false,
                "monatlich, zum Monatsende",
                "monthly, at the end of the month",
            ),
            (Cadence::Quarterly, Anchor::Day(3), false, "vierteljährlich, um den 3.", "quarterly, around the 3rd"),
            (
                Cadence::HalfYearly,
                Anchor::Day(30),
                false,
                "halbjährlich, um den 30.",
                "every six months, around the 30th",
            ),
            (Cadence::Yearly, Anchor::Day(15), false, "jährlich, um den 15. März", "yearly, around 15 March"),
            (
                Cadence::Weekly,
                Anchor::Weekday(Weekday::Sat),
                true,
                "wöchentlich, meist samstags",
                "weekly, mostly on Saturdays",
            ),
            (Cadence::Monthly, Anchor::Day(12), true, "monatlich, meist um den 12.", "monthly, mostly around the 12th"),
        ];
        for (cadence, anchor, group, de, en) in cases {
            Language::De.activate();
            assert_eq!(rhythm_text(cadence, anchor, group, last, Language::De), de);
            Language::En.activate();
            assert_eq!(rhythm_text(cadence, anchor, group, last, Language::En), en);
        }
        Language::De.activate();
    }

    #[test]
    fn amounts_show_cents_only_when_there_are_some() {
        let eur = Currency::EUR;
        assert_eq!(amount_text(Money::euros(-85), false, eur, Language::De), "−85 €");
        assert_eq!(amount_text(Money::from_cents(-1_099), false, eur, Language::De), "−10,99 €");
        assert_eq!(amount_text(Money::from_cents(-8_449), true, eur, Language::De), "−84 €");
        assert_eq!(amount_text(Money::euros(3_620), false, eur, Language::De), "+3\u{a0}620 €");
        assert_eq!(
            amount_text(Money::from_cents(-1_099), false, Currency::from_code("JPY").unwrap(), Language::De),
            "−1\u{a0}099 ¥"
        );
    }

    #[test]
    fn card_ids_are_stable_and_distinct() {
        let a = SeriesKey::name("rewe", Sign::Debit);
        let b = SeriesKey::name("edeka", Sign::Debit);
        assert_eq!(card_id(&a), card_id(&a.clone()));
        assert_ne!(card_id(&a), card_id(&b));
    }
}
