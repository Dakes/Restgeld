//! One module per screen.

pub mod accounts;
pub mod banks;
pub mod currency;
pub mod gate;
pub mod overview;
pub mod planned;
pub mod review;
pub mod settings;
pub mod transactions;

use gpui::{Context, IntoElement, SharedString, div, prelude::*, px};
use rust_i18n::t;

use crate::{
    app::{RestgeldApp, Tab},
    theme::Theme,
    ui,
};

/// Placeholder until the screen's change lands.
pub fn placeholder(t: &Theme, tab: Tab) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("screen-{}", tab.icon())))
        .child(ui::screen_header(t, tab.label(), Some(t!("screen.placeholder").to_string().into())))
        .child(ui::card(t).h(px(160.)))
}

/// Before the first import every data screen points to "Accounts" (accounts: Empty state).
pub fn empty(app: &RestgeldApp, tab: Tab, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let entity = cx.entity().downgrade();
    div()
        .id(SharedString::from(format!("screen-{}", tab.icon())))
        .debug_selector(|| "empty-state".into())
        .child(ui::screen_header(&t, tab.label(), None))
        .child(
            ui::card(&t)
                .p(px(30.))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(12.))
                .children(if app.ledger.foreign.is_empty() {
                    [
                        div().text_size(px(17.)).child(t!("empty.title").to_string()),
                        div().text_color(t.ink2).child(t!("empty.body").to_string()),
                    ]
                } else {
                    // Accounts exist, in another currency (currency: Accounts in another currency).
                    let setting = app.currency().code();
                    [
                        div().text_size(px(17.)).child(t!("empty.title_foreign", setting = setting).to_string()),
                        div().text_color(t.ink2).child(t!("empty.body_foreign", setting = setting).to_string()),
                    ]
                })
                .child(ui::button(
                    &t,
                    "empty-go-accounts",
                    t!("empty.button").to_string(),
                    Box::new(move |_, _, cx| {
                        let _ = entity.update(cx, |this, cx| this.select(Tab::Accounts, cx));
                    }),
                )),
        )
}
