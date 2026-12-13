//! Entry cards, the "Done" list and the automatic unassigned-spending entry
//! (planned-entries: Planned screen, Overdue entries, Mark done manually; balance-forecast:
//! Unassigned spending estimate).

use chrono::{Datelike, Days, NaiveDate};
use gpui::{Context, Div, FontWeight, IntoElement, SharedString, div, prelude::*, px, relative};
use restgeld_core::{
    AccountId, Money, detect,
    forecast::{self, Horizon, PlannedEntry, PlannedId, PlannedKind, PlannedStatus, is_overdue},
};
use restgeld_store::PlannedRecord;
use rust_i18n::t;

use super::widgets::{self, chip, handler};
use crate::{app::RestgeldApp, format, i18n::Language, ui};

/// Status tag of an open entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// "planned": its date lies ahead.
    Planned,
    /// "waiting for transaction": a range, or a one-off entry whose date has come.
    Waiting,
    /// "overdue": date or window end plus 14 days lies before the data date.
    Overdue,
}

impl Status {
    pub fn label(self) -> String {
        match self {
            Status::Planned => t!("planned.status.planned"),
            Status::Waiting => t!("planned.status.waiting"),
            Status::Overdue => t!("planned.status.overdue"),
        }
        .to_string()
    }
}

/// A range entry's window on the horizon axis (fractions 0..=1 of today → horizon end).
#[derive(Clone, Debug, PartialEq)]
pub struct RangeBar {
    pub start: f32,
    pub end: f32,
    pub from_label: String,
    pub to_label: String,
    pub axis_start: String,
    pub axis_end: String,
}

/// Date, rhythm or window of an entry.
#[derive(Clone, Debug, PartialEq)]
pub enum When {
    Date(String),
    Rhythm { rhythm: String, next: String },
    Bar(RangeBar),
}

/// Everything an active entry card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryCard {
    pub id: PlannedId,
    pub name: String,
    pub note: String,
    /// The account's name when there is more than one account.
    pub account: Option<String>,
    pub kind_label: String,
    pub is_range: bool,
    pub amount: String,
    pub when: When,
    pub status: Status,
    /// A counting detected series that looks the same (design: duplicate risk).
    pub similar: Option<String>,
}

/// Last day the bank data of an account covers (balance date or newest booking).
fn account_data_date(app: &RestgeldApp, account: AccountId) -> Option<NaiveDate> {
    let newest = app.ledger.transactions.iter().filter(|t| t.account_id == account).map(|t| t.data.booking_date).max();
    newest.max(app.ledger.balance(account).map(|b| b.date)).or(app.analysis.data_date)
}

pub fn status(entry: &PlannedEntry, data_date: Option<NaiveDate>, today: NaiveDate) -> Status {
    if data_date.is_some_and(|d| is_overdue(entry, d)) {
        return Status::Overdue;
    }
    match entry.kind {
        PlannedKind::Range { .. } => Status::Waiting,
        PlannedKind::Once { date, .. } if date <= today => Status::Waiting,
        _ => Status::Planned,
    }
}

/// Next date of a recurring entry from `today` on.
pub fn next_occurrence(entry: &PlannedEntry, today: NaiveDate) -> Option<NaiveDate> {
    let PlannedKind::Recurring { cadence, first, end, .. } = entry.kind else { return None };
    (0..10_000)
        .map_while(|n| cadence.nth(first, n))
        .take_while(|d| end.is_none_or(|end| *d <= end))
        .find(|d| *d >= today)
}

/// The date the list is sorted by.
fn sort_date(entry: &PlannedEntry, today: NaiveDate) -> NaiveDate {
    match entry.kind {
        PlannedKind::Once { date, .. } => date,
        PlannedKind::Range { from, to, .. } => from.min(to),
        PlannedKind::Recurring { .. } => next_occurrence(entry, today).unwrap_or(NaiveDate::MAX),
    }
}

fn horizon_end(app: &RestgeldApp, today: NaiveDate) -> NaiveDate {
    app.analysis.forecast.as_ref().map_or_else(
        || {
            let h = Horizon::from_months(app.settings.forecast.horizon_months).unwrap_or_default();
            forecast::horizon_end(today, h)
        },
        |f| f.horizon_end,
    )
}

fn range_bar(from: NaiveDate, to: NaiveDate, today: NaiveDate, end: NaiveDate, lang: Language) -> RangeBar {
    let (from, to) = (from.min(to), from.max(to));
    let span = (end - today).num_days().max(1) as f32;
    let frac = |d: NaiveDate| ((d - today).num_days() as f32 / span).clamp(0., 1.);
    let short_year =
        |d: NaiveDate| format!("{} ’{:02}", format::month_short(d.month0() as usize, lang), d.year() % 100);
    RangeBar {
        start: frac(from),
        end: frac(to).max(frac(from)),
        from_label: format::day_month(from, lang),
        to_label: format::day_month(to, lang),
        axis_start: format::month_short(today.month0() as usize, lang).to_owned(),
        axis_end: short_year(end),
    }
}

pub(super) fn cadence_label(c: forecast::Cadence) -> String {
    let key = format!("planned.cadence.{}", c.as_str());
    t!(&key).to_string()
}

/// The card of an active entry.
pub fn card_model(app: &RestgeldApp, record: &PlannedRecord) -> EntryCard {
    let (lang, currency) = (app.language, app.currency());
    let today = app.today();
    let e = &record.entry;
    let income = e.is_income();
    let (amount, when) = match e.kind {
        PlannedKind::Once { amount, date } => {
            (widgets::signed_amount(amount, income, currency, lang), When::Date(format::date(date, lang)))
        }
        PlannedKind::Recurring { amount, cadence, first, end } => {
            let rhythm = end.map_or_else(
                || t!("planned.rhythm", cadence = cadence_label(cadence), date = format::date(first, lang)).to_string(),
                |end| {
                    t!(
                        "planned.rhythm.until",
                        cadence = cadence_label(cadence),
                        from = format::date(first, lang),
                        until = format::date(end, lang)
                    )
                    .to_string()
                },
            );
            let next = next_occurrence(e, today).map_or_else(
                || t!("planned.no_next").to_string(),
                |d| t!("planned.next", date = format::date(d, lang)).to_string(),
            );
            (widgets::signed_amount(amount, income, currency, lang), When::Rhythm { rhythm, next })
        }
        PlannedKind::Range { min, max, from, to } => (
            widgets::range_amount(min, max, income, currency, lang),
            When::Bar(range_bar(from, to, today, horizon_end(app, today), lang)),
        ),
    };
    let data_date = account_data_date(app, e.account);
    let similar = similar_series(app, e, data_date, today);
    EntryCard {
        id: e.id,
        name: e.name.clone(),
        note: e.note.clone(),
        account: (app.ledger.accounts.len() > 1)
            .then(|| app.ledger.account(e.account).map(|a| a.name.clone()))
            .flatten(),
        kind_label: super::form::FormKind::of(&e.kind).label(),
        is_range: matches!(e.kind, PlannedKind::Range { .. }),
        amount,
        when,
        status: status(e, data_date, today),
        similar,
    }
}

/// A counting series that books the same thing as a recurring entry: same account, direction and
/// rhythm, an amount within 10 %, and an expected booking within the rhythm's tolerance of the
/// entry's next date. Amount alone is not enough: unrelated payments often cost about the same.
fn similar_series(
    app: &RestgeldApp,
    e: &PlannedEntry,
    data_date: Option<NaiveDate>,
    today: NaiveDate,
) -> Option<String> {
    let PlannedKind::Recurring { amount, cadence, .. } = e.kind else { return None };
    let next = next_occurrence(e, today)?;
    let data_date = data_date?;
    let rhythm = match cadence {
        forecast::Cadence::Weekly => detect::Cadence::Weekly,
        forecast::Cadence::Monthly => detect::Cadence::Monthly,
        forecast::Cadence::Quarterly => detect::Cadence::Quarterly,
        forecast::Cadence::Yearly => detect::Cadence::Yearly,
    };
    app.analysis
        .series
        .iter()
        .find(|s| {
            let series = s.effective();
            let tolerance = Days::new(series.cadence.tolerance_days().unsigned_abs());
            s.counts
                && series.account == e.account
                && series.cadence == rhythm
                && s.amount.is_negative() == amount.is_negative()
                && (s.amount - amount).abs().cents() * 10 <= amount.abs().cents()
                && !detect::upcoming(&series, next - tolerance, next + tolerance, data_date).is_empty()
        })
        .map(|s| s.name.clone())
}

/// Open entries in date order.
pub fn active_records(app: &RestgeldApp) -> Vec<&PlannedRecord> {
    let today = app.today();
    let mut v: Vec<_> = app.analysis.planned.iter().filter(|r| r.entry.is_open()).collect();
    v.sort_by_key(|r| (sort_date(&r.entry, today), r.entry.name.to_lowercase()));
    v
}

fn bar_element(t: &crate::theme::Theme, id: PlannedId, bar: &RangeBar) -> impl IntoElement {
    let label = |text: String| div().absolute().top_0().text_size(px(11.5)).text_color(t.ink3).child(text);
    let narrow = bar.end - bar.start < 0.3;
    let sel = format!("planned-bar-{}", id.0);
    let top_labels: Vec<Div> = if narrow {
        let text = format!("{} – {}", bar.from_label, bar.to_label);
        vec![if bar.start > 0.55 {
            label(text).right(relative(1. - bar.end))
        } else {
            label(text).left(relative(bar.start))
        }]
    } else {
        vec![
            label(bar.from_label.clone()).left(relative(bar.start)),
            label(bar.to_label.clone()).right(relative(1. - bar.end)),
        ]
    };
    div()
        .id(SharedString::from(sel.clone()))
        .debug_selector(move || sel.clone())
        .relative()
        .h(px(46.))
        .w_full()
        .children(top_labels)
        .child(div().absolute().left_0().right_0().top(px(21.)).h(px(4.)).rounded(px(2.)).bg(t.ink.opacity(0.10)))
        .child(
            div()
                .absolute()
                .top(px(17.))
                .h(px(12.))
                .left(relative(bar.start))
                .w(relative((bar.end - bar.start).max(0.02)))
                .rounded(px(6.))
                .bg(t.soft(t.accent))
                .border_1()
                .border_color(t.accent),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .flex()
                .justify_between()
                .text_size(px(11.5))
                .text_color(t.ink3)
                .child(bar.axis_start.clone())
                .child(bar.axis_end.clone()),
        )
}

fn entry_card(app: &RestgeldApp, card: &EntryCard, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let id = card.id;
    let n = id.0;
    let deleting = app.planned.confirm_delete == Some(id);
    let status_color = match card.status {
        Status::Planned => None,
        Status::Waiting => Some(t.warn),
        Status::Overdue => Some(t.neg),
    };
    let meta: Vec<String> =
        [Some(card.note.clone()).filter(|n| !n.is_empty()), card.account.clone()].into_iter().flatten().collect();
    let when = match &card.when {
        When::Date(d) => div().text_size(px(13.)).text_color(t.ink2).child(d.clone()),
        When::Rhythm { rhythm, next } => div()
            .text_size(px(13.))
            .text_color(t.ink2)
            .child(rhythm.clone())
            .child(div().text_color(t.ink3).child(next.clone())),
        When::Bar(bar) => div().w_full().child(bar_element(&t, id, bar)),
    };
    let actions = if deleting {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.neg)
                    .child(t!("planned.delete.confirm", name = card.name).to_string()),
            )
            .child(ui::danger_button(
                &t,
                format!("planned-delete-confirm-{n}").into(),
                t!("planned.action.delete").to_string(),
                handler(cx, move |this, _, cx| this.delete_planned_entry(id, cx)),
            ))
            .child(chip(
                &t,
                format!("planned-delete-cancel-{n}"),
                t!("planned.cancel").to_string(),
                handler(cx, |this, _, cx| {
                    this.planned.confirm_delete = None;
                    cx.notify();
                }),
            ))
    } else {
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(6.))
            .child(chip(
                &t,
                format!("planned-done-{n}"),
                t!("planned.action.done").to_string(),
                handler(cx, move |this, _, cx| this.set_planned_done(id, true, cx)),
            ))
            .child(chip(
                &t,
                format!("planned-edit-{n}"),
                t!("planned.action.edit").to_string(),
                handler(cx, move |this, window, cx| this.open_planned_panel(Some(id), window, cx)),
            ))
            .child(chip(
                &t,
                format!("planned-delete-{n}"),
                t!("planned.action.delete").to_string(),
                handler(cx, move |this, _, cx| {
                    this.planned.confirm_delete = Some(id);
                    cx.notify();
                }),
            ))
    };
    let sel = format!("planned-card-{n}");
    ui::card(&t)
        .id(SharedString::from(sel.clone()))
        .debug_selector(move || sel.clone())
        .px(px(22.))
        .py(px(18.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(18.))
                .child(
                    div()
                        .flex_grow(1.2)
                        .flex_basis(px(180.))
                        .min_w(px(150.))
                        .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(card.name.clone()))
                        .children(
                            (!meta.is_empty())
                                .then(|| div().text_size(px(13.)).text_color(t.ink2).child(meta.join(" · "))),
                        ),
                )
                .child(
                    div()
                        .flex_grow(0.8)
                        .flex_basis(px(130.))
                        .min_w(px(120.))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(6.))
                        .child(ui::tag(&t, card.kind_label.clone(), card.is_range.then_some(t.accent)))
                        .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(card.amount.clone())),
                )
                .child(div().flex_grow(1.4).flex_basis(px(220.)).min_w(px(180.)).child(when))
                .child(div().flex_none().child(ui::tag(&t, card.status.label(), status_color))),
        )
        .children(card.similar.as_ref().map(|name| {
            div().text_size(px(13.)).text_color(t.warn).child(t!("planned.similar", name = name).to_string())
        }))
        .child(actions)
}

/// Active entries plus the automatic unassigned-spending entry.
pub(super) fn active_list(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let records = active_records(app);
    let mut list = div().flex().flex_col().gap(px(12.));
    if records.is_empty() {
        list = list.child(
            ui::card(&t)
                .id("planned-empty")
                .debug_selector(|| "planned-empty".into())
                .px(px(22.))
                .py(px(20.))
                .text_color(t.ink2)
                .child(t!("planned.empty").to_string()),
        );
    }
    for r in records {
        let card = card_model(app, r);
        list = list.child(entry_card(app, &card, cx));
    }
    list.child(unassigned_card(app, cx))
}

/// "Unassigned spending" as an automatic entry with an on/off switch.
fn unassigned_card(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let (lang, currency) = (app.language, app.currency());
    let on = app.settings.forecast.unassigned;
    let whole = |m: Money| format::money_whole(m, currency, lang);
    let (amount, spread) = match &app.analysis.unassigned {
        Some(u) => (
            t!("planned.unassigned.per_month", amount = whole(u.per_month.expected)).to_string(),
            Some(
                t!(
                    "planned.unassigned.spread",
                    cautious = whole(u.per_month.cautious),
                    optimistic = whole(u.per_month.optimistic)
                )
                .to_string(),
            ),
        ),
        None => (t!("planned.unassigned.none").to_string(), None),
    };
    let state = if on { t!("planned.unassigned.on") } else { t!("planned.unassigned.off") };
    ui::card(&t)
        .id("planned-unassigned")
        .debug_selector(|| "planned-unassigned".into())
        .px(px(22.))
        .py(px(18.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(18.))
        .child(
            div()
                .flex_grow(1.2)
                .flex_basis(px(220.))
                .min_w(px(180.))
                .when(!on, |d| d.opacity(0.6))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t!("planned.unassigned.name").to_string()),
                )
                .child(div().text_size(px(13.)).text_color(t.ink2).child(t!("planned.unassigned.note").to_string())),
        )
        .child(
            div()
                .flex_grow(1.)
                .flex_basis(px(160.))
                .min_w(px(140.))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(6.))
                .when(!on, |d| d.opacity(0.6))
                .child(ui::tag(&t, t!("planned.unassigned.tag").to_string(), Some(t.accent)))
                .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(amount))
                .children(spread.map(|s| div().text_size(px(12.5)).text_color(t.ink3).child(s))),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().text_size(px(13.)).text_color(if on { t.ink } else { t.ink3 }).child(state.to_string()))
                .child(widgets::switch(
                    &t,
                    "planned-unassigned-switch",
                    on,
                    handler(cx, |this, _, cx| this.toggle_unassigned_estimate(cx)),
                )),
        )
}

/// Collapsed "Done" list.
pub(super) fn done_list(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Option<impl IntoElement> {
    let t = app.theme;
    let lang = app.language;
    let done: Vec<&PlannedRecord> = app.analysis.planned.iter().filter(|r| !r.entry.is_open()).collect();
    if done.is_empty() {
        return None;
    }
    let open = app.planned.done_open;
    let toggle = div()
        .id("planned-done-toggle")
        .debug_selector(|| "planned-done-toggle".into())
        .flex()
        .items_center()
        .gap(px(8.))
        .py(px(10.))
        .text_color(t.ink2)
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.text_color(t.ink))
        .on_click(cx.listener(|this, _, _, cx| {
            this.planned.done_open = !this.planned.done_open;
            cx.notify();
        }))
        .child(widgets::chevron(t.ink2, open))
        .child(t!("planned.done.title", n = done.len()).to_string());
    let mut list =
        div().id("planned-done-list").debug_selector(|| "planned-done-list".into()).flex().flex_col().gap(px(10.));
    if open {
        for r in done {
            let e = &r.entry;
            let id = e.id;
            let n = id.0;
            let amount = match e.kind {
                PlannedKind::Once { amount, .. } | PlannedKind::Recurring { amount, .. } => {
                    widgets::signed_amount(amount, e.is_income(), app.currency(), lang)
                }
                PlannedKind::Range { min, max, .. } => {
                    widgets::range_amount(min, max, e.is_income(), app.currency(), lang)
                }
            };
            let matched = e.matched_tx.and_then(|tx| app.ledger.transactions.iter().find(|x| x.id == tx)).map_or_else(
                || t!("planned.done.manual").to_string(),
                |tx| {
                    t!(
                        "planned.done.matched",
                        date = format::date(tx.data.booking_date, lang),
                        amount = format::money(tx.data.amount, app.currency(), lang)
                    )
                    .to_string()
                },
            );
            let deleting = app.planned.confirm_delete == Some(id);
            let sel = format!("planned-done-card-{n}");
            list = list.child(
                ui::card(&t)
                    .id(SharedString::from(sel.clone()))
                    .debug_selector(move || sel.clone())
                    .px(px(22.))
                    .py(px(14.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(180.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.ink2).child(e.name.clone()))
                            .child(div().text_size(px(13.)).text_color(t.ink3).child(format!("{amount} · {matched}"))),
                    )
                    .child(if deleting {
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(ui::danger_button(
                                &t,
                                format!("planned-delete-confirm-{n}").into(),
                                t!("planned.action.delete").to_string(),
                                handler(cx, move |this, _, cx| this.delete_planned_entry(id, cx)),
                            ))
                            .child(chip(
                                &t,
                                format!("planned-delete-cancel-{n}"),
                                t!("planned.cancel").to_string(),
                                handler(cx, |this, _, cx| {
                                    this.planned.confirm_delete = None;
                                    cx.notify();
                                }),
                            ))
                    } else {
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(chip(
                                &t,
                                format!("planned-reopen-{n}"),
                                t!("planned.action.reopen").to_string(),
                                handler(cx, move |this, _, cx| this.set_planned_done(id, false, cx)),
                            ))
                            .child(chip(
                                &t,
                                format!("planned-delete-{n}"),
                                t!("planned.action.delete").to_string(),
                                handler(cx, move |this, _, cx| {
                                    this.planned.confirm_delete = Some(id);
                                    cx.notify();
                                }),
                            ))
                    }),
            );
        }
    }
    Some(div().mt(px(22.)).child(toggle).when(open, |d| d.child(list)))
}

impl RestgeldApp {
    /// "Mark as done" (no transaction linked) or "Reopen".
    pub fn set_planned_done(&mut self, id: PlannedId, done: bool, cx: &mut Context<Self>) {
        let status = if done { PlannedStatus::Done } else { PlannedStatus::Open };
        if let Some(Err(e)) = self.store.as_ref().map(|s| s.set_planned_status(id, status, None)) {
            self.report_store_error("cannot change planned entry status", &e);
        }
        self.after_data_change();
        cx.notify();
    }

    pub fn delete_planned_entry(&mut self, id: PlannedId, cx: &mut Context<Self>) {
        if let Some(Err(e)) = self.store.as_ref().map(|s| s.delete_planned(id)) {
            self.report_store_error("cannot delete planned entry", &e);
        }
        self.planned.confirm_delete = None;
        self.after_data_change();
        cx.notify();
    }

    /// The automatic entry's switch, same as the setting "Include unassigned spending".
    pub fn toggle_unassigned_estimate(&mut self, cx: &mut Context<Self>) {
        self.update_forecast_prefs(|p| p.unassigned = !p.unassigned, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use restgeld_core::{Money, forecast::Cadence};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn entry(kind: PlannedKind) -> PlannedEntry {
        PlannedEntry {
            id: PlannedId(1),
            name: "x".into(),
            note: String::new(),
            account: AccountId(1),
            kind,
            status: PlannedStatus::Open,
            matched_tx: None,
        }
    }

    #[test]
    fn statuses() {
        let today = d(2026, 12, 10);
        let range = entry(PlannedKind::Range {
            min: Money::euros(-200),
            max: Money::euros(-600),
            from: d(2027, 3, 1),
            to: d(2027, 5, 31),
        });
        assert_eq!(status(&range, Some(d(2026, 12, 8)), today), Status::Waiting);
        assert_eq!(status(&range, Some(d(2027, 6, 20)), d(2027, 6, 21)), Status::Overdue);
        let once = entry(PlannedKind::Once { amount: Money::euros(-1200), date: d(2027, 7, 10) });
        assert_eq!(status(&once, Some(d(2026, 12, 8)), today), Status::Planned);
        assert_eq!(status(&once, Some(d(2027, 7, 12)), d(2027, 7, 12)), Status::Waiting);
        let yearly = entry(PlannedKind::Recurring {
            amount: Money::euros(-300),
            cadence: Cadence::Yearly,
            first: d(2025, 12, 12),
            end: None,
        });
        assert_eq!(status(&yearly, Some(d(2026, 12, 8)), today), Status::Planned);
        assert_eq!(next_occurrence(&yearly, today), Some(d(2026, 12, 12)));
    }

    #[test]
    fn bar_positions_follow_the_horizon() {
        let bar = range_bar(d(2027, 3, 1), d(2027, 5, 31), d(2026, 12, 10), d(2027, 12, 31), Language::De);
        // 81 and 172 of 386 days.
        assert!((bar.start - 81. / 386.).abs() < 1e-4, "{}", bar.start);
        assert!((bar.end - 172. / 386.).abs() < 1e-4, "{}", bar.end);
        assert_eq!(bar.axis_start, "Dez");
        assert_eq!(bar.axis_end, "Dez ’27");
        assert_eq!((bar.from_label.as_str(), bar.to_label.as_str()), ("1. Mär", "31. Mai"));
    }
}
