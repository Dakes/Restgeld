//! Welcome, setup (first start) and unlock screens (app-shell: First-run storage choice, Unlock,
//! Forgotten password reset; currency: Currency on the welcome screen).

use gpui::{Context, FontWeight, IntoElement, SharedString, Window, div, prelude::*, px};
use rust_i18n::t;

use super::currency;
use crate::{
    app::{Gate, RestgeldApp},
    i18n::Language,
    theme::Theme,
    ui,
};

fn heading(t: &Theme, text: String) -> gpui::Div {
    div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(t.ink).child(text)
}

fn para(t: &Theme, text: String) -> gpui::Div {
    div().text_color(t.ink2).child(text)
}

fn error_line(t: &Theme, e: Option<SharedString>) -> impl IntoElement {
    div()
        .id("form-error")
        .debug_selector(|| "form-error".into())
        .min_h(px(20.))
        .text_size(px(13.5))
        .text_color(t.neg)
        .children(e)
}

fn link(t: &Theme, id: &'static str, label: String, on_click: ui::ClickHandler) -> impl IntoElement {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .text_size(px(14.))
        .text_color(t.ink2)
        .cursor_pointer()
        .hover(|s| s.text_color(t.ink))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(label)
}

/// A secondary (ghost) button.
fn ghost(t: &Theme, id: &'static str, label: String, on_click: ui::ClickHandler) -> impl IntoElement {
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
        .child(label)
}

macro_rules! handler {
    ($cx:expr, |$this:ident, $window:ident, $c:ident| $body:expr) => {{
        let entity = $cx.entity().downgrade();
        Box::new(move |_: &gpui::ClickEvent, $window: &mut Window, app: &mut gpui::App| {
            let _ = entity.update(app, |$this: &mut RestgeldApp, $c| {
                let _ = &$window;
                $body
            });
        }) as ui::ClickHandler
    }};
}

pub fn render(app: &RestgeldApp, _window: &mut Window, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let card = ui::card(&t).w_full().max_w(px(560.)).p(px(30.)).flex().flex_col().gap(px(14.));
    let body = match app.gate.clone() {
        // Always in English: the user has not picked a language yet.
        Gate::Welcome { language, currency } => {
            let en = |key: &str| t!(key, locale = "en").to_string();
            let entity = cx.entity().downgrade();
            let pick = |lang: Language| -> ui::ClickHandler {
                let entity = entity.clone();
                Box::new(move |_, _, cx| {
                    let _ = entity.update(cx, |this, cx| this.choose_welcome_language(lang, cx));
                })
            };
            let currencies =
                currency::picker(app, currency, en("currency.none"), RestgeldApp::choose_welcome_currency, cx);
            card.child(heading(&t, en("welcome.title")))
                .child(para(&t, en("welcome.body")))
                .child(div().mt(px(6.)).font_weight(FontWeight::SEMIBOLD).child(en("welcome.language")))
                .child(ui::segmented(
                    &t,
                    "welcome-language",
                    usize::from(language == Language::En),
                    vec![
                        ui::Segment { label: "Deutsch".into(), on_select: pick(Language::De) },
                        ui::Segment { label: "English".into(), on_select: pick(Language::En) },
                    ],
                ))
                .child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .justify_between()
                        .gap(px(12.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(en("welcome.currency")))
                        .child(
                            div()
                                .id("welcome-currency")
                                .debug_selector(|| "welcome-currency".into())
                                .text_color(t.ink2)
                                .child(currency::label(currency)),
                        ),
                )
                .child(currencies)
                .child(para(&t, en("welcome.hint")).text_size(px(13.)).text_color(t.ink3))
                .child(div().flex().justify_end().child(ui::button(
                    &t,
                    "welcome-continue",
                    en("welcome.continue"),
                    handler!(cx, |this, _w, c| this.finish_welcome(c)),
                )))
        }
        Gate::Busy => card.child(para(&t, t!("gate.busy").to_string())),
        Gate::Setup => card
            .child(ui::icon_el("lock", 32., t.accent))
            .child(heading(&t, t!("setup.title").to_string()))
            .child(para(&t, t!("setup.body").to_string()))
            .child(
                div()
                    .id("data-path")
                    .debug_selector(|| "data-path".into())
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(10.))
                    .bg(t.control_bg())
                    .text_size(px(13.))
                    .child(app.data_dir().display().to_string()),
            )
            .child(div().mt(px(6.)).font_weight(FontWeight::SEMIBOLD).child(t!("setup.encrypt.title").to_string()))
            .child(para(&t, t!("setup.encrypt.hint").to_string()).text_size(px(13.5)))
            .child(app.pw1.clone())
            .child(app.pw2.clone())
            .child(error_line(&t, app.form_error.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(link(
                        &t,
                        "setup-plain",
                        t!("setup.plain").to_string(),
                        handler!(cx, |this, _w, c| this.setup_plain(c)),
                    ))
                    .child(
                        ui::button(
                            &t,
                            "setup-encrypt",
                            t!("setup.encrypt.button").to_string(),
                            handler!(cx, |this, _w, c| this.setup_encrypted(c)),
                        )
                        .debug_selector(|| "setup-encrypt".into()),
                    ),
            )
            .child(para(&t, t!("setup.plain.hint").to_string()).text_size(px(13.)).text_color(t.ink3)),
        Gate::Locked { wrong_password, confirm_reset: false } => card
            .child(ui::icon_el("lock", 32., t.accent))
            .child(heading(&t, t!("unlock.title").to_string()))
            .child(app.pw1.clone())
            .child(error_line(&t, wrong_password.then(|| t!("unlock.wrong").to_string().into())))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(link(
                        &t,
                        "unlock-forgot",
                        t!("unlock.forgot").to_string(),
                        handler!(cx, |this, _w, c| this.ask_reset(true, c)),
                    ))
                    .child(
                        ui::button(
                            &t,
                            "unlock",
                            t!("unlock.button").to_string(),
                            handler!(cx, |this, _w, c| this.unlock(c)),
                        )
                        .debug_selector(|| "unlock".into()),
                    ),
            ),
        Gate::Locked { confirm_reset: true, .. } => card
            .child(heading(&t, t!("reset.title").to_string()))
            .child(para(&t, t!("reset.body").to_string()))
            .child(para(&t, t!("reset.consequence").to_string()))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.))
                    .child(ghost(
                        &t,
                        "reset-cancel",
                        t!("reset.cancel").to_string(),
                        handler!(cx, |this, _w, c| this.ask_reset(false, c)),
                    ))
                    .child(
                        div()
                            .id("reset-confirm")
                            .debug_selector(|| "reset-confirm".into())
                            .px(px(16.))
                            .py(px(10.))
                            .rounded(px(12.))
                            .bg(t.neg)
                            .text_color(t.card)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_click({
                                let h = handler!(cx, |this, _w, c| this.reset_everything(c));
                                move |e, w, cx| h(e, w, cx)
                            })
                            .child(t!("reset.confirm").to_string()),
                    ),
            ),
        Gate::Ready => card,
    };
    div().id("gate").pt(px(40.)).px(px(16.)).flex().justify_center().child(body)
}
