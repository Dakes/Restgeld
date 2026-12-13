//! Small controls used by "Planned" and the "Forecast" settings: a wrapping segmented choice
//! with test selectors, an on/off switch, a slider, a chevron, chip buttons and amount texts.

use std::{cell::Cell, rc::Rc};

use chrono::{Datelike, NaiveDate};
use gpui::{
    App, Bounds, Context, Div, ElementId, FontWeight, Hsla, IntoElement, MouseButton, PathBuilder, Pixels,
    SharedString, Stateful, Window, canvas, div, point, prelude::*, px, relative,
};
use restgeld_core::{Currency, Money};

use crate::{app::RestgeldApp, format, i18n::Language, theme::Theme, ui};

/// A click handler that updates the app.
pub(crate) fn handler(
    cx: &Context<RestgeldApp>,
    f: impl Fn(&mut RestgeldApp, &mut Window, &mut Context<RestgeldApp>) + 'static,
) -> ui::ClickHandler {
    let entity = cx.entity().downgrade();
    Box::new(move |_, window, app| {
        let _ = entity.update(app, |this, cx| f(this, window, cx));
    })
}

/// Segmented control like [`ui::segmented`], but it wraps at narrow widths and every segment
/// carries the test selector `{id}-{index}`.
pub(crate) fn choice(
    t: &Theme,
    id: &'static str,
    selected: usize,
    segments: Vec<(SharedString, ui::ClickHandler)>,
    enabled: bool,
) -> Stateful<Div> {
    let mut row =
        div().id(id).flex().flex_wrap().p(px(3.)).gap(px(2.)).rounded(px(12.)).bg(t.control_bg()).max_w_full();
    for (i, (label, on_select)) in segments.into_iter().enumerate() {
        let active = i == selected;
        let sel = format!("{id}-{i}");
        row = row.child(
            div()
                .id(ElementId::NamedInteger(format!("{id}-seg").into(), i as u64))
                .debug_selector(move || sel.clone())
                .px(px(14.))
                .py(px(7.))
                .rounded(px(9.))
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { t.ink } else { t.ink2 })
                .when(active, |d| d.bg(t.card).shadow_xs())
                .when(enabled && !active, |d| d.cursor_pointer().hover(|s| s.text_color(t.ink)))
                .when(enabled, |d| d.on_click(move |e, w, cx| on_select(e, w, cx)))
                .child(label),
        );
    }
    row.when(!enabled, |d| d.opacity(0.5))
}

/// On/off switch.
pub(crate) fn switch(t: &Theme, id: &'static str, on: bool, on_click: ui::ClickHandler) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex_none()
        .relative()
        .w(px(46.))
        .h(px(27.))
        .rounded(px(14.))
        .bg(if on { t.accent } else { t.ink.opacity(0.18) })
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(px(if on { 22. } else { 3. }))
                .size(px(21.))
                .rounded_full()
                .bg(t.card)
                .shadow_sm(),
        )
}

/// Small secondary button (card actions).
pub(crate) fn chip(t: &Theme, id: String, label: impl Into<SharedString>, on_click: ui::ClickHandler) -> Stateful<Div> {
    let sel = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || sel.clone())
        .flex_none()
        .px(px(10.))
        .py(px(5.))
        .rounded(px(9.))
        .bg(t.control_bg())
        .text_color(t.ink2)
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.text_color(t.ink).opacity(0.9))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(label.into())
}

/// Secondary full-size button (cancel).
pub(crate) fn ghost_button(
    t: &Theme,
    id: &'static str,
    label: impl Into<SharedString>,
    on_click: ui::ClickHandler,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(t.control_bg())
        .text_color(t.ink)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(label.into())
}

/// A chevron pointing right (closed) or down (open); there is no chevron icon in the asset set.
pub(crate) fn chevron(color: Hsla, open: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let c = bounds.center();
            let (a, b) = (px(4.), px(2.));
            let mut path = PathBuilder::stroke(px(1.8));
            if open {
                path.move_to(point(c.x - a, c.y - b));
                path.line_to(point(c.x, c.y + b));
                path.line_to(point(c.x + a, c.y - b));
            } else {
                path.move_to(point(c.x - b, c.y - a));
                path.line_to(point(c.x + b, c.y));
                path.line_to(point(c.x - b, c.y + a));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .flex_none()
    .size(px(16.))
}

/// Callback of [`slider`]: the new value (0..=100).
pub(crate) type SliderChange = Rc<dyn Fn(u8, &mut Window, &mut App)>;

/// Horizontal slider from 0 to 100. While the button is down (click or drag) `on_change` gets
/// every value — keep it cheap, it runs per mouse move; `on_release` gets the final value once,
/// also when the button is released outside the slider. `dragging` is the caller's state "a drag
/// started here" (true after the first `on_change` until `on_release`); it must outlive renders.
pub(crate) fn slider(
    t: &Theme,
    id: &'static str,
    value: u8,
    enabled: bool,
    dragging: bool,
    on_change: SliderChange,
    on_release: SliderChange,
) -> Stateful<Div> {
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let value_at = {
        let bounds = bounds.clone();
        move |x: Pixels| -> u8 {
            let b = bounds.get();
            if b.size.width <= px(0.) {
                return value;
            }
            let f = ((x - b.left()) / b.size.width).clamp(0., 1.);
            (f * 100.).round() as u8
        }
    };
    let frac = f32::from(value.min(100)) / 100.;
    let tint = if enabled { t.accent } else { t.ink3 };
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .relative()
        .h(px(28.))
        .flex_1()
        .min_w(px(140.))
        .max_w(px(320.))
        .when(enabled, |d| {
            let (down, drag) = (on_change.clone(), on_change);
            let (at, at_up, at_out) = (value_at.clone(), value_at.clone(), value_at.clone());
            let (up, up_out) = (on_release.clone(), on_release);
            d.cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |e, w, cx| down(at(e.position.x), w, cx))
                // Only drags that started on this slider move it.
                .when(dragging, |d| {
                    d.on_mouse_move(move |e, w, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            drag(value_at(e.position.x), w, cx);
                        }
                    })
                    .on_mouse_up(MouseButton::Left, move |e, w, cx| up(at_up(e.position.x), w, cx))
                    .on_mouse_up_out(MouseButton::Left, move |e, w, cx| up_out(at_out(e.position.x), w, cx))
                })
        })
        .child(canvas(move |b, _, _| bounds.set(b), |_, (), _, _| {}).absolute().size_full())
        .child(div().absolute().left_0().right_0().top(px(12.)).h(px(4.)).rounded(px(2.)).bg(t.ink.opacity(0.12)))
        .child(div().absolute().left_0().top(px(12.)).h(px(4.)).rounded(px(2.)).w(relative(frac)).bg(tint))
        .child(
            div()
                .absolute()
                .top(px(5.))
                .left(relative(frac))
                .ml(px(-9.))
                .size(px(18.))
                .rounded_full()
                .bg(t.card)
                .border_2()
                .border_color(tint),
        )
}

/// Label above a field, the field, and its error below.
pub(crate) fn field(
    t: &Theme,
    label: impl Into<SharedString>,
    content: impl IntoElement,
    error: Option<SharedString>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_size(px(13.)).text_color(t.ink2).child(label.into()))
        .child(content)
        .children(error.map(|e| div().text_size(px(13.)).text_color(t.neg).child(e)))
}

/// Two controls side by side that stack when narrow.
pub(crate) fn two(a: impl IntoElement, b: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(12.))
        .child(div().flex_1().min_w(px(140.)).child(a))
        .child(div().flex_1().min_w(px(140.)).child(b))
}

/// `−1 200 €` (de) / `−€1 200` (en), or with cents when there are any; income gets a `+`.
pub(crate) fn signed_amount(m: Money, income: bool, currency: Currency, lang: Language) -> String {
    let s = if m.cents() % currency.unit() == 0 {
        format::money_whole(m, currency, lang)
    } else {
        format::money(m, currency, lang)
    };
    if income && !m.is_negative() { format!("+{s}") } else { s }
}

/// `−200 bis −600 €` (de) or `−€200 to −€600` (en).
pub(crate) fn range_amount(min: Money, max: Money, income: bool, currency: Currency, lang: Language) -> String {
    let to = rust_i18n::t!("planned.range.to");
    let (a, b) = (signed_amount(min, income, currency, lang), signed_amount(max, income, currency, lang));
    match lang {
        Language::De => format!("{} {to} {b}", a.trim_end_matches(&format!(" {}", currency.symbol()))),
        Language::En => format!("{a} {to} {b}"),
    }
}

/// `1. März 2027` (de) / `1 March 2027` (en).
pub(crate) fn long_date(d: NaiveDate, lang: Language) -> String {
    let m = format::month_name(d.month0() as usize, lang);
    match lang {
        Language::De => format!("{}. {m} {}", d.day(), d.year()),
        Language::En => format!("{} {m} {}", d.day(), d.year()),
    }
}

/// What a user types for an amount: `1200` or `412,50` (de) / `412.50` (en), always positive,
/// with the decimals of the currency.
pub(crate) fn amount_input_text(m: Money, currency: Currency, lang: Language) -> String {
    let c = m.cents().unsigned_abs();
    let unit = currency.unit().unsigned_abs();
    if c.is_multiple_of(unit) {
        (c / unit).to_string()
    } else {
        let width = currency.decimals() as usize;
        format!("{}{}{:0width$}", c / unit, format::decimal_mark(lang), c % unit)
    }
}

/// What a user types for a date: `01.03.2027`.
pub(crate) fn date_input_text(d: NaiveDate) -> String {
    d.format("%d.%m.%Y").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_texts() {
        let _lock = crate::i18n::locale_lock();
        let eur = Currency::EUR;
        Language::De.activate();
        assert_eq!(range_amount(Money::euros(-200), Money::euros(-600), false, eur, Language::De), "−200 bis −600 €");
        assert_eq!(range_amount(Money::ZERO, Money::euros(900), true, eur, Language::De), "+0 bis +900 €");
        let chf = Currency::from_code("CHF").unwrap();
        assert_eq!(range_amount(Money::euros(-200), Money::euros(-600), false, chf, Language::De), "−200 bis −600 CHF");
        Language::En.activate();
        assert_eq!(range_amount(Money::euros(-200), Money::euros(-600), false, eur, Language::En), "−€200 to −€600");
        Language::De.activate();
        assert_eq!(signed_amount(Money::from_cents(-41_250), false, eur, Language::De), "−412,50 €");
        assert_eq!(amount_input_text(Money::from_cents(-41_250), eur, Language::De), "412,50");
        assert_eq!(amount_input_text(Money::euros(1200), eur, Language::En), "1200");
        let yen = Currency::from_code("JPY").unwrap();
        assert_eq!(signed_amount(Money::from_cents(-1500), false, yen, Language::De), "−1\u{a0}500 ¥");
        assert_eq!(amount_input_text(Money::from_cents(1500), yen, Language::De), "1500");
        let dinar = Currency::from_code("KWD").unwrap();
        assert_eq!(amount_input_text(Money::from_cents(1_234_050), dinar, Language::En), "1234.050");
        let d = NaiveDate::from_ymd_opt(2027, 3, 1).unwrap();
        assert_eq!(long_date(d, Language::De), "1. März 2027");
        assert_eq!(date_input_text(d), "01.03.2027");
    }
}
