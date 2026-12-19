//! The settings screen: "Appearance" (with the currency), "Security" and "Forecast"
//! (balance-forecast: Forecast settings, detection-review: Detection mode setting, currency:
//! Currency in the settings).
//!
//! The mockup puts "Forecast" first; it comes last here so that the existing shell tests, which
//! click "Security" in a 1080 px high window without scrolling, keep working.

use std::rc::Rc;

use gpui::{Context, Entity, FontWeight, IntoElement, SharedString, Subscription, Window, div, prelude::*, px};
use restgeld_core::{
    Currency, Money,
    detect::DetectionMode,
    forecast::{self, Horizon},
};
use rust_i18n::t;

use crate::{
    analysis::Section,
    app::RestgeldApp,
    app::SecurityForm,
    format,
    i18n::Language,
    screens::{
        accounts::parse_amount,
        currency,
        planned::widgets::{self, handler},
    },
    settings::DecorationsMode,
    text_input::{TextInput, TextInputEvent},
    theme::ThemeId,
    ui::{self, Segment},
};

/// Horizons offered under "Horizon".
const HORIZONS: [u32; 3] = [6, 12, 24];

/// The "Buffer" text field; changes are saved as soon as they parse.
pub struct BufferField {
    pub input: Entity<TextInput>,
    _subscription: Subscription,
}

impl std::fmt::Debug for BufferField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BufferField").finish_non_exhaustive()
    }
}

impl BufferField {
    fn new(cents: i64, currency: Currency, lang: Language, cx: &mut Context<RestgeldApp>) -> Self {
        let input = cx.new(|cx| {
            let mut i = TextInput::plain("1000", "forecast-buffer", cx);
            i.set_text(widgets::amount_input_text(Money::from_cents(cents), currency, lang), cx);
            i
        });
        let subscription = cx.subscribe(&input, |this, input, ev: &TextInputEvent, cx| {
            if *ev == TextInputEvent::Changed {
                let text = input.read(cx).text().to_owned();
                this.set_forecast_buffer_text(&text, cx);
            }
        });
        Self { input, _subscription: subscription }
    }
}

/// The buffer a typed text means, if it is a valid non-negative amount.
pub fn parse_buffer(text: &str, currency: Currency) -> Option<Money> {
    parse_amount(text, currency).filter(|m| !m.is_negative())
}

impl RestgeldApp {
    /// The "Buffer" field changed: save when it parses, else only show the hint.
    pub fn set_forecast_buffer_text(&mut self, text: &str, cx: &mut Context<Self>) {
        match parse_buffer(text, self.currency()) {
            Some(m) if m.cents() != self.settings.forecast.buffer_cents => {
                self.update_forecast_prefs(|p| p.buffer_cents = m.cents(), cx);
            }
            _ => cx.notify(),
        }
    }

    pub fn set_forecast_horizon(&mut self, months: u32, cx: &mut Context<Self>) {
        self.update_forecast_prefs(|p| p.horizon_months = months, cx);
    }

    pub fn set_detection_mode(&mut self, mode: DetectionMode, cx: &mut Context<Self>) {
        self.update_forecast_prefs(|p| p.detection_mode = mode, cx);
    }

    /// Confidence threshold (0..=100); only takes effect in "Automatic". Saves and recomputes.
    pub fn set_detection_threshold(&mut self, value: u8, cx: &mut Context<Self>) {
        let value = value.min(100);
        self.planned.threshold_preview = None;
        if value == self.settings.forecast.threshold {
            cx.notify();
        } else {
            self.update_forecast_prefs(|p| p.threshold = value, cx);
        }
    }

    /// While the slider is dragged: show the value and its effect only (no saving, no
    /// recompute per mouse move); [`Self::set_detection_threshold`] applies it on release.
    pub fn preview_detection_threshold(&mut self, value: u8, cx: &mut Context<Self>) {
        let value = Some(value.min(100));
        if self.planned.threshold_preview != value {
            self.planned.threshold_preview = value;
            cx.notify();
        }
    }

    /// The buffer field of the settings screen, created on first use.
    pub fn forecast_buffer_input(&self, cx: &mut Context<Self>) -> Entity<TextInput> {
        let (cents, currency, lang) = (self.settings.forecast.buffer_cents, self.currency(), self.language);
        self.planned.buffer.get_or_init(|| BufferField::new(cents, currency, lang, cx)).input.clone()
    }
}

/// A settings row whose control wraps under the text when the window is narrow.
fn wide_row(
    t: &crate::theme::Theme,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    effect: Option<String>,
) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(20.))
        .gap_y(px(10.))
        .py(px(16.))
        .border_t_1()
        .border_color(t.line)
        .child(
            div()
                .flex_1()
                .min_w(px(240.))
                .flex()
                .flex_col()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title.into()))
                .child(div().text_size(px(13.5)).text_color(t.ink2).child(hint.into()))
                .children(effect.map(|e| div().mt(px(2.)).text_size(px(13.)).text_color(t.accent).child(e))),
        )
}

/// "Forecast": detection mode, buffer, horizon, unassigned estimate, and under "Advanced" the
/// confidence threshold. Every row says what its value does right now.
fn forecast_section(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let (lang, currency) = (app.language, app.currency());
    let prefs = app.settings.forecast;
    let auto = prefs.detection_mode == DetectionMode::Automatic;

    let active: Vec<_> =
        app.analysis.series.iter().filter(|s| matches!(s.section, Section::Review | Section::Sure)).collect();
    let counting = active.iter().filter(|s| s.counts).count();
    let mode_hint =
        if auto { t!("forecast_settings.mode.hint.auto") } else { t!("forecast_settings.mode.hint.confirmed") };
    let mode_effect = t!("forecast_settings.mode.effect", n = counting, total = active.len()).to_string();
    let modes = vec![
        (
            t!("forecast_settings.mode.auto").to_string().into(),
            handler(cx, |this, _, cx| this.set_detection_mode(DetectionMode::Automatic, cx)),
        ),
        (
            t!("forecast_settings.mode.confirmed").to_string().into(),
            handler(cx, |this, _, cx| this.set_detection_mode(DetectionMode::OnlyConfirmed, cx)),
        ),
    ];

    let buffer = app.forecast_buffer_input(cx);
    let buffer_ok = parse_buffer(buffer.read(cx).text(), currency).is_some();
    let buffer_effect = if buffer_ok {
        app.analysis.forecast.as_ref().map(|f| {
            t!("forecast_settings.buffer.effect", amount = format::money_whole(f.free_to_spend, currency, lang))
                .to_string()
        })
    } else {
        None
    };

    let horizon = Horizon::from_months(prefs.horizon_months).unwrap_or_default();
    let horizon_end =
        app.analysis.forecast.as_ref().map_or_else(|| forecast::horizon_end(app.today(), horizon), |f| f.horizon_end);
    let horizon_idx = HORIZONS.iter().position(|m| *m == horizon.months()).unwrap_or(1);
    let horizons = HORIZONS
        .iter()
        .map(|&m| {
            (
                t!("forecast_settings.horizon.months", n = m).to_string().into(),
                handler(cx, move |this, _, cx| this.set_forecast_horizon(m, cx)),
            )
        })
        .collect();

    let per_month =
        app.analysis.unassigned.as_ref().map(|u| format::money_whole(u.per_month.expected.abs(), currency, lang));
    let unassigned_effect = per_month.map(|amount| {
        if prefs.unassigned {
            t!("forecast_settings.unassigned.effect.on", amount = amount)
        } else {
            t!("forecast_settings.unassigned.effect.off", amount = amount)
        }
        .to_string()
    });

    let open = app.planned.advanced_open;
    // While dragging, the slider shows the preview value; the effect line follows it.
    let threshold = app.planned.threshold_preview.unwrap_or(prefs.threshold);
    let below = app
        .analysis
        .series
        .iter()
        .filter(|s| s.section == Section::Review && s.detected.confidence < threshold)
        .count();
    let advanced = div()
        .border_t_1()
        .border_color(t.line)
        .child(
            div()
                .id("forecast-advanced")
                .debug_selector(|| "forecast-advanced".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(12.))
                .text_color(t.ink2)
                .cursor_pointer()
                .hover(|s| s.text_color(t.ink))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.planned.advanced_open = !this.planned.advanced_open;
                    cx.notify();
                }))
                .child(widgets::chevron(t.ink2, open))
                .child(t!("forecast_settings.advanced").to_string()),
        )
        .when(open, |d| {
            let entity = cx.entity().downgrade();
            let preview = entity.clone();
            let on_change: widgets::SliderChange = Rc::new(move |v, _, cx| {
                let _ = preview.update(cx, |this, cx| this.preview_detection_threshold(v, cx));
            });
            let on_release: widgets::SliderChange = Rc::new(move |v, _, cx| {
                let _ = entity.update(cx, |this, cx| this.set_detection_threshold(v, cx));
            });
            let step = |delta: i16| {
                handler(cx, move |this, _, cx| {
                    let v = (i16::from(this.settings.forecast.threshold) + delta).clamp(0, 100);
                    this.set_detection_threshold(v as u8, cx);
                })
            };
            let hint = if auto {
                t!("forecast_settings.threshold.hint").to_string()
            } else {
                format!("{} {}", t!("forecast_settings.threshold.hint"), t!("forecast_settings.threshold.only_auto"))
            };
            let effect = auto.then(|| t!("forecast_settings.threshold.effect", n = below).to_string());
            d.child(
                wide_row(&t, t!("forecast_settings.threshold").to_string(), hint, effect).pb(px(18.)).child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(240.))
                        .max_w(px(420.))
                        .items_center()
                        .gap(px(10.))
                        .when(!auto, |d| d.opacity(0.5))
                        .child(stepper(&t, "forecast-threshold-down", "−", auto, step(-1)))
                        .child(widgets::slider(
                            &t,
                            "forecast-threshold",
                            threshold,
                            auto,
                            app.planned.threshold_preview.is_some(),
                            on_change,
                            on_release,
                        ))
                        .child(stepper(&t, "forecast-threshold-up", "+", auto, step(1)))
                        .child(
                            div()
                                .id("forecast-threshold-value")
                                .debug_selector(|| "forecast-threshold-value".into())
                                .w(px(48.))
                                .text_align(gpui::TextAlign::Right)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{threshold} %")),
                        ),
                ),
            )
        });

    div().child(ui::section_title(&t, t!("forecast_settings.title").to_string())).child(
        ui::card(&t)
            .px(px(22.))
            .py(px(6.))
            .child(
                wide_row(&t, t!("forecast_settings.mode").to_string(), mode_hint.to_string(), Some(mode_effect))
                    .border_t_0()
                    .child(widgets::choice(&t, "forecast-mode", usize::from(!auto), modes, true)),
            )
            .child(
                wide_row(
                    &t,
                    t!("forecast_settings.buffer").to_string(),
                    t!("forecast_settings.buffer.hint").to_string(),
                    buffer_effect,
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().w(px(130.)).child(buffer))
                                .child(currency.symbol()),
                        )
                        .when(!buffer_ok, |d| {
                            d.child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(t.neg)
                                    .child(t!("forecast_settings.buffer.invalid").to_string()),
                            )
                        }),
                ),
            )
            .child(
                wide_row(
                    &t,
                    t!("forecast_settings.horizon").to_string(),
                    t!("forecast_settings.horizon.hint").to_string(),
                    Some(t!("forecast_settings.horizon.effect", date = format::date(horizon_end, lang)).to_string()),
                )
                .child(widgets::choice(&t, "forecast-horizon", horizon_idx, horizons, true)),
            )
            .child(
                wide_row(
                    &t,
                    t!("forecast_settings.unassigned").to_string(),
                    t!("forecast_settings.unassigned.hint").to_string(),
                    unassigned_effect,
                )
                .child(widgets::switch(
                    &t,
                    "forecast-unassigned",
                    prefs.unassigned,
                    handler(cx, |this, _, cx| this.toggle_unassigned_estimate(cx)),
                )),
            )
            .child(advanced),
    )
}

/// − / + button next to the slider.
fn stepper(
    t: &crate::theme::Theme,
    id: &'static str,
    label: &'static str,
    enabled: bool,
    on_click: ui::ClickHandler,
) -> impl IntoElement {
    let tooltip: SharedString =
        if label == "+" { t!("forecast_settings.threshold.raise") } else { t!("forecast_settings.threshold.lower") }
            .to_string()
            .into();
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex_none()
        .size(px(30.))
        .rounded(px(9.))
        .flex()
        .items_center()
        .justify_center()
        .bg(t.control_bg())
        .font_weight(FontWeight::SEMIBOLD)
        .tooltip(move |_, cx| cx.new(|_| ui::TooltipText(tooltip.clone())).into())
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.8)).on_click(move |e, w, cx| on_click(e, w, cx)))
        .child(label)
}

fn row(t: &crate::theme::Theme, title: SharedString, hint: SharedString) -> gpui::Div {
    div().flex().items_center().gap(px(20.)).py(px(16.)).border_t_1().border_color(t.line).child(
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().text_size(px(13.5)).text_color(t.ink2).child(hint)),
    )
}

pub fn render(app: &RestgeldApp, _window: &mut Window, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let entity = cx.entity().downgrade();

    let lang_idx = usize::from(app.language == Language::En);
    let lang_seg = |label: &str, lang: Language| Segment {
        label: label.to_owned().into(),
        on_select: Box::new({
            let entity = entity.clone();
            move |_, _, cx| {
                let _ = entity.update(cx, |this, cx| this.set_language(lang, cx));
            }
        }),
    };

    let deco = app.settings.decorations;
    let deco_idx = match deco {
        DecorationsMode::Auto => 0,
        DecorationsMode::Show => 1,
        DecorationsMode::Hide => 2,
    };
    let deco_seg = |key: &str, mode: DecorationsMode| Segment {
        label: t!(key).to_string().into(),
        on_select: Box::new({
            let entity = entity.clone();
            move |_, window, cx| {
                let _ = entity.update(cx, |this, cx| this.set_decorations(mode, window, cx));
            }
        }),
    };
    let deco_hint = match deco {
        DecorationsMode::Auto => t!("settings.decorations.hint.auto"),
        DecorationsMode::Show => t!("settings.decorations.hint.show"),
        DecorationsMode::Hide => t!("settings.decorations.hint.hide"),
    };

    let mut swatches = div().grid().grid_cols(3).gap(px(12.)).pb(px(18.));
    for id in ThemeId::ALL {
        let th = id.theme();
        let selected = app.theme.id == id;
        let entity = entity.clone();
        swatches = swatches.child(
            div()
                .id(SharedString::from(format!("theme-{id:?}")))
                .debug_selector(move || format!("theme-{id:?}"))
                .rounded(px(16.))
                .overflow_hidden()
                .border_2()
                .border_color(if selected { t.accent } else { gpui::transparent_black() })
                .when(!selected, |d| d.hover(|s| s.border_color(t.line)))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let _ = entity.update(cx, |this, cx| this.set_theme(id, cx));
                })
                .child(
                    div()
                        .flex()
                        .h(px(54.))
                        .child(div().flex_1().bg(th.paper))
                        .child(div().flex_1().bg(th.ink))
                        .child(div().flex_1().bg(th.accent))
                        .child(div().flex_1().bg(th.pos)),
                )
                .child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .bg(t.card)
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(id.name()),
                ),
        );
    }

    // One grid column of `minmax(0, 1fr)` so long texts wrap instead of widening the main area.
    div()
        .id("screen-settings")
        .grid()
        .grid_cols(1)
        .child(ui::screen_header(&t, t!("settings.title").to_string(), None))
        .child(ui::section_title(&t, t!("settings.appearance").to_string()))
        .child(
            ui::card(&t)
                .px(px(22.))
                .py(px(6.))
                .child(
                    row(
                        &t,
                        t!("settings.language").to_string().into(),
                        t!("settings.language.hint").to_string().into(),
                    )
                    .border_t_0()
                    .child(ui::segmented(
                        &t,
                        "language",
                        lang_idx,
                        vec![lang_seg("Deutsch", Language::De), lang_seg("English", Language::En)],
                    )),
                )
                .child(currency_row(app, cx))
                .child(row(&t, t!("settings.decorations").to_string().into(), deco_hint.to_string().into()).child(
                    ui::segmented(
                        &t,
                        "decorations",
                        deco_idx,
                        vec![
                            deco_seg("settings.decorations.auto", DecorationsMode::Auto),
                            deco_seg("settings.decorations.show", DecorationsMode::Show),
                            deco_seg("settings.decorations.hide", DecorationsMode::Hide),
                        ],
                    ),
                ))
                .child(
                    div()
                        .border_t_1()
                        .border_color(t.line)
                        .pt(px(16.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("settings.theme").to_string()))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .text_color(t.ink2)
                                .mb(px(14.))
                                .child(t!("settings.theme.hint").to_string()),
                        )
                        .child(swatches),
                ),
        )
        .child(div().h(px(18.)))
        .child(security_section(app, cx))
        .when(app.banking.registered(), |d| d.child(div().h(px(18.))).child(bank_section(app, cx)))
        .child(div().h(px(18.)))
        .child(forecast_section(app, cx))
        // app-shell: App version, Problem report from the settings
        .child(
            div()
                .pt(px(22.))
                .pb(px(8.))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(16.))
                .text_size(px(13.))
                .text_color(t.ink2)
                .child(
                    div()
                        .id("app-version")
                        .debug_selector(|| "app-version".into())
                        .child(t!("settings.version", version = env!("CARGO_PKG_VERSION")).to_string()),
                )
                .child(
                    div()
                        .id("settings-report")
                        .debug_selector(|| "settings-report".into())
                        .text_color(t.accent)
                        .cursor_pointer()
                        .hover(gpui::Styled::underline)
                        .on_click(|_, _, cx| {
                            cx.open_url(&crate::issues::form_url(
                                "problem.yml",
                                &[("version", &crate::issues::build())],
                            ));
                        })
                        .child(t!("settings.report").to_string()),
                ),
        )
}

/// The question before turning encryption off, naming the remembered PINs that go with it
/// (bank-connection: Encryption turned off).
pub fn decrypt_question(app: &RestgeldApp) -> String {
    let pins = app.store.as_ref().and_then(|s| s.remembered_pins().ok()).unwrap_or(0);
    match pins {
        0 => t!("security.decrypt.confirm").to_string(),
        1 => t!("security.decrypt.confirm_pin").to_string(),
        n => t!("security.decrypt.confirm_pins", n = n).to_string(),
    }
}

/// "Bank connection": fetch at start (bank-sync: Fetch at start). There is no field for a
/// product registration number here or anywhere (bank-connection: Product registration number).
/// Without a remembered PIN the setting is off as well (see `reload_banks`).
fn bank_section(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let usable = app.banks.connections.iter().any(|c| c.connection.pin_remembered);
    let hint =
        if usable { t!("bank_settings.fetch_at_start.hint") } else { t!("bank_settings.fetch_at_start.needs_pin") };
    let on = app.settings.fetch_at_start;
    div().child(ui::section_title(&t, t!("bank_settings.title").to_string())).child(
        ui::card(&t).px(px(22.)).py(px(6.)).child(
            row(&t, t!("bank_settings.fetch_at_start").to_string().into(), hint.to_string().into()).border_t_0().child(
                div().when(!usable, |d| d.opacity(0.45)).child(widgets::switch(
                    &t,
                    "fetch-at-start",
                    on,
                    handler(cx, move |this, _, cx| {
                        if this.banks.connections.iter().any(|c| c.connection.pin_remembered) {
                            this.settings.fetch_at_start = !this.settings.fetch_at_start;
                            this.save_settings();
                            cx.notify();
                        }
                    }),
                )),
            ),
        ),
    )
}

/// "Currency": the current one, and the list under it while open (currency: Currency in the
/// settings).
fn currency_row(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let open = app.currency_picker_open;
    let current = div()
        .id("settings-currency")
        .debug_selector(|| "settings-currency".into())
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .py(px(8.))
        .rounded(px(12.))
        .bg(t.control_bg())
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .on_click(cx.listener(|this, _, _, cx| this.toggle_currency_picker(cx)))
        .child(currency::label(app.currency()))
        .child(widgets::chevron(t.ink2, open));
    let list = open.then(|| {
        currency::picker(app, app.currency(), t!("currency.none").to_string(), RestgeldApp::set_currency, cx)
            .pb(px(16.))
    });
    div()
        .child(
            row(&t, t!("settings.currency").to_string().into(), t!("settings.currency.hint").to_string().into())
                .child(current),
        )
        .children(list)
}

fn security_section(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let encrypted = app.store.as_ref().is_some_and(restgeld_store::Store::is_encrypted);
    let entity = cx.entity().downgrade();
    let open = |form: SecurityForm| -> ui::ClickHandler {
        let entity = entity.clone();
        Box::new(move |_, _, cx| {
            let _ = entity.update(cx, |this, cx| this.open_security_form(form, cx));
        })
    };
    let submit: ui::ClickHandler = {
        let entity = entity.clone();
        Box::new(move |_, _, cx| {
            let _ = entity.update(cx, RestgeldApp::submit_security_form);
        })
    };

    let status = if encrypted { t!("security.status.encrypted") } else { t!("security.status.plain") };
    // While a fetch or an import goes on, the buttons wait and a note says why.
    let free = !app.database_in_use();
    let mut actions = div().flex().gap(px(8.));
    if app.security_form == SecurityForm::None {
        if encrypted {
            actions = actions
                .child(ui::button_enabled(
                    &t,
                    "sec-change",
                    t!("security.change").to_string(),
                    free,
                    open(SecurityForm::ChangePassword),
                ))
                .child(ghost_button(
                    &t,
                    "sec-decrypt",
                    t!("security.decrypt").to_string(),
                    free,
                    open(SecurityForm::ConfirmDecrypt),
                ));
        } else {
            actions = actions.child(ui::button_enabled(
                &t,
                "sec-encrypt",
                t!("security.encrypt").to_string(),
                free,
                open(SecurityForm::Encrypt),
            ));
        }
    }

    let form = match app.security_form {
        SecurityForm::None => None,
        SecurityForm::ChangePassword | SecurityForm::Encrypt => Some(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .pt(px(4.))
                .pb(px(16.))
                .max_w(px(420.))
                .child(app.pw1.clone())
                .child(app.pw2.clone())
                .child(div().min_h(px(18.)).text_size(px(13.5)).text_color(t.neg).children(app.form_error.clone()))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(ui::button_enabled(&t, "sec-save", t!("security.save").to_string(), free, submit))
                        .child(ghost_button(
                            &t,
                            "sec-cancel",
                            t!("reset.cancel").to_string(),
                            true,
                            open(SecurityForm::None),
                        )),
                ),
        ),
        SecurityForm::ConfirmDecrypt => Some(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .pt(px(4.))
                .pb(px(16.))
                .child(
                    div()
                        .id("sec-decrypt-question")
                        .debug_selector(|| "sec-decrypt-question".into())
                        .text_color(t.ink2)
                        .child(decrypt_question(app)),
                )
                .child(div().min_h(px(18.)).text_size(px(13.5)).text_color(t.neg).children(app.form_error.clone()))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(ui::button_enabled(
                            &t,
                            "sec-decrypt-confirm",
                            t!("security.decrypt").to_string(),
                            free,
                            submit,
                        ))
                        .child(ghost_button(
                            &t,
                            "sec-cancel",
                            t!("reset.cancel").to_string(),
                            true,
                            open(SecurityForm::None),
                        )),
                ),
        ),
    };
    let busy = (!free).then(|| {
        div()
            .id("sec-busy")
            .debug_selector(|| "sec-busy".into())
            .pb(px(16.))
            .text_size(px(13.5))
            .text_color(t.ink2)
            .child(t!("security.busy").to_string())
    });

    div().child(ui::section_title(&t, t!("security.title").to_string())).child(
        ui::card(&t)
            .px(px(22.))
            .py(px(6.))
            .child(
                row(&t, t!("security.database").to_string().into(), status.to_string().into())
                    .border_t_0()
                    .child(actions),
            )
            .children(form)
            .children(busy)
            .children(app.security_notice.clone().map(|n| {
                div().id("sec-notice").debug_selector(|| "sec-notice".into()).pb(px(16.)).text_color(t.pos).child(n)
            })),
    )
}

fn ghost_button(
    t: &crate::theme::Theme,
    id: &'static str,
    label: String,
    enabled: bool,
    on_click: ui::ClickHandler,
) -> impl IntoElement {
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
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.85)).on_click(move |e, w, cx| on_click(e, w, cx)))
        .when(!enabled, |d| d.opacity(0.45))
        .child(label)
}
