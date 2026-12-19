//! "Accounts" screen (accounts: Accounts screen, Empty state, Delete account, Manual balance
//! fallback; statement-import: Import result) and the new-account dialog.

use gpui::{Context, ExternalPaths, FontWeight, IntoElement, SharedString, Window, div, prelude::*, px};
use restgeld_core::{AccountId, AccountKind, Currency, Money};
use rust_i18n::t;

use crate::{
    app::RestgeldApp,
    format,
    theme::Theme,
    ui::{self, Segment},
};

pub fn kind_label(kind: AccountKind) -> String {
    match kind {
        AccountKind::Checking => t!("accounts.kind.checking"),
        AccountKind::CreditCard => t!("accounts.kind.card"),
        AccountKind::Other => t!("accounts.kind.other"),
    }
    .to_string()
}

fn ghost(t: &Theme, id: SharedString, label: String, on_click: ui::ClickHandler) -> impl IntoElement {
    let sel = id.to_string();
    div()
        .id(id)
        .debug_selector(move || sel.clone())
        .px(px(12.))
        .py(px(7.))
        .rounded(px(10.))
        .bg(t.control_bg())
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(label)
}

macro_rules! on {
    ($cx:expr, |$this:ident, $c:ident| $body:expr) => {{
        let entity = $cx.entity().downgrade();
        Box::new(move |_: &gpui::ClickEvent, _: &mut Window, app: &mut gpui::App| {
            let _ = entity.update(app, |$this: &mut RestgeldApp, $c| $body);
        }) as ui::ClickHandler
    }};
}

/// Narrowest width an account card should get, and the space between cards.
const CARD_WIDTH: f32 = 300.;
const CARD_GAP: f32 = 18.;

/// Columns for `n` account cards in `width` px: as many as fit at [`CARD_WIDTH`], then as few
/// as keep the rows equally full, so four cards stand 2 × 2 instead of 3 + 1.
fn card_columns(n: usize, width: f32) -> usize {
    let fit = ((width + CARD_GAP) / (CARD_WIDTH + CARD_GAP)).floor().max(1.) as usize;
    let n = n.max(1);
    n.div_ceil(n.div_ceil(fit))
}

pub fn render(app: &RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let lang = app.language;
    let ledger = &app.ledger;

    // Settlement confirmations: one per card is enough (it remembers the counterparty), so only
    // the newest candidate of each card shows (accounts: Credit-card settlement linking).
    let mut prompts = div().flex().flex_col().gap(px(12.));
    let mut shown_cards = vec![];
    for (i, c) in ledger.settlement_candidates.iter().enumerate() {
        if shown_cards.contains(&c.card_account)
            || ledger
                .settlement_candidates
                .iter()
                .any(|o| o.card_account == c.card_account && o.debit.data.booking_date > c.debit.data.booking_date)
        {
            continue;
        }
        shown_cards.push(c.card_account);
        let who =
            c.debit.data.counterparty_name.clone().or_else(|| c.debit.data.remittance.clone()).unwrap_or_default();
        prompts = prompts.child(
            ui::card(&t)
                .px(px(22.))
                .py(px(16.))
                .flex()
                .items_center()
                .gap(px(18.))
                .child(
                    div()
                        .flex_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t!("accounts.settlement.question").to_string()),
                        )
                        .child(div().text_size(px(13.5)).text_color(t.ink2).child(format!(
                            "{} · {} · {}",
                            format::date(c.debit.data.booking_date, lang),
                            who,
                            format::money(c.debit.data.amount, app.currency(), lang)
                        ))),
                )
                .child(ui::decide_button(
                    &t,
                    false,
                    SharedString::from(format!("settle-no-{i}")),
                    on!(cx, |this, c| this.reject_settlement_candidate(i, c)),
                ))
                .child(ui::decide_button(
                    &t,
                    true,
                    SharedString::from(format!("settle-yes-{i}")),
                    on!(cx, |this, c| this.confirm_settlement_candidate(i, c)),
                )),
        );
    }

    let shown_cards_any = !shown_cards.is_empty();

    // Account cards in equal columns; a short last row keeps the column width.
    let width = crate::app::content_width(f32::from(window.viewport_size().width));
    let columns = card_columns(ledger.accounts.len() + ledger.foreign.len(), width);
    let mut cards = div().grid().grid_cols(columns as u16).gap(px(CARD_GAP));
    let checking: Vec<_> = ledger.accounts.iter().filter(|a| a.kind == AccountKind::Checking).collect();
    for acc in &ledger.accounts {
        let id = acc.id;
        let balance = ledger.balance(id);
        let renaming = app.rename.as_ref().filter(|r| r.account == id);
        // Cards: choose the settling account right on the card (also after creation).
        let settle_choice = (acc.kind == AccountKind::CreditCard).then(|| {
            let label = div().text_size(px(13.)).text_color(t.ink2).child(t!("accounts.new.settlement").to_string());
            if checking.is_empty() {
                return div().mt(px(8.)).child(label).child(
                    div().text_size(px(13.)).text_color(t.ink3).child(t!("accounts.no_settlement").to_string()),
                );
            }
            let selected = checking.iter().position(|c| Some(c.id) == acc.settlement_account).unwrap_or(usize::MAX);
            let segments = checking
                .iter()
                .map(|c| {
                    let s = c.id;
                    Segment {
                        label: c.name.clone().into(),
                        on_select: on!(cx, |this, cx| this.set_card_settlement(id, s, cx)),
                    }
                })
                .collect();
            div().mt(px(8.)).flex().flex_col().items_start().gap(px(6.)).child(label).child(ui::segmented(
                &t,
                SharedString::from(format!("settle-{}", id.0)),
                selected,
                segments,
            ))
        });
        let last = ledger.last_import(id).map(|last| {
            let day = last.at.get(..10).unwrap_or(&last.at);
            let shown = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
                .map_or_else(|_| day.to_owned(), |date| format::date(date, lang));
            if last.from_bank {
                t!("accounts.last_fetch", date = shown).to_string()
            } else {
                t!("accounts.last_import", date = shown).to_string()
            }
        });
        // bank-sync: Statement format / Bank offers only MT940
        let bank_only = ledger.bank_only.contains(&id).then(|| {
            div()
                .id(SharedString::from(format!("bank-only-{}", id.0)))
                .debug_selector(move || format!("bank-only-{}", id.0))
                .text_size(px(13.))
                .text_color(t.ink2)
                .child(t!("accounts.bank_only").to_string())
        });
        let deleting = app.confirm_delete == Some(id);
        let tx_count = ledger.transactions.iter().filter(|x| x.account_id == id).count();
        // Planned entries of the account go with it; the question says so.
        let planned_count = app.analysis.planned.iter().filter(|r| r.entry.account == id).count();
        let delete_question = if planned_count == 0 {
            t!("accounts.delete.confirm", n = tx_count)
        } else {
            t!("accounts.delete.confirm_planned", n = tx_count, p = planned_count)
        };
        let balance_form = app.balance_form.as_ref().filter(|f| f.account == id);
        let title = card_title(app, acc, renaming.map(|r| r.input.clone()), cx);
        cards = cards.child(
            ui::card(&t)
                .debug_selector(move || format!("account-card-{}", id.0))
                // A long name inside must not widen the grid column.
                .min_w_0()
                .p(px(22.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(title)
                .child(div().text_size(px(13.)).text_color(t.ink3).child(acc.masked_identifier()))
                .child(balance_block(&t, balance, Some(app.currency()), lang))
                .children(last.map(|l| div().text_size(px(13.)).text_color(t.ink2).child(l)))
                .children(bank_only)
                .children(settle_choice)
                .children(balance_form.map(|f| {
                    div()
                        .mt(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(f.amount.clone())
                        .child(f.date.clone())
                        .child(div().min_h(px(16.)).text_size(px(13.)).text_color(t.neg).children(f.error.clone()))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(ui::button(
                                    &t,
                                    "balance-save",
                                    t!("security.save").to_string(),
                                    on!(cx, |this, c| this.save_manual_balance(c)),
                                ))
                                .child(ghost(
                                    &t,
                                    "balance-cancel".into(),
                                    t!("reset.cancel").to_string(),
                                    on!(cx, |this, c| {
                                        this.balance_form = None;
                                        c.notify();
                                    }),
                                )),
                        )
                }))
                .child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .when(app.rename.is_none(), |d| {
                            d.child(ghost(
                                &t,
                                SharedString::from(format!("rename-{}", id.0)),
                                t!("accounts.rename").to_string(),
                                on!(cx, |this, c| this.open_rename(id, c)),
                            ))
                        })
                        .when(app.balance_form.is_none(), |d| {
                            d.child(ghost(
                                &t,
                                SharedString::from(format!("balance-{}", id.0)),
                                t!("accounts.enter_balance").to_string(),
                                on!(cx, |this, c| this.open_balance_form(id, c)),
                            ))
                        })
                        .when(!deleting, |d| {
                            d.child(ghost(
                                &t,
                                SharedString::from(format!("delete-{}", id.0)),
                                t!("accounts.delete").to_string(),
                                on!(cx, |this, c| {
                                    this.confirm_delete = Some(id);
                                    c.notify();
                                }),
                            ))
                        }),
                )
                .when(deleting, |d| d.child(delete_confirm(&t, id, delete_question.to_string(), cx))),
        );
    }
    for f in &ledger.foreign {
        cards = cards.child(foreign_card(app, f, cx));
    }

    let drop = div()
        .id("drop")
        .debug_selector(|| "drop".into())
        .mt(px(18.))
        .p(px(34.))
        .rounded(px(22.))
        .border_2()
        .border_dashed()
        .border_color(t.line)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(t.accent).bg(t.accent.opacity(0.10)))
        .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.import_paths(paths.paths().to_vec(), cx)))
        .child(ui::icon_el("upload", 40., t.accent))
        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t!("accounts.drop").to_string()))
        .child(div().text_color(t.ink2).mb(px(10.)).child(t!("accounts.drop_hint").to_string()))
        .child(if app.import.running {
            div().text_color(t.ink2).child(t!("accounts.importing").to_string())
        } else {
            div().child(ui::button(&t, "pick", t!("accounts.pick").to_string(), on!(cx, |this, c| this.pick_files(c))))
        });

    let mut results = div().mt(px(14.)).flex().flex_col().gap(px(10.));
    for (i, row) in app.import.rows.iter().enumerate() {
        let title = if row.inner_files > 0 {
            t!("import.zip", name = row.name, n = row.inner_files).to_string()
        } else {
            row.name.clone()
        };
        let title = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().min_w_0().truncate().child(title))
            .when(row.fetched, |d| d.child(ui::tag(&t, t!("import.fetched").to_string(), Some(t.accent))));
        results = results.child(
            ui::card(&t)
                .id(SharedString::from(format!("result-{i}")))
                .debug_selector(move || format!("result-{i}"))
                .px(px(18.))
                .py(px(14.))
                .flex()
                .gap(px(14.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(title)
                        .child(div().text_size(px(13.)).text_color(t.ink2).child(row.accounts.join(", ")))
                        .children(
                            row.errors.iter().map(|e| div().text_size(px(13.)).text_color(t.neg).child(e.clone())),
                        ),
                )
                .child(div().text_size(px(13.)).text_color(t.ink2).child(RestgeldApp::result_summary(row))),
        );
    }
    if app.import.transfers_linked > 0 {
        results = results.child(
            div()
                .text_size(px(13.))
                .text_color(t.ink2)
                .child(t!("import.transfers", n = app.import.transfers_linked).to_string()),
        );
    }
    // statement-import: Problem report. Only a click sends the report, to GitHub in the browser.
    if let Some(report) = app.import.report().filter(|_| !app.import.running) {
        let url = crate::import::report::issue_url(&report);
        results = results.child(div().flex().child(ghost(
            &t,
            "import-report".into(),
            t!("import.report").to_string(),
            Box::new(move |_, _, cx| cx.open_url(&url)),
        )));
    }

    let banks = super::banks::section(app, cx).mt(px(22.));

    let none = ledger.accounts.is_empty() && ledger.foreign.is_empty();
    let lead = if none { t!("accounts.lead.empty") } else { t!("accounts.lead") };
    div()
        .id("screen-accounts")
        .child(ui::screen_header(&t, t!("nav.accounts").to_string(), Some(lead.to_string().into())))
        .child(prompts.when(shown_cards_any, |d| d.mb(px(18.))))
        .when(!none, |d| d.mt(px(4.)).child(cards))
        .child(drop)
        .child(results)
        .child(banks)
}

/// Name and kind of an account card, or the rename field while `renaming` holds it.
fn card_title(
    app: &RestgeldApp,
    acc: &restgeld_core::Account,
    renaming: Option<gpui::Entity<crate::text_input::TextInput>>,
    cx: &mut Context<RestgeldApp>,
) -> gpui::Div {
    let t = app.theme;
    if let Some(input) = renaming {
        return div().flex().flex_col().gap(px(8.)).child(input).child(
            div()
                .flex()
                .gap(px(8.))
                .child(ui::button(
                    &t,
                    "rename-save",
                    t!("security.save").to_string(),
                    on!(cx, |this, c| this.save_rename(c)),
                ))
                .child(ghost(
                    &t,
                    "rename-cancel".into(),
                    t!("reset.cancel").to_string(),
                    on!(cx, |this, c| this.cancel_rename(c)),
                )),
        );
    }
    div()
        .flex()
        .gap(px(10.))
        .justify_between()
        .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(acc.name.clone()))
        .child(ui::tag(&t, kind_label(acc.kind), None))
}

/// The balance with its date, or that none is known. Without `currency` (a code restgeld no
/// longer knows) the amount cannot be written and is left out.
fn balance_block(
    t: &Theme,
    balance: Option<restgeld_core::Balance>,
    currency: Option<Currency>,
    lang: crate::i18n::Language,
) -> gpui::Div {
    match (balance, currency) {
        (Some(b), Some(currency)) => div()
            .mt(px(10.))
            .child(
                div().text_size(px(30.)).font_weight(FontWeight::BOLD).child(format::money(b.amount, currency, lang)),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.ink2)
                    .child(t!("accounts.balance_at", date = format::date(b.date, lang)).to_string()),
            ),
        (Some(_), None) => div(),
        (None, _) => div()
            .mt(px(10.))
            .text_color(t.warn)
            .font_weight(FontWeight::SEMIBOLD)
            .child(t!("accounts.balance_unknown").to_string()),
    }
}

/// "Delete" asked once more, with what goes with the account.
fn delete_confirm(t: &Theme, id: AccountId, question: String, cx: &mut Context<RestgeldApp>) -> gpui::Div {
    div().mt(px(8.)).flex().flex_col().gap(px(8.)).child(div().text_color(t.neg).child(question)).child(
        div()
            .flex()
            .gap(px(8.))
            .child(ui::danger_button(
                t,
                SharedString::from(format!("delete-confirm-{}", id.0)),
                t!("accounts.delete").to_string(),
                on!(cx, |this, c| this.delete_account(id, c)),
            ))
            .child(ghost(
                t,
                "delete-cancel".into(),
                t!("reset.cancel").to_string(),
                on!(cx, |this, c| {
                    this.confirm_delete = None;
                    c.notify();
                }),
            )),
    )
}

/// The card of an account in another currency than the app's (currency: Accounts in another
/// currency): its balance in its own currency, why it does not count, rename and delete.
fn foreign_card(
    app: &RestgeldApp,
    f: &crate::import::ForeignAccount,
    cx: &mut Context<RestgeldApp>,
) -> impl IntoElement {
    let t = app.theme;
    let acc = &f.account;
    let id = acc.id;
    let renaming = app.rename.as_ref().filter(|r| r.account == id).map(|r| r.input.clone());
    let deleting = app.confirm_delete == Some(id);
    let question = if f.planned == 0 {
        t!("accounts.delete.confirm", n = f.transactions)
    } else {
        t!("accounts.delete.confirm_planned", n = f.transactions, p = f.planned)
    };
    let note = t!("accounts.foreign", account = acc.currency, setting = app.currency().code()).to_string();
    ui::card(&t)
        .id(SharedString::from(format!("foreign-{}", id.0)))
        .debug_selector(move || format!("foreign-{}", id.0))
        .min_w_0()
        .p(px(22.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(card_title(app, acc, renaming, cx))
        .child(div().text_size(px(13.)).text_color(t.ink3).child(acc.masked_identifier()))
        .child(balance_block(&t, f.balance, Currency::from_code(&acc.currency), app.language))
        .child(
            div()
                .id(SharedString::from(format!("foreign-note-{}", id.0)))
                .debug_selector(move || format!("foreign-note-{}", id.0))
                .mt(px(8.))
                .text_size(px(13.5))
                .text_color(t.warn)
                .child(note),
        )
        .child(
            div()
                .mt(px(12.))
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .when(app.rename.is_none(), |d| {
                    d.child(ghost(
                        &t,
                        SharedString::from(format!("rename-{}", id.0)),
                        t!("accounts.rename").to_string(),
                        on!(cx, |this, c| this.open_rename(id, c)),
                    ))
                })
                .when(!deleting, |d| {
                    d.child(ghost(
                        &t,
                        SharedString::from(format!("delete-{}", id.0)),
                        t!("accounts.delete").to_string(),
                        on!(cx, |this, c| {
                            this.confirm_delete = Some(id);
                            c.notify();
                        }),
                    ))
                }),
        )
        .when(deleting, |d| d.child(delete_confirm(&t, id, question.to_string(), cx)))
}

/// Modal "New account found" dialog over the whole window.
pub fn new_account_dialog(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Option<impl IntoElement> {
    let draft = app.import.asking.as_ref()?;
    let t = app.theme;
    let kinds = [AccountKind::Checking, AccountKind::CreditCard, AccountKind::Other];
    let kind_idx = kinds.iter().position(|k| *k == draft.kind).unwrap_or(0);
    let kind_segments = kinds
        .iter()
        .map(|&k| Segment { label: kind_label(k).into(), on_select: on!(cx, |this, c| this.set_draft_kind(k, c)) })
        .collect();
    let settle_idx = draft.checking.iter().position(|(id, _)| Some(*id) == draft.settlement).unwrap_or(usize::MAX);
    let settle_segments: Vec<Segment> = draft
        .checking
        .iter()
        .map(|(id, name)| {
            let id: AccountId = *id;
            Segment { label: name.clone().into(), on_select: on!(cx, |this, c| this.set_draft_settlement(id, c)) }
        })
        .collect();
    // No checking account yet: say nothing while another new account of this import may still be
    // it; afterwards a calm note (restgeld links a single checking account by itself).
    let show_settlement = draft.kind == AccountKind::CreditCard && !(settle_segments.is_empty() && draft.more_unknown);
    Some(
        div()
            .id("new-account")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.45))
            .occlude()
            .child(
                ui::card(&t)
                    .w_full()
                    .max_w(px(520.))
                    .mx(px(16.))
                    .p(px(30.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("accounts.new.title").to_string()),
                    )
                    .child(div().text_color(t.ink2).child(restgeld_core::account::mask_identifier(&draft.identifier)))
                    .child(div().text_size(px(13.)).text_color(t.ink2).child(t!("accounts.new.name").to_string()))
                    .child(draft.name.clone())
                    .child(div().text_size(px(13.)).text_color(t.ink2).child(t!("accounts.new.kind").to_string()))
                    .child(ui::segmented(&t, "new-account-kind", kind_idx, kind_segments))
                    .when(show_settlement, |d| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(t.ink2)
                                .child(t!("accounts.new.settlement").to_string()),
                        )
                        .child(if settle_segments.is_empty() {
                            div()
                                .id("new-account-no-checking")
                                .debug_selector(|| "new-account-no-checking".into())
                                .text_size(px(13.))
                                .text_color(t.ink3)
                                .child(t!("accounts.new.no_checking").to_string())
                                .into_any_element()
                        } else {
                            ui::segmented(&t, "new-account-settle", settle_idx, settle_segments).into_any_element()
                        })
                    })
                    .child(
                        div()
                            .mt(px(8.))
                            .flex()
                            .justify_end()
                            .gap(px(10.))
                            .child(ghost(
                                &t,
                                "new-account-cancel".into(),
                                t!("reset.cancel").to_string(),
                                on!(cx, |this, c| this.cancel_new_account(c)),
                            ))
                            .child(ui::button(
                                &t,
                                "new-account-ok",
                                t!("accounts.new.create").to_string(),
                                on!(cx, |this, c| this.confirm_new_account(c)),
                            )),
                    ),
            ),
    )
}

/// Parses what the user typed as an amount in `currency` (currency: Typing amounts). "." and ","
/// both mark decimals, whatever the language (`1234,56`, `1234.56`, `-12`); only with both is the
/// last one the mark and the others group (`1.234,56`, `1,234.56`), as does one repeated alone
/// (`1.234.567`). Spaces and apostrophes group too; the currency's symbol or code may stand along.
pub fn parse_amount(s: &str, currency: Currency) -> Option<Money> {
    let mut s = s.to_owned();
    // "kr" for "kr.": the period is easily left out.
    for part in [currency.symbol(), currency.symbol().trim_end_matches('.'), currency.code()] {
        s = without(&s, part);
    }
    let s: String = s
        .chars()
        .filter(|&c| !c.is_whitespace() && !matches!(c, '\'' | '\u{2019}'))
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    let count = |mark: u8| s.bytes().filter(|&b| b == mark).count();
    let decimal = match (count(b','), count(b'.')) {
        (1, 0) | (0, 1) => s.find([',', '.']),
        // None at all, or one repeated alone: grouping only.
        (_, 0) | (0, _) => None,
        _ => {
            let last = s.rfind([',', '.'])?;
            // "1.234,56,7" has no single decimal mark.
            if count(s.as_bytes()[last]) > 1 {
                return None;
            }
            Some(last)
        }
    };
    let normalised: String = s
        .char_indices()
        .filter_map(|(i, c)| match c {
            ',' | '.' if Some(i) == decimal => Some('.'),
            ',' | '.' => None,
            c => Some(c),
        })
        .collect();
    // Unlike bank files, a typed amount gets no extra decimals, not even zeros: "1234,000" is
    // more likely a slip than 1,234.00.
    if normalised.split_once('.').is_some_and(|(_, frac)| frac.len() > currency.decimals() as usize) {
        return None;
    }
    currency.parse_decimal(&normalised).ok()
}

/// `s` without every occurrence of `part`, ignoring ASCII case ("chf 12" for CHF).
fn without(s: &str, part: &str) -> String {
    if part.is_empty() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if rest.get(..part.len()).is_some_and(|head| head.eq_ignore_ascii_case(part)) {
            rest = &rest[part.len()..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// Parses `9.12.2026`, `09.12.26` (20xx) or `2026-12-09`; other year lengths are refused.
pub fn parse_date(s: &str) -> Option<chrono::NaiveDate> {
    let s = s.trim();
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let (day, month, year) = if let Some((y, rest)) = s.split_once('-') {
        let (m, d) = rest.split_once('-')?;
        (d, m, (y.len() == 4).then_some(y)?)
    } else {
        let mut parts = s.split('.');
        let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        (d, m, y)
    };
    if ![day, month, year].iter().all(|p| digits(p)) {
        return None;
    }
    let year: i32 = match year.len() {
        2 => 2000 + year.parse::<i32>().ok()?,
        4 => year.parse().ok()?,
        _ => return None,
    };
    chrono::NaiveDate::from_ymd_opt(year, month.parse().ok()?, day.parse().ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EUR: Currency = Currency::EUR;

    #[test]
    fn cards_fill_their_rows_evenly() {
        // 1014 px fit three cards: four stand 2 × 2, five 3 + 2, three in one row.
        assert_eq!([4, 5, 3, 7].map(|n| card_columns(n, 1014.)), [2, 3, 3, 3]);
        // 1680 px fit five: four in one row, six as 3 + 3.
        assert_eq!([4, 6, 10].map(|n| card_columns(n, 1680.)), [4, 3, 5]);
        // A narrow window and an empty screen still get one column.
        assert_eq!([card_columns(3, 200.), card_columns(0, 1014.)], [1, 1]);
    }

    #[test]
    fn amounts_and_dates() {
        assert_eq!(parse_amount("1.234,56", EUR), Some(Money::from_cents(123_456)));
        assert_eq!(parse_amount("−12", EUR), Some(Money::euros(-12)));
        assert_eq!(parse_amount("1234.5 €", EUR), Some(Money::from_cents(123_450)));
        assert_eq!(parse_amount("abc", EUR), None);
        assert_eq!(parse_date("9.12.2026"), chrono::NaiveDate::from_ymd_opt(2026, 12, 9));
        assert_eq!(parse_date("2026-12-09"), chrono::NaiveDate::from_ymd_opt(2026, 12, 9));
        assert_eq!(parse_date("32.1.2026"), None);
    }

    // currency: Typing amounts / Euro
    #[test]
    fn a_single_point_or_comma_marks_the_decimals() {
        let cents = |s| parse_amount(s, EUR).map(Money::cents);
        assert_eq!(cents("1500,5"), Some(150_050));
        assert_eq!(cents("1 500.50"), Some(150_050));
        assert_eq!(cents("1.500,50"), Some(150_050));
        assert_eq!(cents("1.500"), None, "three decimals, not 1,500 €");
        assert_eq!(cents("1,500"), None);
        assert_eq!(cents("1\u{a0}500"), Some(150_000), "as the app shows it");
    }

    // currency: Typing amounts / Copied amount
    #[test]
    fn copied_amounts_keep_their_grouping() {
        let cents = |s| parse_amount(s, EUR).map(Money::cents);
        assert_eq!(cents("1.234.567,89"), Some(123_456_789));
        assert_eq!(cents("1,234,567.89"), Some(123_456_789));
        assert_eq!(cents("1'234'567.89"), Some(123_456_789));
        assert_eq!(cents("1’234’567.89"), Some(123_456_789));
        assert_eq!(cents("1.234.567"), Some(123_456_700), "a repeated mark only groups");
        assert_eq!(cents("1.234,56,7"), None, "two decimal marks");
        assert_eq!(cents("1,234.56.7"), None);
    }

    // currency: Typing amounts / Yen, Three decimals
    #[test]
    fn amounts_follow_the_decimals_of_the_currency() {
        let get = |code| Currency::from_code(code).unwrap();
        let (yen, dinar, franc) = (get("JPY"), get("KWD"), get("CHF"));
        assert_eq!(parse_amount("1 500", yen), Some(Money::from_cents(1500)));
        assert_eq!(parse_amount("1500 ¥", yen), Some(Money::from_cents(1500)));
        assert_eq!(parse_amount("1.500", yen), None);
        assert_eq!(parse_amount("12,5", yen), None);
        assert_eq!(parse_amount("1.234", dinar), Some(Money::from_cents(1234)), "1.234 dinars");
        assert_eq!(parse_amount("1,234.5 KWD", dinar), Some(Money::from_cents(1_234_500)));
        assert_eq!(parse_amount("CHF 1'234.50", franc), Some(Money::from_cents(123_450)));
        assert_eq!(parse_amount("chf 12", franc), Some(Money::from_cents(1_200)), "any case");
        assert_eq!(parse_amount("12 €", franc), None, "another currency's symbol is no amount");
        assert_eq!(parse_amount("100 kr", get("DKK")), Some(Money::from_cents(10_000)), "kr. without the period");
    }

    #[test]
    fn typed_amounts_get_no_extra_decimals() {
        assert_eq!(parse_amount("1234,000", EUR), None);
        assert_eq!(parse_amount("1234.500", EUR), None);
        assert_eq!(parse_amount("1500.00", Currency::from_code("JPY").unwrap()), None);
        assert_eq!(parse_amount("1234,50", EUR), Some(Money::from_cents(123_450)));
    }

    #[test]
    fn english_amounts_and_short_years() {
        let cents = |s| parse_amount(s, EUR).map(Money::cents);
        assert_eq!(cents("1,234.56"), Some(123_456), "in a German UI");
        assert_eq!(cents("12,5"), Some(1_250));
        assert_eq!(cents("12.5"), Some(1_250));
        assert_eq!(cents("−€1\u{a0}150"), Some(-115_000));
        assert_eq!(cents("1'234.50"), Some(123_450));
        assert_eq!(cents("0,125"), None);
        let d = |y, m, d| chrono::NaiveDate::from_ymd_opt(y, m, d);
        assert_eq!(parse_date("9.12.26"), d(2026, 12, 9));
        assert_eq!(parse_date("26-12-09"), None);
        assert_eq!(parse_date("9.12.226"), None);
        assert_eq!(parse_date("9.12.2026.1"), None);
    }
}
