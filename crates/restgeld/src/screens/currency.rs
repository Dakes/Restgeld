//! The currency list (currency: Currency list), on the welcome screen and in the settings:
//! a search field over every currency, each with code, symbol and its name in its own language.

use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};
use restgeld_core::Currency;

use crate::{app::RestgeldApp, scrollbar::scrollbar, theme::Theme, ui};

/// The currencies whose code, symbol or name contain `query`, in list order.
pub fn filtered(query: &str) -> Vec<Currency> {
    Currency::all().filter(|c| c.matches(query)).collect()
}

/// "CHF · Schweizer Franken" (the symbol is left out when it is the code).
pub fn label(c: Currency) -> String {
    if c.symbol() == c.code() {
        format!("{} · {}", c.code(), c.name())
    } else {
        format!("{} · {} · {}", c.code(), c.symbol(), c.name())
    }
}

/// Search field and the scrolling list; `selected` is marked, a click calls `pick`.
/// `none` is the text for a search without a match.
pub fn picker(
    app: &RestgeldApp,
    selected: Currency,
    none: String,
    pick: fn(&mut RestgeldApp, Currency, &mut Context<RestgeldApp>),
    cx: &mut Context<RestgeldApp>,
) -> Div {
    let t = app.theme;
    let query = app.currency_search.read(cx).text().to_owned();
    let found = filtered(&query);
    let mut list =
        div().id("currency-list").debug_selector(|| "currency-list".into()).flex().flex_col().max_h(px(264.)).p(px(4.));
    if found.is_empty() {
        list = list.child(div().px(px(14.)).py(px(12.)).text_color(t.ink3).child(none));
    }
    for c in found {
        list = list.child(row(&t, c, c == selected, cx.listener(move |this, _, _, cx| pick(this, c, cx))));
    }
    let area = &app.currency_scroll;
    let list = div()
        .relative()
        .rounded(px(12.))
        .border_1()
        .border_color(t.line)
        .child(area.track_nested(list))
        .child(scrollbar(&t, area, "currency-list", 12.));
    div().flex().flex_col().gap(px(8.)).child(app.currency_search.clone()).child(list)
}

fn row(
    t: &Theme,
    c: Currency,
    selected: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let id = format!("currency-{}", c.code());
    let selector = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || selector.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(selected, |d| d.bg(t.soft(t.accent)))
        .when(!selected, |d| d.hover(|s| s.bg(t.control_bg())))
        .on_click(on_click)
        .child(div().w(px(44.)).flex_none().font_weight(FontWeight::SEMIBOLD).child(c.code()))
        .child(div().w(px(52.)).flex_none().text_color(t.ink2).child(c.symbol()))
        .child(div().flex_1().min_w_0().truncate().child(c.name()))
        .children(selected.then(|| ui::icon_el("check", 16., t.accent)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_filter() {
        let get = |code| Currency::from_code(code).unwrap();
        assert_eq!(label(get("EUR")), "EUR · € · Euro");
        assert_eq!(label(get("CHF")), "CHF · Schweizer Franken");
        assert_eq!(filtered("")[0], Currency::EUR);
        assert_eq!(filtered("frank").iter().map(|c| c.code()).collect::<Vec<_>>(), ["CHF"]);
        assert_eq!(filtered("no such currency"), []);
    }
}
