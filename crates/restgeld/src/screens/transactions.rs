//! "Transactions" screen (transaction-list spec): newest first, account filter, search, transfer and
//! series tags. Rows are virtualised with `uniform_list`, so 10,000 transactions scroll smoothly.

use std::{collections::HashSet, rc::Rc};

use chrono::NaiveDate;
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, IntoElement, KeyDownEvent, SharedString, Window, anchored, deferred,
    div, point, prelude::*, px, uniform_list,
};
use restgeld_core::{
    AccountId, Currency, Money, Transaction, TransactionId,
    detect::{self, Cadence, RuleAmount, SeriesKey, SeriesRule},
};
use restgeld_store::series::NewUserSeries;
use rust_i18n::t;

use crate::{
    app::RestgeldApp,
    format,
    i18n::Language,
    import::Ledger,
    screens::review::{
        Subs,
        card::{Choice, cadence_label, choice_row, ghost_button, handler},
    },
    scrollbar::{ScrollArea, scrollbar},
    text_input::{TextInput, TextInputEvent},
    ui::{self, Check, Segment},
};

/// Why selected bookings make no series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A booking without a usable counterparty.
    NoKey,
    /// Bookings of different counterparties.
    Several,
}

/// The counterparty of the selected bookings.
#[derive(Clone, Debug)]
pub struct Target {
    pub key: SeriesKey,
    /// Its bookings that are not selected.
    pub others: Vec<Transaction>,
    /// The rhythm of the selection ("Auto"), if it has one.
    pub rhythm: Option<Cadence>,
}

/// The "Make recurring" dialog (detection-review spec) for one or more bookings.
#[derive(Debug)]
pub struct RecurringForm {
    /// The selected bookings, oldest first.
    pub selected: Vec<Transaction>,
    pub target: Result<Target, Problem>,
    /// `None` is "Auto".
    pub cadence: Option<Cadence>,
    pub amount: RuleAmount,
    /// Take the counterparty's other bookings in the amount range too (else they are taken out).
    pub take_others: bool,
    pub purpose_on: bool,
    pub purpose: Entity<TextInput>,
    /// Scroll position of the dialog.
    pub scroll: ScrollArea,
    _subs: Subs,
}

/// What "Create series" stores, derived from the form.
#[derive(Clone, Debug)]
pub struct RecurringPlan {
    pub key: SeriesKey,
    pub rule: SeriesRule,
    /// Other bookings of the counterparty the rule takes: not taken out of every series already
    /// and not in another own series.
    pub others: Vec<TransactionId>,
    /// Selected bookings without the purpose text.
    pub missed: usize,
    /// Own series of selected bookings, replaced by the new one: key and name.
    pub replaces: Vec<(SeriesKey, String)>,
}

impl RestgeldApp {
    /// A click on a booking: "Make recurring" for it alone.
    pub fn open_recurring(&mut self, tx: TransactionId, cx: &mut Context<Self>) {
        self.open_recurring_for(&[tx], cx);
    }

    /// "Make recurring" in the selection bar.
    pub fn open_recurring_selection(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<TransactionId> = self.tx_selected.iter().copied().collect();
        self.open_recurring_for(&ids, cx);
    }

    /// Opens the dialog: rhythm "Auto" when the bookings have one (else the current series' or
    /// monthly), amount "Average", the purpose field filled with the latest booking's text. A single
    /// booking takes the others of its range along; a selection of several is meant exactly.
    fn open_recurring_for(&mut self, ids: &[TransactionId], cx: &mut Context<Self>) {
        let wanted: HashSet<TransactionId> = ids.iter().copied().collect();
        let mut selected: Vec<Transaction> =
            self.ledger.transactions.iter().filter(|t| wanted.contains(&t.id) && !t.is_transfer).cloned().collect();
        if selected.is_empty() {
            return;
        }
        selected.sort_by_key(|t| (t.data.booking_date, t.id));
        let target = self.recurring_target(&selected);
        let cadence = match target.as_ref().ok().and_then(|t| t.rhythm) {
            Some(_) => None,
            None => Some(self.analysis.series_of(selected[0].id).map_or(Cadence::Monthly, |s| s.effective().cadence)),
        };
        let text = selected.last().and_then(|t| t.data.remittance.clone()).unwrap_or_default();
        let purpose = cx.new(|cx| {
            let mut i = TextInput::plain(t!("tx.recurring.purpose_placeholder").to_string(), "recurring-purpose", cx);
            i.set_text(text.trim(), cx);
            i
        });
        let sub = cx.subscribe(&purpose, |this, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Submit => this.make_recurring(cx),
            TextInputEvent::Changed => cx.notify(),
        });
        self.tx_recurring = Some(RecurringForm {
            take_others: selected.len() == 1,
            selected,
            target,
            cadence,
            amount: RuleAmount::Mean,
            purpose_on: false,
            purpose,
            scroll: ScrollArea::default(),
            _subs: Subs(vec![sub]),
        });
        cx.notify();
    }

    fn recurring_target(&self, selected: &[Transaction]) -> Result<Target, Problem> {
        let keys = detect::counterparty_keys(&self.ledger.transactions, &self.analysis.detect_options);
        let mut key: Option<&SeriesKey> = None;
        for t in selected {
            let k = keys.get(&t.id).ok_or(Problem::NoKey)?;
            if key.is_some_and(|prev| prev != k) {
                return Err(Problem::Several);
            }
            key = Some(k);
        }
        let key = key.ok_or(Problem::NoKey)?.clone();
        let chosen: HashSet<TransactionId> = selected.iter().map(|t| t.id).collect();
        let others: Vec<Transaction> = self
            .ledger
            .transactions
            .iter()
            .filter(|t| !chosen.contains(&t.id) && keys.get(&t.id) == Some(&key))
            .cloned()
            .collect();
        let dates: Vec<NaiveDate> = selected.iter().map(|t| t.data.booking_date).collect();
        Ok(Target { key, others, rhythm: detect::rhythm(&dates) })
    }

    /// What "Create series" would store; `None` when the bookings make no series.
    pub fn recurring_plan(&self, form: &RecurringForm, cx: &App) -> Option<RecurringPlan> {
        let target = form.target.as_ref().ok()?;
        let magnitudes: Vec<i64> = form.selected.iter().map(|t| t.data.amount.cents().abs()).collect();
        let (min_cents, max_cents) = SeriesRule::range(&magnitudes)?;
        let purpose = form.purpose_on.then(|| form.purpose.read(cx).text().trim().to_owned()).filter(|p| !p.is_empty());
        let rule = SeriesRule {
            cadence: form.cadence.or(target.rhythm).unwrap_or(Cadence::Monthly),
            auto: form.cadence.is_none(),
            min_cents,
            max_cents,
            purpose,
            amount: form.amount,
        };
        let mut replaces: Vec<(SeriesKey, String)> = Vec::new();
        for s in form.selected.iter().filter_map(|t| self.analysis.series_of(t.id)).filter(|s| s.manual) {
            if !replaces.iter().any(|(k, _)| k == s.key()) {
                replaces.push((s.key().clone(), s.name.clone()));
            }
        }
        let excluded = &self.analysis.detect_options.excluded;
        let in_other_own = |t: &Transaction| {
            self.analysis.series_of(t.id).is_some_and(|s| s.manual && !replaces.iter().any(|(k, _)| k == s.key()))
        };
        let others = target
            .others
            .iter()
            .filter(|t| !excluded.contains(&t.id) && !in_other_own(t) && rule.takes(t))
            .map(|t| t.id);
        let sum: i64 = magnitudes.iter().sum();
        let n = magnitudes.len() as i64;
        Some(RecurringPlan {
            key: target.key.with_part((sum + n / 2) / n),
            others: others.collect(),
            missed: form.selected.iter().filter(|t| !rule.takes(t)).count(),
            rule,
            replaces,
        })
    }

    pub fn set_recurring_cadence(&mut self, cadence: Option<Cadence>, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.tx_recurring {
            f.cadence = cadence;
        }
        cx.notify();
    }

    pub fn set_recurring_amount(&mut self, amount: RuleAmount, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.tx_recurring {
            f.amount = amount;
        }
        cx.notify();
    }

    pub fn toggle_recurring_others(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.tx_recurring {
            f.take_others = !f.take_others;
        }
        cx.notify();
    }

    /// Turns the purpose text on (with the cursor in its field) or off.
    pub fn toggle_recurring_purpose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.tx_recurring {
            f.purpose_on = !f.purpose_on;
            if f.purpose_on {
                let handle = f.purpose.read(cx).focus_handle_ref().clone();
                window.focus(&handle, cx);
            }
        }
        cx.notify();
    }

    pub fn close_recurring(&mut self, cx: &mut Context<Self>) {
        self.tx_recurring = None;
        cx.notify();
    }

    /// "Create series": stores the user series (confirmed) and recomputes. Refused while the
    /// purpose text misses a selected booking.
    pub fn make_recurring(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.tx_recurring.as_ref() else { return };
        let Some(plan) = self.recurring_plan(form, cx) else { return };
        if plan.missed > 0 {
            return;
        }
        let include: Vec<TransactionId> = form.selected.iter().map(|t| t.id).collect();
        let exclude = if form.take_others { Vec::new() } else { plan.others.clone() };
        let replaces: Vec<SeriesKey> = plan.replaces.iter().map(|(k, _)| k.clone()).collect();
        let new = NewUserSeries {
            key: &plan.key,
            rule: &plan.rule,
            include: &include,
            exclude: &exclude,
            replaces: &replaces,
        };
        if let Some(Err(e)) = self.store.as_mut().map(|s| s.save_user_series(&new)) {
            // The dialog stays open with the selection; the notice says why.
            self.report_store_error("cannot save the series", &e);
            cx.notify();
            return;
        }
        self.tx_recurring = None;
        self.tx_selected.clear();
        self.after_data_change();
        cx.notify();
    }

    pub fn toggle_tx_selected(&mut self, id: TransactionId, cx: &mut Context<Self>) {
        if !self.tx_selected.remove(&id) {
            self.tx_selected.insert(id);
        }
        cx.notify();
    }

    /// The header checkbox: selects every visible booking that is no transfer, or none of them
    /// when all already are.
    pub fn toggle_visible_selected(&mut self, cx: &mut Context<Self>) {
        let search = self.tx_search.read(cx).text().to_owned();
        let visible: Vec<TransactionId> = visible_indices(self, &search)
            .into_iter()
            .map(|i| &self.ledger.transactions[i])
            .filter(|t| !t.is_transfer)
            .map(|t| t.id)
            .collect();
        if visible.iter().all(|id| self.tx_selected.contains(id)) {
            for id in &visible {
                self.tx_selected.remove(id);
            }
        } else {
            self.tx_selected.extend(visible);
        }
        cx.notify();
    }

    pub fn clear_tx_selection(&mut self, cx: &mut Context<Self>) {
        self.tx_selected.clear();
        cx.notify();
    }

    /// "Delete own series".
    pub fn delete_user_series(&mut self, key: &SeriesKey, cx: &mut Context<Self>) {
        self.tx_recurring = None;
        if let Some(Err(e)) = self.store.as_mut().map(|s| s.delete_series_rule(key)) {
            self.report_store_error("cannot delete the series", &e);
        }
        self.after_data_change();
        cx.notify();
    }
}

#[derive(Clone, Debug)]
struct Row {
    id: TransactionId,
    date: SharedString,
    who: SharedString,
    what: SharedString,
    account: SharedString,
    tag: Option<SharedString>,
    amount: SharedString,
    income: bool,
    transfer: bool,
}

/// The name shown for a transaction: the actual merchant when known. Card exports name the card
/// itself as counterparty on every entry, so card purchases show the merchant from the
/// remittance text ("REWE Markt 4711//Kartenzahlung" → "REWE Markt 4711").
pub fn display_name(tx: &Transaction, card_account: bool) -> String {
    let merchant = || {
        tx.data
            .remittance
            .as_deref()
            .map(|r| restgeld_core::detect::remittance_merchant(r).trim().to_owned())
            .filter(|m| !m.is_empty())
    };
    let card_merchant = (card_account && !tx.is_transfer).then(merchant).flatten();
    card_merchant
        .or_else(|| tx.data.ultimate_counterparty.clone())
        .or_else(|| processor(tx).map(|(merchant, _)| merchant))
        .or_else(|| tx.data.counterparty_name.clone())
        .or_else(|| tx.data.remittance.clone())
        .or_else(|| tx.data.entry_info.clone())
        .unwrap_or_default()
}

/// For a payment processor's booking: the merchant from the remittance text and the processor's
/// own name (`"Spotify AB"`, `"PayPal Europe"`).
fn processor(tx: &Transaction) -> Option<(String, String)> {
    let party = tx.data.counterparty_name.as_deref().filter(|p| restgeld_core::detect::is_payment_processor(p))?;
    let merchant = restgeld_core::detect::processor_merchant(tx.data.remittance.as_deref()?)?;
    Some((merchant.to_owned(), restgeld_core::detect::display_name(party)))
}

/// Case-insensitive match on counterparty, remittance and IBAN (transaction-list: Search).
pub fn matches_search(tx: &Transaction, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let d = &tx.data;
    [&d.counterparty_name, &d.ultimate_counterparty, &d.remittance, &d.counterparty_iban]
        .iter()
        .filter_map(|f| f.as_deref())
        .any(|f| f.to_lowercase().contains(needle_lower))
}

/// Positions in `ledger.transactions` of what "Transactions" shows: account filter, series filter and
/// search applied, newest first.
pub fn visible_indices(app: &RestgeldApp, search: &str) -> Vec<usize> {
    let needle = search.trim().to_lowercase();
    let series = app.tx_series.as_ref();
    app.ledger
        .transactions
        .iter()
        .enumerate()
        .filter(|(_, tx)| app.tx_filter.is_none_or(|a| tx.account_id == a))
        .filter(|(_, tx)| series.is_none_or(|k| app.analysis.series_of(tx.id).is_some_and(|s| s.key() == k)))
        .filter(|(_, tx)| matches_search(tx, &needle))
        .map(|(i, _)| i)
        .collect()
}

/// Filtered transactions, newest first (the ledger is already sorted).
pub fn filtered<'a>(ledger: &'a Ledger, account: Option<AccountId>, search: &str) -> Vec<&'a Transaction> {
    let needle = search.trim().to_lowercase();
    ledger
        .transactions
        .iter()
        .filter(|tx| account.is_none_or(|a| tx.account_id == a))
        .filter(|tx| matches_search(tx, &needle))
        .collect()
}

fn row(
    tx: &Transaction,
    ledger: &Ledger,
    series: &dyn Fn(&Transaction) -> Option<String>,
    currency: Currency,
    lang: Language,
) -> Row {
    let account = ledger.account(tx.account_id);
    let card = account.is_some_and(|a| a.kind == restgeld_core::AccountKind::CreditCard);
    let who = display_name(tx, card);
    let remittance = tx.data.remittance.as_deref().unwrap_or_default();
    let via_processor = tx.data.ultimate_counterparty.is_none() && !card;
    let what = if let Some((_, party)) = processor(tx).filter(|_| via_processor) {
        // "via PayPal Europe" reads better than the reference numbers of the remittance.
        t!("tx.via", party = party).to_string()
    } else if remittance.is_empty() || remittance.starts_with(who.as_str()) {
        tx.data.entry_info.clone().unwrap_or_default()
    } else {
        remittance.to_owned()
    };
    Row {
        id: tx.id,
        date: format::date(tx.data.booking_date, lang).into(),
        who: who.into(),
        what: what.into(),
        account: account.map_or_else(String::new, |a| a.name.clone()).into(),
        tag: if tx.is_transfer { Some(t!("tx.transfer").to_string().into()) } else { series(tx).map(Into::into) },
        amount: format::money(tx.data.amount, currency, lang).into(),
        income: !tx.data.amount.is_negative(),
        transfer: tx.is_transfer,
    }
}

pub fn render(app: &RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let lang = app.language;
    let ledger = &app.ledger;
    let entity = cx.entity().downgrade();

    let mut segments = vec![Segment {
        label: t!("tx.all").to_string().into(),
        on_select: Box::new({
            let entity = entity.clone();
            move |_, _, cx| {
                let _ = entity.update(cx, |this, cx| this.set_tx_filter(None, cx));
            }
        }),
    }];
    for a in &ledger.accounts {
        let id = a.id;
        let entity = entity.clone();
        segments.push(Segment {
            label: a.name.clone().into(),
            on_select: Box::new(move |_, _, cx| {
                let _ = entity.update(cx, |this, cx| this.set_tx_filter(Some(id), cx));
            }),
        });
    }
    let selected = app.tx_filter.and_then(|f| ledger.accounts.iter().position(|a| a.id == f)).map_or(0, |i| i + 1);

    // Only positions are collected here; the list builds the few visible rows itself, so a
    // redraw costs the same for 100 or 10,000 transactions.
    let search = app.tx_search.read(cx).text().to_owned();
    let shown: Rc<Vec<usize>> = Rc::new(visible_indices(app, &search));
    let count = shown.len();

    // The header checkbox speaks for the visible bookings that can be selected (no transfers).
    let selectable = shown.iter().filter(|&&i| !ledger.transactions[i].is_transfer);
    let (visible, chosen) = selectable
        .fold((0, 0), |(v, c), &i| (v + 1, c + usize::from(app.tx_selected.contains(&ledger.transactions[i].id))));
    let head_check = match chosen {
        0 => Check::Off,
        c if c == visible => Check::On,
        _ => Check::Partial,
    };

    // Columns adapt to the window: narrow windows drop the account, then the assignment column.
    let cols = Columns::for_width(f32::from(window.viewport_size().width));
    let header = div()
        .flex()
        .items_center()
        .gap(px(COLUMN_GAP))
        .px(px(12.))
        .py(px(4.))
        .text_size(px(12.5))
        .text_color(t.ink3)
        .child(ui::checkbox(
            &t,
            "tx-select-all".into(),
            head_check,
            handler(cx, |this, _, cx| this.toggle_visible_selected(cx)),
        ))
        .child(div().w(px(cols.date)).flex_none().child(t!("tx.col.date").to_string()))
        .child(div().flex_1().min_w_0().child(t!("tx.col.who").to_string()))
        .when(cols.account > 0., |d| {
            d.child(div().w(px(cols.account)).flex_none().child(t!("tx.col.account").to_string()))
        })
        .when(cols.tag > 0., |d| d.child(div().w(px(cols.tag)).flex_none().child(t!("tx.col.assignment").to_string())))
        .child(div().w(px(cols.amount)).flex_none().flex().justify_end().child(t!("tx.col.amount").to_string()));

    let list_entity = entity.clone();
    let list = uniform_list("tx-list", count, move |range, _, cx| {
        let Some(app) = list_entity.upgrade() else { return vec![] };
        let app = app.read(cx);
        let series_name = |tx: &Transaction| app.series_name_for(tx.id);
        range
            .filter_map(|i| {
                app.ledger
                    .transactions
                    .get(shown[i])
                    .map(|tx| (i, row(tx, &app.ledger, &series_name, app.currency(), lang)))
            })
            .map(|(i, r)| {
                let r = &r;
                let muted = r.transfer;
                let (entity, id) = (list_entity.clone(), r.id);
                let check = if r.transfer {
                    div().w(px(CHECK_WIDTH)).flex_none().into_any_element()
                } else {
                    let entity = list_entity.clone();
                    let state = if app.tx_selected.contains(&id) { Check::On } else { Check::Off };
                    ui::checkbox(
                        &t,
                        format!("tx-check-{i}").into(),
                        state,
                        Box::new(move |_, _, cx| {
                            let _ = entity.update(cx, |this, cx| this.toggle_tx_selected(id, cx));
                        }),
                    )
                    .into_any_element()
                };
                div()
                    .id(("tx-row", i))
                    .debug_selector(move || format!("tx-row-{i}"))
                    // Transfers are no spending; every other booking can be made recurring.
                    .when(!r.transfer, |d| {
                        d.cursor_pointer().on_click(move |_, _, cx| {
                            let _ = entity.update(cx, |this, cx| this.open_recurring(id, cx));
                        })
                    })
                    .w_full()
                    .h(px(56.))
                    .flex()
                    .gap(px(COLUMN_GAP))
                    .items_center()
                    .px(px(12.))
                    .border_t_1()
                    .border_color(t.line)
                    .text_size(px(14.))
                    .text_color(if muted { t.ink3 } else { t.ink })
                    .when(app.tx_selected.contains(&id), |d| d.bg(t.accent.opacity(0.07)))
                    .hover(|s| s.bg(t.ink.opacity(0.04)))
                    .child(check)
                    .child(div().w(px(cols.date)).flex_none().child(r.date.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(div().truncate().child(r.who.clone()))
                            .child(div().truncate().text_size(px(12.5)).text_color(t.ink3).child(r.what.clone())),
                    )
                    .when(cols.account > 0., |d| {
                        d.child(div().w(px(cols.account)).flex_none().min_w_0().truncate().child(r.account.clone()))
                    })
                    .when(cols.tag > 0., |d| {
                        d.child(div().w(px(cols.tag)).flex_none().min_w_0().flex().overflow_hidden().children(
                            r.tag.clone().map(|tag| ui::tag(&t, tag, if r.transfer { None } else { Some(t.accent) })),
                        ))
                    })
                    .child(
                        div()
                            .w(px(cols.amount))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if muted {
                                t.ink3
                            } else if r.income {
                                t.pos
                            } else {
                                t.ink
                            })
                            .child(r.amount.clone()),
                    )
            })
            .collect()
    })
    .w_full()
    .flex_1();
    let list = div()
        .relative()
        .flex_1()
        .min_h(px(120.))
        .flex()
        .flex_col()
        .child(app.tx_scroll.track_list(list))
        .child(scrollbar(&t, &app.tx_scroll, "tx-list", 0.));

    let series_chip = app.tx_series.as_ref().map(|k| {
        let name = app.analysis.series_by_key(k).map_or_else(String::new, |s| s.name.clone());
        let entity = entity.clone();
        div()
            .id("tx-series-filter")
            .debug_selector(|| "tx-series-filter".into())
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(7.))
            .rounded(px(10.))
            .bg(t.accent.opacity(0.14))
            .text_size(px(13.))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let _ = entity.update(cx, |this, cx| this.set_tx_filter(None, cx));
            })
            .child(t!("tx.series_filter", name = name).to_string())
            .child(ui::icon_el("close", 14., t.ink2))
    });

    div()
        .id("screen-transactions")
        .size_full()
        .flex()
        .flex_col()
        .child(ui::screen_header(&t, t!("nav.transactions").to_string(), Some(t!("tx.lead").to_string().into())))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.))
                .items_center()
                .mb(px(16.))
                .child(ui::segmented(&t, "tx-filter", selected, segments))
                .children(series_chip)
                .child(div().w(px(300.)).max_w_full().child(app.tx_search.clone()))
                .child(div().text_size(px(13.)).text_color(t.ink3).child(t!("tx.count", n = count).to_string())),
        )
        .child(
            ui::card(&t)
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .px(px(10.))
                .py(px(8.))
                .child(header)
                .child(list)
                .children(selection_bar(app, cx)),
        )
        .children(recurring_dialog(app, window, cx))
}

/// Below the list while bookings are selected: how many, "Make recurring", "Clear selection".
/// Selected bookings stay selected when the filter changes.
fn selection_bar(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Option<impl IntoElement> {
    if app.tx_selected.is_empty() {
        return None;
    }
    let t = app.theme;
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .pt(px(10.))
            .pb(px(4.))
            .border_t_1()
            .border_color(t.line)
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.))
                    .text_color(t.ink2)
                    .child(t!("tx.selected", n = app.tx_selected.len()).to_string()),
            )
            .child(ghost_button(
                &t,
                "tx-selection-clear".into(),
                t!("tx.selection.clear").to_string(),
                Some(handler(cx, |this, _, cx| this.clear_tx_selection(cx))),
            ))
            .child(ui::button(
                &t,
                "tx-selection-recurring",
                t!("tx.selection.recurring").to_string(),
                handler(cx, |this, _, cx| this.open_recurring_selection(cx)),
            )),
    )
}

/// "Make recurring" over a dimmed window: the bookings, what they belong to, and the rule.
fn recurring_dialog(app: &RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> Option<AnyElement> {
    let form = app.tx_recurring.as_ref()?;
    let latest = form.selected.last()?;
    let t = app.theme;
    let (lang, currency) = (app.language, app.currency());
    let card_account =
        app.ledger.account(latest.account_id).is_some_and(|a| a.kind == restgeld_core::AccountKind::CreditCard);
    let name = display_name(latest, card_account);
    let single = form.selected.len() == 1;
    let (summary, detail) = if single {
        (format::money(latest.data.amount, currency, lang), format::date(latest.data.booking_date, lang))
    } else {
        let magnitudes = form.selected.iter().map(|t| t.data.amount.abs());
        let (low, high) = (magnitudes.clone().min().unwrap_or(Money::ZERO), magnitudes.max().unwrap_or(Money::ZERO));
        let range = format!("{} – {}", format::money(low, currency, lang), format::money(high, currency, lang));
        (t!("tx.recurring.bookings", n = form.selected.len()).to_string(), range)
    };
    let mut body = div()
        .id("recurring-dialog")
        .debug_selector(|| "recurring-dialog".into())
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(t!("tx.recurring.title").to_string()))
        .child(
            div()
                .flex()
                .justify_between()
                .gap(px(12.))
                .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(summary)),
        )
        .child(div().text_size(px(13.)).text_color(t.ink2).child(detail));
    let buttons = div().flex().flex_wrap().justify_end().gap(px(8.)).mt(px(8.)).child(ghost_button(
        &t,
        "recurring-cancel".into(),
        t!("tx.recurring.cancel").to_string(),
        Some(handler(cx, |this, _, cx| this.close_recurring(cx))),
    ));
    let own = single.then(|| app.analysis.series_of(latest.id)).flatten().filter(|s| s.manual);
    let buttons = if let Some(s) = own {
        body = body.child(note(&t, t!("tx.recurring.own", name = s.name).to_string()));
        let key = s.key().clone();
        buttons.child(ui::danger_button(
            &t,
            "recurring-delete".into(),
            t!("tx.recurring.delete").to_string(),
            handler(cx, move |this, _, cx| this.delete_user_series(&key, cx)),
        ))
    } else if let Some(plan) = app.recurring_plan(form, cx) {
        body = body.child(rule_fields(app, form, &plan, &name, cx));
        if plan.missed > 0 {
            buttons.child(disabled_button(&t, "recurring-create", t!("tx.recurring.create").to_string()))
        } else {
            buttons.child(ui::button(
                &t,
                "recurring-create",
                t!("tx.recurring.create").to_string(),
                handler(cx, |this, _, cx| this.make_recurring(cx)),
            ))
        }
    } else {
        let text = match form.target {
            Err(Problem::Several) => t!("tx.recurring.several"),
            _ if single => t!("tx.recurring.no_key"),
            _ => t!("tx.recurring.no_key_some"),
        };
        body = body.child(note(&t, text.to_string()));
        buttons
    };
    let viewport = window.viewport_size();
    let content = div().id("recurring-card").max_h(viewport.height - px(32.)).p(px(28.)).child(body.child(buttons));
    let card = ui::card(&t).relative().w_full().max_w(px(540.)).child(form.scroll.track(content)).child(scrollbar(
        &t,
        &form.scroll,
        "recurring",
        ui::CARD_RADIUS,
    ));
    Some(
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("recurring-overlay")
                    .w(viewport.width)
                    .h(viewport.height)
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.45))
                    .occlude()
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        if ev.keystroke.key == "escape" {
                            this.close_recurring(cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(card),
            ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

/// The rule of a new series: what it belongs to so far, its amount range, the other bookings in
/// that range, the purpose text, the rhythm and the amount.
fn rule_fields(
    app: &RestgeldApp,
    form: &RecurringForm,
    plan: &RecurringPlan,
    name: &str,
    cx: &mut Context<RestgeldApp>,
) -> impl IntoElement {
    let t = app.theme;
    let (lang, currency) = (app.language, app.currency());
    let cents = |c: i64| format::money(Money::from_cents(c), currency, lang);
    let mut col = div().flex().flex_col().gap(px(8.));
    if let [only] = form.selected.as_slice()
        && let Some(s) = app.analysis.series_of(only.id)
    {
        col = col.child(note(&t, t!("tx.recurring.current", name = s.name).to_string()));
    }
    for (_, old) in &plan.replaces {
        col = col.child(note(&t, t!("tx.recurring.replaces", name = old).to_string()));
    }
    let (min, max) = (cents(plan.rule.min_cents), cents(plan.rule.max_cents));
    col = col.child(note(&t, t!("tx.recurring.range", name = name, min = min, max = max).to_string()));
    if !plan.others.is_empty() {
        col = col.child(check_line(
            &t,
            "recurring-others",
            form.take_others,
            t!("tx.recurring.others", n = plan.others.len()).to_string(),
            handler(cx, |this, _, cx| this.toggle_recurring_others(cx)),
        ));
    }

    // Purpose text: off by default; filled with the latest booking's text to shorten.
    col = col.child(check_line(
        &t,
        "recurring-purpose-on",
        form.purpose_on,
        t!("tx.recurring.purpose").to_string(),
        handler(cx, RestgeldApp::toggle_recurring_purpose),
    ));
    if form.purpose_on {
        col = col.child(form.purpose.clone()).child(hint(&t, t!("tx.recurring.purpose_hint").to_string()));
        if plan.missed > 0 {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(t.neg)
                    .child(t!("tx.recurring.purpose_missed", n = plan.missed).to_string()),
            );
        }
    }

    // Rhythm: "Auto" shows what the bookings fit; without a rhythm it cannot be chosen.
    let rhythm = form.target.as_ref().ok().and_then(|target| target.rhythm);
    let auto = Choice {
        selector: "recurring-cadence-auto".into(),
        label: rhythm.map_or_else(
            || t!("tx.recurring.auto_none").to_string(),
            |c| t!("tx.recurring.auto", cadence = cadence_label(c)).to_string(),
        ),
        active: form.cadence.is_none(),
        on_click: rhythm.is_some().then(|| handler(cx, |this, _, cx| this.set_recurring_cadence(None, cx))),
    };
    let mut cadences = vec![auto];
    cadences.extend(Cadence::ALL.iter().enumerate().map(|(i, &c)| Choice {
        selector: format!("recurring-cadence-{i}"),
        label: cadence_label(c),
        active: form.cadence == Some(c),
        on_click: Some(handler(cx, move |this, _, cx| this.set_recurring_cadence(Some(c), cx))),
    }));
    col = col
        .child(label(&t, t!("tx.recurring.cadence").to_string()))
        .child(div().flex().child(choice_row(&t, cadences)));

    // Amount, with the value each choice gives for the selected bookings.
    let amounts: Vec<(NaiveDate, Money)> = form.selected.iter().map(|t| (t.data.booking_date, t.data.amount)).collect();
    let amount_choices = RuleAmount::ALL
        .iter()
        .map(|&a| {
            let value =
                detect::rule_amount(&amounts, a).map_or_else(String::new, |m| format::money(m.abs(), currency, lang));
            let label = match a {
                RuleAmount::Mean => t!("tx.recurring.amount_mean", amount = value),
                RuleAmount::Latest => t!("tx.recurring.amount_latest", amount = value),
                RuleAmount::Highest => t!("tx.recurring.amount_highest", amount = value),
            };
            Choice {
                selector: format!("recurring-amount-{}", a.as_str()),
                label: label.to_string(),
                active: form.amount == a,
                on_click: Some(handler(cx, move |this, _, cx| this.set_recurring_amount(a, cx))),
            }
        })
        .collect();
    col.child(label(&t, t!("tx.recurring.amount").to_string()))
        .child(div().flex().child(choice_row(&t, amount_choices)))
        .child(hint(&t, t!("tx.recurring.amount_hint").to_string()))
}

fn note(t: &crate::theme::Theme, text: String) -> gpui::Div {
    div().mt(px(6.)).text_color(t.ink2).child(text)
}

fn label(t: &crate::theme::Theme, text: String) -> gpui::Div {
    div().mt(px(6.)).text_size(px(13.)).text_color(t.ink2).child(text)
}

fn hint(t: &crate::theme::Theme, text: String) -> gpui::Div {
    div().text_size(px(12.5)).text_color(t.ink3).child(text)
}

/// A checkbox with its text.
fn check_line(
    t: &crate::theme::Theme,
    selector: &'static str,
    on: bool,
    text: String,
    on_click: ui::ClickHandler,
) -> gpui::Div {
    let state = if on { Check::On } else { Check::Off };
    div()
        .mt(px(2.))
        .ml(px(-6.))
        .flex()
        .items_center()
        .gap(px(4.))
        .child(ui::checkbox(t, selector.into(), state, on_click))
        .child(div().text_color(t.ink2).child(text))
}

/// A primary button that cannot be pressed now.
fn disabled_button(t: &crate::theme::Theme, id: &'static str, text: String) -> gpui::Stateful<gpui::Div> {
    div()
        .debug_selector(move || id.to_owned())
        .id(id)
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(t.accent)
        .opacity(0.4)
        .text_color(t.card)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .child(text)
}

/// Width of the checkbox column.
const CHECK_WIDTH: f32 = 30.;

/// Space between table columns.
const COLUMN_GAP: f32 = 16.;

/// Column widths in px; 0 hides a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub date: f32,
    pub account: f32,
    pub tag: f32,
    pub amount: f32,
}

impl Columns {
    /// Widths for a window of `width` px. The name column takes the rest and keeps at least
    /// about 220 px: first the account column goes, then the assignment column.
    pub fn for_width(width: f32) -> Self {
        let (date, amount) = (96., 116.);
        if width >= 1180. {
            Self { date, account: 160., tag: 170., amount }
        } else if width >= 900. {
            Self { date, account: 0., tag: 150., amount }
        } else {
            Self { date: 88., account: 0., tag: 0., amount: 104. }
        }
    }
}
