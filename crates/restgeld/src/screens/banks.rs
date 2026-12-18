//! Bank connections on "Accounts" and their dialogs (bank-connection, bank-sync): one card per
//! connection, "Connect a bank", the connect dialog, the approval dialog of a fetch, the PIN
//! question, and the notices of a fetch at start that waits for an approval or found new accounts.

use chrono::{NaiveDate, NaiveDateTime};
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FontWeight, IntoElement, PathBuilder, Pixels, SharedString,
    Stateful, WeakEntity, Window, anchored, canvas, deferred, div, img, point, prelude::*, px, uniform_list,
};
use restgeld_core::account::mask_identifier;
use restgeld_fints::{Approval, Method, directory};
use restgeld_store::{ConnectionId, FetchFormat};
use rust_i18n::t;

use crate::{
    app::{FocusTarget, RestgeldApp},
    banking::{
        AccountView, ApprovalView, Availability, ConnectStep, ConnectionView, Job, LogSource, Phase, PictureView,
        PinInfo, mask_login,
    },
    errors,
    i18n::Language,
    screens::planned::widgets::{chevron, handler},
    scrollbar::scrollbar,
    text_input::TextInput,
    theme::Theme,
    ui,
};

// ---------------------------------------------------------------------------- small parts

fn primary(
    t: &Theme,
    id: SharedString,
    label: impl Into<SharedString>,
    enabled: bool,
    on_click: ui::ClickHandler,
) -> Stateful<Div> {
    let sel = id.to_string();
    div()
        .id(id)
        .debug_selector(move || sel.clone())
        .flex_none()
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(t.accent)
        .text_color(t.card)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.opacity(0.92))
                .active(|s| s.opacity(0.85))
                .on_click(move |e, w, cx| on_click(e, w, cx))
        })
        .when(!enabled, |d| d.opacity(0.45))
        .child(label.into())
}

fn ghost(t: &Theme, id: SharedString, label: impl Into<SharedString>, on_click: ui::ClickHandler) -> Stateful<Div> {
    let sel = id.to_string();
    div()
        .id(id)
        .debug_selector(move || sel.clone())
        .flex_none()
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

/// A small card action, as on the account cards.
fn small(
    t: &Theme,
    id: SharedString,
    label: impl Into<SharedString>,
    open: Option<bool>,
    on_click: ui::ClickHandler,
) -> Stateful<Div> {
    let sel = id.to_string();
    div()
        .id(id)
        .debug_selector(move || sel.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(12.))
        .py(px(7.))
        .rounded(px(10.))
        .bg(t.control_bg())
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(label.into())
        .children(open.map(|open| chevron(t.ink2, open)))
}

/// "Copy error log" where a failure shows and its log exists (bank-sync: Error log).
fn copy_log(app: &RestgeldApp, source: LogSource, cx: &mut Context<RestgeldApp>) -> Option<Div> {
    app.error_log(source)?;
    let sel = match source {
        LogSource::Connect => "connect-copy-log".to_owned(),
        LogSource::Card(id) => format!("bank-copy-log-{}", id.0),
    };
    let text = if app.banks.copied == Some(source) { t!("bank.log.copied") } else { t!("bank.log.copy") };
    let button = small(
        &app.theme,
        sel.into(),
        text.to_string(),
        None,
        handler(cx, move |this, _, cx| {
            this.copy_error_log(source, cx);
        }),
    );
    Some(div().flex().mt(px(4.)).child(button))
}

fn label(t: &Theme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).text_color(t.ink2).child(text.into())
}

fn error_line(t: &Theme, id: &'static str, error: Option<SharedString>) -> Div {
    div().debug_selector(move || id.to_owned()).min_h(px(18.)).text_size(px(13.5)).text_color(t.neg).children(error)
}

/// The bank's own words, set apart from restgeld's.
fn bank_words(t: &Theme, id: &'static str, text: &str) -> Div {
    div()
        .debug_selector(move || id.to_owned())
        .px(px(14.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(t.control_bg())
        .text_size(px(14.))
        .child(text.to_owned())
}

/// `heute 14:02`, `gestern 9:15` or `12. Dez 2026, 14:02` (and in English).
pub fn when(at: &str, today: NaiveDate, lang: Language) -> String {
    let Ok(at) = NaiveDateTime::parse_from_str(at, "%Y-%m-%dT%H:%M:%S") else { return at.to_owned() };
    let time = at.format("%H:%M").to_string();
    let day = at.date();
    if day == today {
        t!("bank.when.today", time = time).into_owned()
    } else if today.pred_opt() == Some(day) {
        t!("bank.when.yesterday", time = time).into_owned()
    } else {
        t!("bank.when.day", date = crate::format::date(day, lang), time = time).into_owned()
    }
}

/// "Remember PIN" with its info mark while the database is not encrypted, and the explanation
/// while the mark was clicked, for the caller to place (bank-connection: Remember PIN).
fn remember_pin(
    app: &RestgeldApp,
    id: &str,
    checked: bool,
    info: PinInfo,
    on_toggle: ui::ClickHandler,
    cx: &mut Context<RestgeldApp>,
) -> (Div, Option<Div>) {
    let t = app.theme;
    let encrypted = app.store.as_ref().is_some_and(restgeld_store::Store::is_encrypted);
    let box_id = SharedString::from(id.to_owned());
    let info_id = SharedString::from(format!("{id}-info"));
    let info_sel = info_id.to_string();
    let explanation: SharedString = t!("bank.remember_pin.info").to_string().into();
    let tooltip = explanation.clone();
    let open = app.banks.pin_info == Some(info);
    let row = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .child(if encrypted {
            ui::checkbox(&t, box_id, if checked { ui::Check::On } else { ui::Check::Off }, on_toggle).into_any_element()
        } else {
            // Visible but not usable: the explanation is one hover or click away.
            div()
                .id(box_id.clone())
                .debug_selector({
                    let sel = box_id.to_string();
                    move || sel.clone()
                })
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(18.)).rounded(px(5.)).border_1().border_color(t.ink3).opacity(0.5))
                .into_any_element()
        })
        .child(
            div()
                .text_size(px(14.))
                .when(!encrypted, |d| d.text_color(t.ink3))
                .child(t!("bank.remember_pin").to_string()),
        )
        .when(!encrypted, |d| {
            d.child(
                div()
                    .id(info_id)
                    .debug_selector(move || info_sel.clone())
                    .ml(px(4.))
                    .size(px(24.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.control_bg()))
                    .tooltip(move |_, cx| cx.new(|_| ui::TooltipNote(tooltip.clone())).into())
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_pin_info(info, cx)))
                    .child(ui::icon_el("info", 16., t.ink2)),
            )
        });
    let explanation = (open && !encrypted).then(|| {
        div()
            .debug_selector(|| "remember-pin-explanation".into())
            .max_w(px(520.))
            .text_size(px(13.))
            .text_color(t.ink2)
            .child(explanation)
    });
    (row, explanation)
}

// ---------------------------------------------------------------------------- the section

/// The bank connections on "Accounts" (accounts: Accounts screen, Empty state).
pub fn section(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Stateful<Div> {
    let t = app.theme;
    let registered = app.banking.registered();
    let connections = &app.banks.connections;
    let any_idle = connections.iter().any(|c| c.listed && !app.banks.busy(c.connection.id));
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .mt(px(8.))
        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t!("bank.title").to_string()))
        .when(registered && connections.len() >= 2, |d| {
            d.child(primary(
                &t,
                "bank-fetch-all".into(),
                t!("bank.fetch_all").to_string(),
                any_idle,
                handler(cx, |this, _, cx| this.fetch_all(cx)),
            ))
        });
    let mut list = div().flex().flex_col().gap(px(14.));
    for view in connections {
        list = list.child(card(app, view, cx));
    }
    let add = if registered {
        ui::card(&t)
            .id("bank-connect-card")
            .px(px(22.))
            .py(px(18.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(16.))
            .child(ui::icon_el("bank", 30., t.accent))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("bank.connect").to_string()))
                    .child(div().text_size(px(13.5)).text_color(t.ink2).child(t!("bank.connect.body").to_string())),
            )
            .child(primary(
                &t,
                "bank-connect".into(),
                t!("bank.connect").to_string(),
                app.banks.connect.is_none(),
                handler(cx, |this, _, cx| this.open_connect(cx)),
            ))
    } else {
        // A build without registration explains and offers nothing to type
        // (bank-connection: Build without registration).
        ui::card(&t)
            .id("bank-unregistered")
            .debug_selector(|| "bank-unregistered".into())
            .px(px(22.))
            .py(px(18.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(ui::icon_el("bank", 30., t.ink3))
            .child(
                div()
                    .flex_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("bank.unregistered.title").to_string()))
                    .child(
                        div().text_size(px(13.5)).text_color(t.ink2).child(t!("bank.unregistered.body").to_string()),
                    ),
            )
    };
    div().id("bank-section").flex().flex_col().gap(px(14.)).child(header).child(list).child(add)
}

fn phase_text(phase: Phase) -> String {
    match phase {
        Phase::Connecting => t!("bank.step.connecting"),
        Phase::ChooseMethod | Phase::Approval => t!("bank.step.approval"),
        Phase::Fetching { n, of } => t!("bank.step.fetching", n = n, total = of),
        Phase::Ending => t!("bank.step.ending"),
        Phase::Storing => t!("bank.step.storing"),
    }
    .into_owned()
}

/// How far a fetch has come, for the thin bar on its card.
fn progress(phase: Phase) -> f32 {
    match phase {
        Phase::Connecting | Phase::ChooseMethod | Phase::Approval => 0.08,
        Phase::Fetching { n, of } => n as f32 / (of + 1) as f32,
        Phase::Ending => 0.9,
        Phase::Storing => 0.96,
    }
}

/// One connection's card (bank-connection: Several banks, Disconnect; bank-sync: Progress).
fn card(app: &RestgeldApp, view: &ConnectionView, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let c = &view.connection;
    let id = c.id;
    let n = id.0;
    let registered = app.banking.registered();
    let run = app.banks.run.as_ref().filter(|r| r.connection == id);
    let queued = run.is_none() && app.banks.queue.iter().any(|q| q.connection == id);
    let busy = run.is_some() || queued;

    let sub = t!("bank.card.login", login = mask_login(&c.login_name), blz = c.blz.clone()).to_string();
    let status_sel = format!("bank-status-{n}");
    let status = if let Some(run) = run {
        div().text_size(px(13.5)).text_color(t.accent).font_weight(FontWeight::MEDIUM).child(phase_text(run.phase))
    } else if queued {
        div().text_size(px(13.5)).text_color(t.ink2).child(t!("bank.step.queued").to_string())
    } else {
        let text = view.last_success().map_or_else(
            || t!("bank.card.never"),
            |at| t!("bank.card.last_fetch", when = when(at, app.today(), app.language)),
        );
        div().text_size(px(13.5)).text_color(t.ink2).child(text.to_string())
    };
    let status = status.debug_selector(move || status_sel.clone());
    // The last fetch's failure: the full text of this session, else the stored outcome.
    let failure = (!busy)
        .then(|| {
            app.banks.last_failure.get(&id).cloned().or_else(|| {
                let key = c.last_fetch_outcome.as_deref()?;
                let text = errors::outcome(key)?;
                let at = c.last_fetch_at.as_deref().map_or_default(|at| when(at, app.today(), app.language));
                Some(if key == "cancelled" || key == "partial" {
                    format!("{text} ({at})")
                } else {
                    t!("bank.card.failed", when = at, reason = text).into_owned()
                })
            })
        })
        .flatten();
    let failure_color = match c.last_fetch_outcome.as_deref() {
        Some("cancelled") => t.ink2,
        Some("partial") => t.warn,
        _ => t.neg,
    };
    let copy = (failure.is_some() && c.last_fetch_outcome.as_deref() != Some("cancelled"))
        .then(|| copy_log(app, LogSource::Card(id), cx))
        .flatten();

    let mut actions = div().flex().flex_none().items_center().gap(px(8.));
    if let Some(run) = run {
        if run.at_start && !run.show_dialog && matches!(run.phase, Phase::Approval | Phase::ChooseMethod) {
            actions = actions.child(primary(
                &t,
                format!("bank-approve-{n}").into(),
                t!("bank.notice.approve.button").to_string(),
                true,
                handler(cx, |this, _, cx| this.show_run_dialog(cx)),
            ));
        }
        let cancellable = !run.cancel && !matches!(run.phase, Phase::Ending | Phase::Storing);
        if cancellable {
            actions = actions.child(ghost(
                &t,
                format!("bank-cancel-{n}").into(),
                t!("bank.cancel").to_string(),
                handler(cx, move |this, _, cx| this.cancel_fetch(id, cx)),
            ));
        }
    } else if queued {
        actions = actions.child(ghost(
            &t,
            format!("bank-cancel-{n}").into(),
            t!("bank.cancel").to_string(),
            handler(cx, move |this, _, cx| this.cancel_fetch(id, cx)),
        ));
    } else if registered && view.listed {
        actions = actions.child(primary(
            &t,
            format!("bank-fetch-{n}").into(),
            t!("bank.fetch_now").to_string(),
            true,
            handler(cx, move |this, _, cx| this.fetch_now(id, cx)),
        ));
    }

    let ticked = view.accounts.iter().filter(|a| a.account.selected).count();
    let accounts_open = app.banks.open_accounts == Some(id);
    let methods_open = app.banks.open_methods == Some(id);
    let mut footer = div().flex().flex_wrap().items_center().gap(px(8.)).mt(px(6.)).child(small(
        &t,
        format!("bank-accounts-{n}").into(),
        t!("bank.card.accounts", n = ticked, total = view.accounts.len()).to_string(),
        Some(accounts_open),
        handler(cx, move |this, _, cx| this.toggle_card_accounts(id, cx)),
    ));
    if view.methods.len() > 1 && !busy {
        let current = view.methods.iter().find(|m| Some(&m.id) == view.method.as_ref()).map(|m| m.name.clone());
        let text = match current {
            Some(name) => t!("bank.card.method", name = name).to_string(),
            None => t!("bank.card.method_none").to_string(),
        };
        footer = footer.child(small(
            &t,
            format!("bank-methods-{n}").into(),
            text,
            Some(methods_open),
            handler(cx, move |this, _, cx| this.toggle_card_methods(id, cx)),
        ));
    }
    let (remember, explanation) = remember_pin(
        app,
        &format!("bank-remember-{n}"),
        c.pin_remembered,
        PinInfo::Card(id),
        handler(cx, move |this, _, cx| this.toggle_remembered_pin(id, cx)),
        cx,
    );
    footer = footer.child(div().ml(px(6.)).child(remember));
    let removing = app.banks.confirm_remove == Some(id);
    if !busy && !removing {
        footer = footer.child(div().flex_1()).child(small(
            &t,
            format!("bank-remove-{n}").into(),
            t!("bank.remove").to_string(),
            None,
            handler(cx, move |this, _, cx| this.ask_remove_connection(Some(id), cx)),
        ));
    }

    let accounts = accounts_open.then(|| {
        account_list(app, id, &view.accounts, &format!("bank-account-{n}"), cx)
            .mt(px(8.))
            .pt(px(12.))
            .border_t_1()
            .border_color(t.line)
    });
    let methods = methods_open.then(|| {
        let chosen = view.methods.iter().position(|m| Some(&m.id) == view.method.as_ref());
        let rows = view.methods.iter().enumerate().map(|(i, m)| {
            let method = m.id.clone();
            method_row(
                &t,
                &format!("bank-method-{n}-{i}"),
                m,
                chosen == Some(i),
                handler(cx, move |this, _, cx| this.set_card_method(id, &method, cx)),
            )
        });
        div()
            .mt(px(8.))
            .pt(px(12.))
            .border_t_1()
            .border_color(t.line)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(&t, t!("bank.card.method_hint").to_string()))
            .children(rows)
    });
    let remove = removing.then(|| {
        div()
            .mt(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_color(t.neg).max_w(px(640.)).child(t!("bank.remove.confirm").to_string()))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(ui::danger_button(
                        &t,
                        format!("bank-remove-confirm-{n}").into(),
                        t!("bank.remove").to_string(),
                        handler(cx, move |this, _, cx| this.remove_connection(id, cx)),
                    ))
                    .child(ghost(
                        &t,
                        format!("bank-remove-cancel-{n}").into(),
                        t!("reset.cancel").to_string(),
                        handler(cx, |this, _, cx| this.ask_remove_connection(None, cx)),
                    )),
            )
    });
    let missing = (!view.listed).then(|| {
        let sel = format!("bank-missing-{n}");
        div()
            .debug_selector(move || sel.clone())
            .mt(px(4.))
            .text_size(px(13.5))
            .text_color(t.warn)
            .child(t!("bank.missing").to_string())
    });
    let bar = run.map(|run| {
        div()
            .mt(px(4.))
            .h(px(4.))
            .w_full()
            .rounded(px(2.))
            .bg(t.control_bg())
            .child(div().h_full().rounded(px(2.)).bg(t.accent).w(gpui::relative(progress(run.phase))))
    });

    let card_sel = format!("bank-card-{n}");
    ui::card(&t)
        .id(SharedString::from(card_sel.clone()))
        .debug_selector(move || card_sel.clone())
        .p(px(22.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(16.))
                .child(ui::icon_el("bank", 28., if busy { t.accent } else { t.ink2 }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(c.bank_name.clone()),
                        )
                        .child(div().text_size(px(13.)).text_color(t.ink3).child(sub))
                        .child(status)
                        .children(failure.map(|text| {
                            let sel = format!("bank-failure-{n}");
                            div()
                                .debug_selector(move || sel.clone())
                                .text_size(px(13.5))
                                .text_color(failure_color)
                                .max_w(px(760.))
                                .child(text)
                        }))
                        .children(copy)
                        .children(missing),
                )
                .child(actions),
        )
        .children(bar)
        .child(footer)
        .children(explanation)
        .children(accounts)
        .children(methods)
        .children(remove)
}

/// Why an account cannot be fetched, or that it is filled from the bank only.
fn availability_note(availability: Availability) -> Option<(String, bool)> {
    match availability {
        Availability::Fetch(FetchFormat::Camt) => None,
        Availability::Fetch(FetchFormat::Mt940) => Some((t!("connect.accounts.mt940").into_owned(), false)),
        Availability::NoFormat | Availability::FormatDropped => {
            Some((t!("connect.accounts.unavailable").into_owned(), true))
        }
        Availability::FileBookings => Some((t!("connect.accounts.files").into_owned(), true)),
    }
}

/// The accounts of a connection with their ticks (bank-connection: Accounts of a connection).
fn account_list(
    app: &RestgeldApp,
    id: ConnectionId,
    accounts: &[AccountView],
    prefix: &str,
    cx: &mut Context<RestgeldApp>,
) -> Div {
    let t = app.theme;
    let mut list = div().flex().flex_col().gap(px(4.));
    if accounts.is_empty() {
        list = list.child(label(&t, t!("connect.accounts.none").to_string()));
    }
    for (i, account) in accounts.iter().enumerate() {
        let available = account.availability.format().is_some();
        let identifier = account.account.identifier.clone();
        let selected = account.account.selected;
        let sel = format!("{prefix}-{i}");
        let tick: AnyElement = if available {
            ui::checkbox(
                &t,
                sel.clone().into(),
                if selected { ui::Check::On } else { ui::Check::Off },
                handler(cx, move |this, _, cx| this.select_bank_account(id, &identifier, !selected, cx)),
            )
            .into_any_element()
        } else {
            let sel = sel.clone();
            div()
                .debug_selector(move || sel.clone())
                .size(px(30.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .child(div().size(px(18.)).rounded(px(5.)).border_1().border_color(t.ink3).opacity(0.5))
                .into_any_element()
        };
        // The bank's product name, unless it is the label already.
        let label = account.label();
        let detail = match &account.account.product_name {
            Some(product) if *product != label => {
                format!("{} · {product}", mask_identifier(&account.account.identifier))
            }
            _ => mask_identifier(&account.account.identifier),
        };
        let note = availability_note(account.availability);
        list = list.child(
            div().flex().items_start().gap(px(6.)).py(px(4.)).when(!available, |d| d.opacity(0.7)).child(tick).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pt(px(4.))
                    .child(div().font_weight(FontWeight::MEDIUM).truncate().child(label))
                    .child(div().text_size(px(13.)).text_color(t.ink3).truncate().child(detail))
                    .children(note.map(|(text, problem)| {
                        div().text_size(px(13.)).text_color(if problem { t.warn } else { t.ink2 }).child(text)
                    })),
            ),
        );
    }
    list
}

fn method_row(t: &Theme, id: &str, method: &Method, active: bool, on_click: ui::ClickHandler) -> Stateful<Div> {
    let sel = id.to_owned();
    div()
        .id(SharedString::from(id.to_owned()))
        .debug_selector(move || sel.clone())
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(12.))
        .border_2()
        .border_color(if active { t.accent } else { t.line })
        .when(active, |d| d.bg(t.soft(t.accent)))
        .when(!active, |d| d.hover(|s| s.border_color(t.ink3)))
        .cursor_pointer()
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(ui::icon_el(
            if method.app_approval { "phone" } else { "lock" },
            18.,
            if active { t.accent } else { t.ink2 },
        ))
        .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).truncate().child(method.name.clone()))
        .when(method.app_approval, |d| d.child(ui::tag(t, t!("connect.method.app").to_string(), Some(t.accent))))
        .children(active.then(|| ui::icon_el("check", 16., t.accent)))
}

// ---------------------------------------------------------------------------- dialogs

/// The text field a focus request means, among the bank dialogs.
pub(crate) fn focus_input(app: &RestgeldApp, target: FocusTarget) -> Option<Entity<TextInput>> {
    let connect = app.banks.connect.as_ref();
    match target {
        FocusTarget::ConnectSearch => connect.map(|d| d.search.clone()),
        FocusTarget::ConnectLogin => connect.map(|d| d.login.clone()),
        FocusTarget::ConnectPin => connect.map(|d| d.pin.clone()),
        FocusTarget::PinPrompt => app.banks.pin_prompt.as_ref().map(|p| p.input.clone()),
        FocusTarget::Tan => app.banks.approval().and_then(|(_, v)| v.tan.clone()),
        FocusTarget::Root | FocusTarget::FirstPassword | FocusTarget::CurrencySearch => None,
    }
}

/// A dialog over the dimmed window, its card scrolling when the window is low.
fn modal(
    app: &RestgeldApp,
    window: &Window,
    id: &'static str,
    scroll: &crate::scrollbar::ScrollArea,
    priority: usize,
    body: Div,
) -> AnyElement {
    let viewport = window.viewport_size();
    let content =
        div().id(SharedString::from(format!("{id}-card"))).max_h(viewport.height - px(32.)).p(px(28.)).child(body);
    let card = ui::card(&app.theme).relative().w_full().max_w(px(560.)).child(scroll.track(content)).child(scrollbar(
        &app.theme,
        scroll,
        id,
        ui::CARD_RADIUS,
    ));
    deferred(
        anchored().position(point(px(0.), px(0.))).child(
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .w(viewport.width)
                .h(viewport.height)
                .p(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.45))
                .occlude()
                .child(card),
        ),
    )
    .with_priority(priority)
    .into_any_element()
}

/// Every open bank dialog, the PIN question on top.
pub fn dialogs(app: &RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if let Some(d) = &app.banks.connect {
        out.push(modal(app, window, "connect-dialog", &d.scroll, 3, connect_body(app, cx)));
    }
    if let Some(run) = &app.banks.run
        && run.show_dialog
        && matches!(run.phase, Phase::Approval | Phase::ChooseMethod)
    {
        out.push(modal(app, window, "approval-dialog", &app.banks.dialog_scroll, 3, run_body(app, cx)));
    }
    if app.banks.pin_prompt.is_some() {
        out.push(modal(app, window, "pin-prompt", &app.banks.pin_scroll, 4, pin_body(app, cx)));
    }
    out
}

fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// Bank, login, approval, accounts: where the connect dialog stands.
fn steps(t: &Theme, step: ConnectStep) -> Div {
    let index = match step {
        ConnectStep::Bank => 0,
        ConnectStep::Login => 1,
        ConnectStep::Method | ConnectStep::Approval => 2,
        ConnectStep::Accounts => 3,
    };
    let names =
        [t!("connect.step.bank"), t!("connect.step.login"), t!("connect.step.approval"), t!("connect.step.accounts")];
    let mut row =
        div().flex().flex_wrap().items_center().gap(px(6.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM);
    for (i, name) in names.into_iter().enumerate() {
        if i > 0 {
            row = row.child(div().w(px(14.)).h(px(1.)).bg(t.line));
        }
        let (fg, bg) = match i.cmp(&index) {
            std::cmp::Ordering::Less => (t.pos, t.soft(t.pos)),
            std::cmp::Ordering::Equal => (t.accent, t.soft(t.accent)),
            std::cmp::Ordering::Greater => (t.ink3, t.control_bg()),
        };
        row = row.child(div().px(px(10.)).py(px(3.)).rounded(px(20.)).bg(bg).text_color(fg).child(name.to_string()));
    }
    row
}

fn connect_body(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let Some(d) = &app.banks.connect else { return div() };
    let head = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .mb(px(14.))
        .child(title(t!("bank.connect").to_string()))
        .child(steps(&t, d.step));
    let body = match d.step {
        ConnectStep::Bank => connect_search(app, cx),
        ConnectStep::Login => connect_login(app, cx),
        ConnectStep::Method => {
            let rows = d.methods.iter().enumerate().map(|(i, m)| {
                method_row(
                    &t,
                    &format!("connect-method-{i}"),
                    m,
                    i == d.method,
                    handler(cx, move |this, _, cx| this.choose_connect_method(i, cx)),
                )
            });
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().text_color(t.ink2).child(t!("connect.method.hint").to_string()))
                .children(rows)
                .child(buttons(
                    ghost(
                        &t,
                        "connect-cancel".into(),
                        t!("reset.cancel").to_string(),
                        handler(cx, |this, _, cx| this.close_connect(cx)),
                    ),
                    primary(
                        &t,
                        "connect-method-ok".into(),
                        t!("connect.continue").to_string(),
                        !d.busy,
                        handler(cx, |this, _, cx| this.confirm_connect_method(cx)),
                    ),
                ))
        }
        ConnectStep::Approval => {
            let bank = d.bank.as_ref().map_or_default(|b| b.name.clone());
            let approval = d.approval.as_ref().map(|view| approval_body(app, Job::Connect(d.serial), &bank, view, cx));
            div().flex().flex_col().gap(px(12.)).children(approval).child(div().flex().justify_end().child(ghost(
                &t,
                "connect-cancel".into(),
                t!("reset.cancel").to_string(),
                handler(cx, |this, _, cx| this.close_connect(cx)),
            )))
        }
        ConnectStep::Accounts => {
            let id = d.connection;
            let any = d.accounts.iter().any(|a| a.account.selected && a.availability.format().is_some());
            let bank = d.bank.as_ref().map_or_default(|b| b.name.clone());
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .debug_selector(|| "connect-connected".into())
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_color(t.pos)
                        .font_weight(FontWeight::MEDIUM)
                        .child(ui::icon_el("check", 18., t.pos))
                        .child(t!("connect.accounts.connected", bank = bank).to_string()),
                )
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t!("connect.accounts.title").to_string()),
                )
                .child(div().text_size(px(13.5)).text_color(t.ink2).child(t!("connect.accounts.hint").to_string()))
                .children(id.map(|id| account_list(app, id, &d.accounts, "connect-account", cx)))
                .child(buttons(
                    ghost(
                        &t,
                        "connect-later".into(),
                        t!("connect.accounts.later").to_string(),
                        handler(cx, |this, _, cx| this.close_connect(cx)),
                    ),
                    primary(
                        &t,
                        "connect-fetch".into(),
                        t!("bank.fetch_now").to_string(),
                        any,
                        handler(cx, |this, _, cx| this.connect_and_fetch(cx)),
                    ),
                ))
        }
    };
    div().flex().flex_col().child(head).child(body)
}

fn buttons(left: Stateful<Div>, right: Stateful<Div>) -> Div {
    div().mt(px(10.)).flex().flex_wrap().justify_end().gap(px(10.)).child(left).child(right)
}

/// Step "bank": one field for the name or the bank code (bank-connection: Bank search).
fn connect_search(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let Some(d) = &app.banks.connect else { return div() };
    let area = &d.list_scroll;
    // A fixed height, so the dialog stays put while the list changes with every key.
    let frame = div().relative().rounded(px(12.)).border_1().border_color(t.line);
    let frame = if d.results.is_empty() {
        frame.child(
            div().h(px(300.)).px(px(14.)).py(px(16.)).text_color(t.ink3).child(t!("connect.search.none").to_string()),
        )
    } else {
        // Every bank of the directory: only the rows in view are drawn.
        let entity = cx.entity().downgrade();
        let list = uniform_list("connect-results", d.results.len(), move |range, _, cx| {
            let Some(app) = entity.upgrade() else { return vec![] };
            let Some(d) = &app.read(cx).banks.connect else { return vec![] };
            d.results.get(range).unwrap_or_default().iter().map(|bank| bank_row(&t, bank, entity.clone())).collect()
        })
        .debug_selector(|| "connect-results".into())
        .h(px(300.))
        .p(px(4.))
        .pr(px(14.));
        frame.child(area.track_list_nested(list)).child(scrollbar(&t, area, "connect-results", 12.))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_color(t.ink2).child(t!("connect.search.hint").to_string()))
        .child(d.search.clone())
        .child(frame)
        .child(div().flex().justify_end().mt(px(6.)).child(ghost(
            &t,
            "connect-cancel".into(),
            t!("reset.cancel").to_string(),
            handler(cx, |this, _, cx| this.close_connect(cx)),
        )))
}

/// One bank of the search list: name and bank code; a click takes it.
fn bank_row(t: &Theme, bank: &directory::Bank, entity: WeakEntity<RestgeldApp>) -> Stateful<Div> {
    let sel = format!("connect-result-{}", bank.blz);
    let blz = t!("connect.blz", blz = bank.blz.clone()).to_string();
    let chosen = bank.clone();
    div()
        .id(SharedString::from(sel.clone()))
        .debug_selector(move || sel)
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .py(px(9.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(t.control_bg()))
        .on_click(move |_, _, cx| {
            let _ = entity.update(cx, |this, cx| this.choose_bank(chosen.clone(), cx));
        })
        .child(div().flex_1().min_w_0().truncate().child(bank.name.clone()))
        .child(div().flex_none().text_size(px(13.)).text_color(t.ink2).child(blz))
}

/// Step "login": login name and PIN, checked with the bank before anything is saved.
fn connect_login(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let Some(d) = &app.banks.connect else { return div() };
    let Some(bank) = &d.bank else { return div() };
    let (remember, explanation) = remember_pin(
        app,
        "connect-remember",
        d.remember,
        PinInfo::Connect,
        handler(cx, |this, _, cx| this.toggle_connect_remember(cx)),
        cx,
    );
    let chosen = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(t.control_bg())
        .child(ui::icon_el("bank", 22., t.ink2))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(bank.name.clone()))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(t.ink2)
                        .child(t!("connect.blz", blz = bank.blz.clone()).to_string()),
                ),
        )
        .when(!d.busy, |row| {
            row.child(
                div()
                    .id("connect-change-bank")
                    .debug_selector(|| "connect-change-bank".into())
                    .text_size(px(13.5))
                    .text_color(t.accent)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .on_click(cx.listener(|this, _, _, cx| this.connect_back_to_search(cx)))
                    .child(t!("connect.change_bank").to_string()),
            )
        });
    let submit_label = if d.busy { t!("connect.busy") } else { t!("connect.submit") };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(chosen)
        .child(div().mt(px(6.)).child(label(&t, t!("connect.login").to_string())))
        .child(d.login.clone())
        .child(div().text_size(px(12.5)).text_color(t.ink3).child(t!("connect.login.hint").to_string()))
        .child(div().mt(px(4.)).child(label(&t, t!("connect.pin").to_string())))
        .child(d.pin.clone())
        .child(remember)
        .children(explanation.map(|e| e.ml(px(34.))))
        .child(div().text_size(px(12.5)).text_color(t.ink3).child(t!("connect.privacy").to_string()))
        .child(error_line(&t, "connect-error", d.error.clone()))
        .children(d.error.is_some().then(|| copy_log(app, LogSource::Connect, cx)).flatten())
        .child(buttons(
            ghost(
                &t,
                "connect-cancel".into(),
                t!("reset.cancel").to_string(),
                handler(cx, |this, _, cx| this.close_connect(cx)),
            ),
            primary(
                &t,
                "connect-submit".into(),
                submit_label.to_string(),
                !d.busy,
                handler(cx, |this, _, cx| this.submit_login(cx)),
            ),
        ))
}

/// What the bank wants, for any of the four approval methods (bank-connection: Approval in the
/// banking app, Typed TAN, Picture to scan, Flicker code).
fn approval_body(app: &RestgeldApp, job: Job, bank: &str, view: &ApprovalView, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let mut body = div().flex().flex_col().gap(px(12.));
    match &view.approval {
        Approval::App { message, automatic, .. } => {
            body = body
                .child(div().flex().items_center().gap(px(12.)).child(ui::icon_el("phone", 30., t.accent)).child(
                    div().font_weight(FontWeight::SEMIBOLD).child(t!("approval.app.title", bank = bank).to_string()),
                ))
                .when(!message.is_empty(), |d| d.child(bank_words(&t, "approval-message", message)));
            if *automatic {
                body = body.child(
                    div()
                        .debug_selector(|| "approval-waiting".into())
                        .text_color(t.ink2)
                        .child(t!("approval.app.waiting").to_string()),
                );
            } else {
                body = body.child(div().text_color(t.ink2).child(t!("approval.app.manual").to_string())).child(
                    div().flex().child(primary(
                        &t,
                        "approval-manual".into(),
                        t!("approval.app.done").to_string(),
                        !view.busy,
                        handler(cx, move |this, _, cx| this.poll_approval(job, cx)),
                    )),
                );
            }
        }
        Approval::Tan { message, wrong, .. } => {
            if let Some(wrong) = wrong {
                let text = wrong
                    .attempts_left
                    .map_or_else(|| t!("approval.tan.wrong"), |n| t!("approval.tan.attempts", n = n));
                body = body.child(
                    div()
                        .debug_selector(|| "approval-wrong".into())
                        .text_color(t.neg)
                        .font_weight(FontWeight::MEDIUM)
                        .child(text.to_string()),
                );
            }
            body = body
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("approval.tan.title", bank = bank).to_string()))
                .when(!message.is_empty(), |d| d.child(bank_words(&t, "approval-message", message)));
            match &view.picture {
                Some(PictureView::Shown { image, width, height }) => {
                    body = body.child(
                        div().flex().justify_center().child(
                            div()
                                .debug_selector(|| "approval-picture".into())
                                .p(px(12.))
                                .rounded(px(12.))
                                // A white frame, so a code is readable in a dark theme too.
                                .bg(gpui::white())
                                .child(img(image.clone()).w(px(*width)).h(px(*height))),
                        ),
                    );
                }
                Some(PictureView::Unknown) => {
                    body = body.child(
                        div()
                            .debug_selector(|| "approval-picture-unknown".into())
                            .text_color(t.warn)
                            .child(t!("approval.picture.unknown").to_string()),
                    );
                }
                None => {}
            }
            if let Some(frames) = &view.flicker {
                body = body.child(flicker(app, frames, view.frame, cx));
            }
            if let Some(tan) = &view.tan {
                body = body.child(label(&t, t!("approval.tan").to_string())).child(
                    div().flex().items_center().gap(px(10.)).child(div().flex_1().child(tan.clone())).child(primary(
                        &t,
                        "approval-tan-submit".into(),
                        t!("approval.tan.submit").to_string(),
                        !view.busy,
                        handler(cx, move |this, _, cx| this.submit_tan(job, cx)),
                    )),
                );
            }
        }
    }
    body
}

/// The five bars of chipTAN optical with the marks for the TAN generator, and its width and
/// speed (bank-connection: Flicker code).
fn flicker(
    app: &RestgeldApp,
    frames: &[restgeld_fints::flicker::Frame],
    frame: usize,
    cx: &mut Context<RestgeldApp>,
) -> Div {
    let t = app.theme;
    let prefs = app.settings.flicker.clamped();
    let width = prefs.width as f32;
    let shown = frames.get(frame % frames.len().max(1)).copied().unwrap_or_default();
    let gap = (width * 0.04).round();
    let pad = gap;
    let bar = (width - 2. * pad - 4. * gap) / 5.;
    // Marks above the first and the last bar, where the TAN generator's arrows go.
    let marks = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            for x in [pad + bar / 2., width - pad - bar / 2.] {
                let c = point(bounds.left() + px(x), bounds.bottom());
                let mut path = PathBuilder::fill();
                path.move_to(point(c.x - px(9.), c.y - px(12.)));
                path.line_to(point(c.x + px(9.), c.y - px(12.)));
                path.line_to(c);
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, t.ink);
                }
            }
        },
    )
    .w(px(width))
    .h(px(14.));
    let mut bars = div()
        .debug_selector(|| "approval-flicker".into())
        .w(px(width))
        .h(px((width * 0.42).round()))
        .p(px(pad))
        .flex()
        .gap(px(gap))
        .rounded(px(10.))
        .bg(gpui::black());
    for on in shown {
        bars = bars.child(div().h_full().w(px(bar)).bg(if on { gpui::white() } else { gpui::black() }));
    }
    let stepper = |id: &'static str, text: &'static str, width: i32, speed: i32, cx: &mut Context<RestgeldApp>| {
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .size(px(30.))
            .rounded(px(9.))
            .flex()
            .items_center()
            .justify_center()
            .bg(t.control_bg())
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|s| s.opacity(0.8))
            .on_click(cx.listener(move |this, _, _, cx| this.change_flicker(width, speed, cx)))
            .child(text)
    };
    let (w_step, s_step) =
        (crate::settings::FlickerPrefs::WIDTH_STEP as i32, crate::settings::FlickerPrefs::SPEED_STEP as i32);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .py(px(6.))
        .child(marks)
        .child(bars)
        .child(
            div()
                .mt(px(8.))
                .flex()
                .flex_wrap()
                .justify_center()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .text_color(t.ink2)
                .child(t!("approval.flicker.width").to_string())
                .child(stepper("flicker-narrower", "−", -w_step, 0, cx))
                .child(stepper("flicker-wider", "+", w_step, 0, cx))
                .child(div().w(px(16.)))
                .child(t!("approval.flicker.speed").to_string())
                .child(stepper("flicker-slower", "−", 0, -s_step, cx))
                .child(stepper("flicker-faster", "+", 0, s_step, cx)),
        )
        .child(div().text_size(px(12.5)).text_color(t.ink3).child(t!("approval.flicker.hint").to_string()))
}

/// The approval dialog of a fetch, or its method choice after a lost session.
fn run_body(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let Some(run) = &app.banks.run else { return div() };
    let id = run.connection;
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(title(t!("approval.title", bank = run.bank_name.clone()).to_string()));
    if run.phase == Phase::ChooseMethod {
        let rows = run.methods.iter().enumerate().map(|(i, m)| {
            method_row(
                &t,
                &format!("run-method-{i}"),
                m,
                i == run.method,
                handler(cx, move |this, _, cx| this.choose_run_method(i, cx)),
            )
        });
        return body.child(div().text_color(t.ink2).child(t!("connect.method.hint").to_string())).children(rows).child(
            buttons(
                ghost(
                    &t,
                    "approval-cancel".into(),
                    t!("bank.cancel").to_string(),
                    handler(cx, move |this, _, cx| this.cancel_fetch(id, cx)),
                ),
                primary(
                    &t,
                    "run-method-ok".into(),
                    t!("connect.continue").to_string(),
                    true,
                    handler(cx, |this, _, cx| this.confirm_run_method(cx)),
                ),
            ),
        );
    }
    if let Some(view) = &run.approval {
        body = body.child(approval_body(app, Job::Fetch(id), &run.bank_name, view, cx));
    }
    body.child(div().flex().justify_end().mt(px(4.)).child(ghost(
        &t,
        "approval-cancel".into(),
        t!("bank.cancel").to_string(),
        handler(cx, move |this, _, cx| this.cancel_fetch(id, cx)),
    )))
}

/// The PIN question (bank-connection: PIN for one fetch).
fn pin_body(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let Some(prompt) = &app.banks.pin_prompt else { return div() };
    let (hint, ok) = match prompt.purpose {
        crate::banking::PinPurpose::Fetch | crate::banking::PinPurpose::Turn => (t!("pin.body"), t!("pin.submit")),
        crate::banking::PinPurpose::Remember => (t!("pin.remember_body"), t!("security.save")),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(title(t!("pin.title", bank = prompt.bank_name.clone()).to_string()))
        .child(div().text_color(t.ink2).child(hint.to_string()))
        .child(prompt.input.clone())
        .child(buttons(
            ghost(
                &t,
                "pin-prompt-cancel".into(),
                t!("reset.cancel").to_string(),
                handler(cx, |this, _, cx| this.cancel_pin(cx)),
            ),
            primary(&t, "pin-prompt-ok".into(), ok.to_string(), true, handler(cx, |this, _, cx| this.submit_pin(cx))),
        ))
}

/// Above every screen while a fetch at start waits for an approval (bank-sync: Fetch at start).
pub fn approval_notice(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Option<Div> {
    let run = app.banks.run.as_ref()?;
    if !run.at_start || run.show_dialog || !matches!(run.phase, Phase::Approval | Phase::ChooseMethod) {
        return None;
    }
    let text = t!("bank.notice.approve", bank = run.bank_name.clone()).to_string();
    let parts = Notice {
        id: "bank-approval-notice".to_owned(),
        button: "bank-approve-notice".to_owned(),
        label: t!("bank.notice.approve.button").to_string(),
        enabled: true,
        on_click: handler(cx, |this, _, cx| this.show_run_dialog(cx)),
    };
    Some(notice(app, text, parts))
}

/// Above every screen, per connection, while new accounts its fetch at start found wait to be
/// added; "Add" waits while an import runs (bank-sync: Fetch at start).
pub fn new_accounts_notices(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Vec<Div> {
    let mut out = Vec::new();
    for parked in &app.banks.parked {
        let (id, n) = (parked.connection, parked.connection.0);
        let text = t!("bank.notice.new_accounts", bank = parked.bank.clone()).to_string();
        let parts = Notice {
            id: format!("bank-new-accounts-notice-{n}"),
            button: format!("bank-new-accounts-add-{n}"),
            label: t!("bank.notice.new_accounts.button").to_string(),
            enabled: !app.import.running,
            on_click: handler(cx, move |this, _, cx| this.add_new_accounts(id, cx)),
        };
        out.push(notice(app, text, parts));
    }
    out
}

/// A notice above every screen with its button.
struct Notice {
    id: String,
    button: String,
    label: String,
    enabled: bool,
    on_click: ui::ClickHandler,
}

fn notice(app: &RestgeldApp, text: String, notice: Notice) -> Div {
    let t = app.theme;
    let id = notice.id;
    ui::card(&t)
        .debug_selector(move || id.clone())
        .mb(px(20.))
        .flex()
        .items_center()
        .gap(px(16.))
        .child(ui::icon_el("bank", 24., t.accent))
        .child(div().flex_1().min_w_0().text_size(px(14.)).child(text))
        .child(primary(&t, notice.button.into(), notice.label, notice.enabled, notice.on_click))
}
