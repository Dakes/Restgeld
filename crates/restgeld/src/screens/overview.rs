//! "Overview" (overview-screen spec, design D5/D6): the free-to-spend hero with its warnings and
//! three facts, the balance chart with account switch, past range and hover details, the next
//! 30 days and the review hint.
//!
//! Every text comes from a small pure function of the app state ([`hero`], [`chart_data`],
//! [`tooltip`], [`upcoming`], [`review_hint`]); `render` only lays them out, so tests read the
//! texts from the same functions the screen uses.

pub mod chart;

use std::{
    cell::Cell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use chrono::{Months, NaiveDate};
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Context, Div, ElementId, FontWeight, Hsla, IntoElement,
    MouseMoveEvent, Pixels, Window, canvas, div, prelude::*, px,
};
use restgeld_core::{
    Account, AccountId, AccountKind, Currency, Money,
    detect::{EstimateChoice, UserDecision},
    forecast::{DayPoint, EventKind, ForecastEvent, PlannedKind, Scenario},
};
use rust_i18n::t;

use crate::{
    analysis::Section,
    app::{RestgeldApp, Tab},
    format,
    i18n::Language,
    motion,
    theme::Theme,
    ui,
};
use chart::{ChartData, ChartStyle, DayValue, Scale};

/// Past ranges offered above the chart, in months (balance-forecast D7).
pub const PAST_RANGES: [u32; 3] = [3, 6, 12];

/// Screen state kept on the app.
#[derive(Debug, Default)]
pub struct OverviewState {
    /// Account shown in the chart and the 30-day list; `None` is "All accounts".
    pub view: Option<AccountId>,
    /// Day under the pointer.
    pub hover: Option<NaiveDate>,
    hero: Option<CountUp>,
    /// Fingerprint of the drawn chart data; a new one restarts the draw-in.
    chart_key: u64,
    chart_generation: u64,
    /// Written while painting the chart.
    pub(crate) probe: Rc<ChartProbe>,
}

/// What the last paint of the chart saw.
#[derive(Debug, Default)]
pub(crate) struct ChartProbe {
    pub(crate) bounds: Cell<Option<Bounds<Pixels>>>,
    /// Draw-in time of the last paint, 0 to 1.
    pub(crate) progress: Cell<f32>,
}

/// The hero amount counting from `from` to `to` (design D6).
#[derive(Clone, Debug)]
struct CountUp {
    from: Money,
    to: Money,
    generation: u64,
    /// Last value shown, to continue from when the amount changes mid-count.
    shown: Rc<Cell<Money>>,
    done: Rc<Cell<bool>>,
}

impl OverviewState {
    /// Starts a count-up when the amount changed: from 0 on the first view, else from the value
    /// shown. Once finished it rests on the amount, so revisiting the screen does not count again.
    fn count_to(&mut self, amount: Money) -> CountUp {
        let c = self.hero.get_or_insert_with(|| CountUp {
            from: Money::ZERO,
            to: amount,
            generation: 0,
            shown: Rc::default(),
            done: Rc::default(),
        });
        if c.to != amount {
            c.from = if c.done.get() { c.to } else { c.shown.get() };
            c.to = amount;
            c.generation += 1;
            c.done.set(false);
        } else if c.done.get() {
            c.from = c.to;
        }
        c.clone()
    }

    /// The hero amount as last drawn (it counts towards "Free to spend").
    pub fn shown_amount(&self) -> Option<Money> {
        self.hero.as_ref().map(|c| c.shown.get())
    }
}

impl RestgeldApp {
    /// Shows all accounts (`None`) or one account in the chart and the 30-day list.
    pub fn set_overview_account(&mut self, account: Option<AccountId>, cx: &mut Context<Self>) {
        if self.overview.view != account {
            self.overview.view = account;
            cx.notify();
        }
    }

    /// Past range of the chart in months; stored with the forecast settings.
    pub fn set_past_months(&mut self, months: u32, cx: &mut Context<Self>) {
        if self.settings.forecast.past_months != months {
            self.update_forecast_prefs(|p| p.past_months = months, cx);
        }
    }

    /// The day under the pointer, or `None` when it left the chart.
    pub fn hover_chart(&mut self, date: Option<NaiveDate>, cx: &mut Context<Self>) {
        if self.overview.hover != date {
            self.overview.hover = date;
            cx.notify();
        }
    }
}

// ---------------------------------------------------------------- texts and data

/// One of the three facts next to the hero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: String,
    pub value: String,
    pub detail: String,
}

/// Hero texts; they always refer to all accounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hero {
    /// "Free to spend" (shown counting).
    pub free: Money,
    pub sentence: String,
    /// "It gets tight …" with date and shortfall.
    pub tight: Option<String>,
    /// The forecast rests on old data.
    pub stale: Option<String>,
    /// Accounts without a known balance: the forecast starts them at zero.
    pub no_balance: Option<String>,
    /// "Balance today", "Lowest point", "In 12 months".
    pub facts: [Fact; 3],
}

pub fn hero(app: &RestgeldApp) -> Option<Hero> {
    let f = app.analysis.forecast.as_ref()?;
    let (lang, currency) = (app.language, app.currency());
    let settings = app.settings.forecast.settings(currency);
    let whole = |m: Money| format::money_whole(m, currency, lang);
    // Amounts and dates inside running text never break between number and unit.
    let glued = |s: String| s.replace(' ', "\u{a0}");
    let end = glued(format::month_year(f.horizon_end, lang));
    let buffer = glued(whole(settings.buffer));
    let sentence = if f.tight.is_some() {
        t!("overview.sentence_tight", end = end, buffer = buffer)
    } else {
        t!("overview.sentence", end = end, buffer = buffer)
    };
    let [expected, cautious, optimistic] =
        [Scenario::Expected, Scenario::Cautious, Scenario::Optimistic].map(Scenario::index);
    // Every account keeps its start balance up to its own data date, so the first day of the
    // forecast holds the total at the data date.
    let now = f.days.first().map_or(Money::ZERO, |d| d.total[expected]);
    let now_detail = if f.stale {
        t!("overview.fact.as_of", date = format::date(f.oldest_data_date, lang))
    } else {
        t!("overview.fact.all_accounts")
    };
    Some(Hero {
        free: f.free_to_spend,
        sentence: sentence.into_owned(),
        tight: f.tight.map(|(date, short)| {
            t!("overview.tight", date = glued(format::date(date, lang)), amount = glued(whole(short))).into_owned()
        }),
        stale: f.stale.then(|| t!("overview.stale", date = glued(format::date(f.oldest_data_date, lang))).into_owned()),
        no_balance: no_balance(app, &glued(whole(Money::ZERO))),
        facts: [
            Fact { label: t!("overview.fact.now").into_owned(), value: whole(now), detail: now_detail.into_owned() },
            Fact {
                label: t!("overview.fact.low").into_owned(),
                value: whole(f.lowest.1),
                detail: t!("overview.fact.low_detail", date = format::date(f.lowest.0, lang)).into_owned(),
            },
            Fact {
                label: t!("overview.fact.end", n = settings.horizon.months()).into_owned(),
                value: whole(f.end[expected]),
                detail: format!("{} – {}", whole(f.end[cautious]), whole(f.end[optimistic])),
            },
        ],
    })
}

/// The selected account if it still exists, with its index in `ledger.accounts` (the order of
/// the forecast's per-account values).
fn selected(app: &RestgeldApp) -> Option<(usize, &Account)> {
    let id = app.overview.view?;
    app.ledger.accounts.iter().enumerate().find(|(_, a)| a.id == id)
}

/// Real end-of-day balances from `start` to the newest day all included accounts know.
fn past_balances(app: &RestgeldApp, account: Option<AccountId>, start: NaiveDate) -> Vec<(NaiveDate, Money)> {
    let histories: Vec<&[(NaiveDate, Money)]> = app
        .analysis
        .history
        .iter()
        .filter(|(id, h)| account.is_none_or(|a| a == *id) && !h.is_empty())
        .map(|(_, h)| h.as_slice())
        .collect();
    let (Some(first), Some(last)) =
        (histories.iter().map(|h| h[0].0).max(), histories.iter().map(|h| h[h.len() - 1].0).min())
    else {
        return vec![];
    };
    // Histories hold one point per day, so a day's index is its distance from the first.
    let value = |h: &[(NaiveDate, Money)], d: NaiveDate| {
        usize::try_from((d - h[0].0).num_days()).ok().and_then(|i| h.get(i)).map_or(Money::ZERO, |p| p.1)
    };
    first
        .max(start)
        .iter_days()
        .take_while(|d| *d <= last)
        .map(|d| (d, histories.iter().map(|h| value(h, d)).sum()))
        .collect()
}

/// What the chart shows for the selected view (all accounts or one account).
pub fn chart_data(app: &RestgeldApp) -> Option<ChartData> {
    let f = app.analysis.forecast.as_ref()?;
    let first_day = f.days.first()?.date;
    let view = selected(app);
    let account = view.map(|(_, a)| a.id);

    // Past range, limited to the imported history.
    let months = app.settings.forecast.past_months.clamp(1, 12);
    let wanted = f.today.checked_sub_months(Months::new(months)).unwrap_or(f.today);
    let first_booking = app
        .ledger
        .transactions
        .iter()
        .filter(|t| account.is_none_or(|a| a == t.account_id))
        .map(|t| t.data.booking_date)
        .min();
    let start = wanted.max(first_booking.unwrap_or(first_day)).min(f.today);

    let past = past_balances(app, account, start);
    let pick = |p: &DayPoint| match view {
        Some((i, _)) => p.per_account.get(i).copied().unwrap_or([Money::ZERO; 3]),
        None => p.total,
    };
    // The forecast continues where the past ends; a gap between both (bookings after the last
    // balance) is bridged from the last real balance.
    let mut future = vec![];
    let mut from = start.max(first_day);
    if let Some(&(last, value)) = past.last() {
        if last < first_day {
            future.push((last, [value; 3]));
        }
        from = from.max(last);
    }
    future.extend(f.days.iter().filter(|p| p.date >= from).map(|p| (p.date, pick(p))));

    // The buffer is about money for daily life: all accounts or a checking account, not a card.
    let shows_buffer = view.is_none_or(|(_, a)| a.kind == AccountKind::Checking);
    let cautious = Scenario::Cautious.index();
    let lowest = match view {
        _ if !shows_buffer => None,
        None => Some(f.lowest),
        Some(_) => future.iter().filter(|p| p.0 >= f.today).min_by_key(|p| p.1[cautious]).map(|p| (p.0, p.1[cautious])),
    };
    Some(ChartData {
        start,
        today: f.today,
        end: f.horizon_end,
        past,
        future,
        buffer: shows_buffer.then(|| app.settings.forecast.settings(app.currency()).buffer),
        lowest,
        currency: app.currency(),
    })
}

/// Tooltip lines for a day: the date, then the real balance (past) or the expected balance and
/// the cautious-to-optimistic range (future).
pub fn tooltip(data: &ChartData, day: NaiveDate, lang: Language) -> Option<Vec<String>> {
    let whole = |m: Money| format::money_whole(m, data.currency, lang);
    let lines = match data.value_on(day)? {
        DayValue::Past(m) => vec![t!("overview.tip.balance", amount = whole(m)).into_owned()],
        DayValue::Future(v) => vec![
            t!("overview.tip.expected", amount = whole(v[Scenario::Expected.index()])).into_owned(),
            t!(
                "overview.tip.range",
                low = whole(v[Scenario::Cautious.index()]),
                high = whole(v[Scenario::Optimistic.index()])
            )
            .into_owned(),
        ],
    };
    Some(std::iter::once(chart::long_date(day, lang)).chain(lines).collect())
}

/// Colour of an amount in the 30-day list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Out,
    In,
    /// Moves money between own accounts.
    Neutral,
}

/// One row of "Next 30 days".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpcomingRow {
    pub date: String,
    pub name: String,
    /// "Transfer" on card settlements.
    pub tag: Option<String>,
    pub note: String,
    pub amount: String,
    pub tone: Tone,
}

/// Forecast events of the next 30 days for the selected view. In the total view a card
/// settlement changes nothing ("±0 €"); in an account view it shows that account's side.
pub fn upcoming(app: &RestgeldApp) -> Vec<UpcomingRow> {
    let Some(f) = &app.analysis.forecast else { return vec![] };
    let view = selected(app).map(|(_, a)| a.id);
    f.next_events.iter().filter_map(|e| upcoming_row(app, e, view)).collect()
}

fn tone(m: Money) -> Tone {
    match m.cents() {
        c if c > 0 => Tone::In,
        c if c < 0 => Tone::Out,
        _ => Tone::Neutral,
    }
}

/// `+3 620 €`, `−85 €` (de) or `+€3 620`, `−€85` (en).
fn signed(m: Money, currency: Currency, lang: Language) -> String {
    let s = format::money_whole(m, currency, lang);
    if m > Money::ZERO { format!("+{s}") } else { s }
}

fn upcoming_row(app: &RestgeldApp, e: &ForecastEvent, view: Option<AccountId>) -> Option<UpcomingRow> {
    let (lang, currency) = (app.language, app.currency());
    let date = format::day_month(e.date, lang);
    if let EventKind::Settlement { card } = e.kind {
        // `amount` is what reaches the settlement account (negative for card spending).
        let effect = match view {
            None => None,
            Some(v) if v == e.account => Some(e.amount),
            Some(v) if v == card => Some(-e.amount),
            Some(_) => return None,
        };
        return Some(UpcomingRow {
            date,
            name: t!("overview.next.settlement", card = e.name).into_owned(),
            tag: Some(t!("overview.next.transfer").into_owned()),
            note: t!("overview.next.transfer_note").into_owned(),
            amount: effect.map_or_else(
                || format!("±{}", format::money_whole(Money::ZERO, currency, lang)),
                |m| signed(m, currency, lang),
            ),
            tone: effect.map_or(Tone::Neutral, tone),
        });
    }
    if view.is_some_and(|v| v != e.account) {
        return None;
    }
    Some(UpcomingRow {
        date,
        name: e.name.clone(),
        tag: None,
        note: event_note(app, e),
        amount: signed(e.amount, currency, lang),
        tone: tone(e.amount),
    })
}

/// "detected with certainty", "confirmed", "cautious estimate", "planned", … plus "overdue".
fn event_note(app: &RestgeldApp, e: &ForecastEvent) -> String {
    let base = if let EventKind::Planned(id) = e.kind {
        let range =
            app.analysis.planned.iter().any(|r| r.entry.id == id && matches!(r.entry.kind, PlannedKind::Range { .. }));
        if range { t!("overview.note.planned_range") } else { t!("overview.note.planned") }
    } else {
        let series =
            app.analysis.series.iter().find(|s| s.counts && s.name == e.name && s.detected.account == e.account);
        match series {
            Some(s) if s.is_group() && s.decision.user_amount.is_none() => match s.decision.estimate {
                EstimateChoice::Cautious => t!("overview.note.cautious"),
                EstimateChoice::Average => t!("overview.note.average"),
            },
            Some(s) if s.decision.decision == UserDecision::Confirmed => t!("overview.note.confirmed"),
            Some(s) if s.detected.certain => t!("overview.note.certain"),
            _ => t!("overview.note.detected"),
        }
    };
    if e.late { t!("overview.note.late", note = base).into_owned() } else { base.into_owned() }
}

/// Names the accounts whose balance is unknown: "Free to spend" counts them from `zero` on.
fn no_balance(app: &RestgeldApp, zero: &str) -> Option<String> {
    let names: Vec<&str> = app
        .ledger
        .accounts
        .iter()
        .filter(|a| app.ledger.balances.iter().any(|(id, b)| *id == a.id && b.is_none()))
        .map(|a| a.name.as_str())
        .collect();
    (!names.is_empty()).then(|| t!("overview.no_balance", names = names.join(", "), amount = zero).into_owned())
}

/// Text of the review hint, or `None` when nothing waits (the card is hidden then).
pub fn review_hint(app: &RestgeldApp) -> Option<String> {
    let waiting: Vec<_> = app.analysis.series.iter().filter(|s| s.section == Section::Review).collect();
    let counting = waiting.iter().filter(|s| s.counts).count();
    let text = match (waiting.len(), counting) {
        (0, _) => return None,
        (1, 1) => t!("overview.hint.counting_one"),
        (1, _) => t!("overview.hint.waiting_one"),
        (n, c) if c == n => t!("overview.hint.counting", n = n),
        (n, 0) => t!("overview.hint.waiting", n = n),
        (n, c) => t!("overview.hint.mixed", n = n, m = c),
    };
    Some(text.into_owned())
}

// ---------------------------------------------------------------- rendering

fn on(
    cx: &mut Context<RestgeldApp>,
    f: impl Fn(&mut RestgeldApp, &mut Context<RestgeldApp>) + 'static,
) -> ui::ClickHandler {
    let entity = cx.entity().downgrade();
    Box::new(move |_, _, app| {
        let _ = entity.update(app, |this, cx| f(this, cx));
    })
}

fn fingerprint(data: &ChartData) -> u64 {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

pub fn render(app: &mut RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> AnyElement {
    let t = app.theme;
    let root = div().id("screen-overview").debug_selector(|| "screen-overview".into()).flex().flex_col();
    let (Some(hero), Some(data)) = (hero(app), chart_data(app)) else {
        return root
            .child(ui::screen_header(&t, Tab::Overview.label(), Some(t!("overview.unavailable").into_owned().into())))
            .into_any_element();
    };
    // A hover left over from before switching screens: the pointer is elsewhere now.
    let pointer = window.mouse_position();
    if app.overview.probe.bounds.get().is_none_or(|b| !b.contains(&pointer)) {
        app.overview.hover = None;
    }
    let count = app.overview.count_to(hero.free);
    let key = fingerprint(&data);
    if key != app.overview.chart_key {
        app.overview.chart_key = key;
        app.overview.chart_generation += 1;
    }
    // About 40 % of the window height, like the mockup's 340 px at 860 px.
    let chart_height = (f32::from(window.viewport_size().height) * 0.4).clamp(260.0, 440.0);
    root.child(hero_row(app, &hero, count, cx))
        .child(chart_card(app, &Rc::new(data), chart_height, cx))
        .child(lower_row(app, cx))
        .into_any_element()
}

fn hero_row(app: &RestgeldApp, hero: &Hero, count: CountUp, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let (lang, currency) = (app.language, app.currency());
    let CountUp { from, to, generation, shown, done } = count;
    let amount = div()
        .id("ov-free")
        .debug_selector(|| "ov-free".into())
        .text_size(px(76.))
        .line_height(px(84.))
        .font_weight(FontWeight::BOLD)
        .font_features(chart::tabular_numbers())
        .text_color(t.ink)
        .with_animation(
            ElementId::NamedInteger("ov-free-count".into(), generation),
            Animation::new(motion::CHART),
            move |el, delta| {
                let eased = 1.0 - (1.0 - f64::from(delta)).powi(3);
                let value = from + Money::from_cents(((to - from).cents() as f64 * eased).round() as i64);
                shown.set(value);
                if delta >= 1.0 {
                    done.set(true);
                }
                el.child(format::money_whole(value, currency, lang))
            },
        );
    let stale = hero.stale.clone().map(|text| {
        notice(&t, "ov-stale", t.warn, text).child(ghost(
            &t,
            "ov-stale-go",
            t!("overview.stale_go").into_owned(),
            on(cx, |this, cx| this.select(Tab::Accounts, cx)),
        ))
    });
    let no_balance = hero.no_balance.clone().map(|text| {
        notice(&t, "ov-no-balance", t.warn, text).child(ghost(
            &t,
            "ov-no-balance-go",
            t!("overview.stale_go").into_owned(),
            on(cx, |this, cx| this.select(Tab::Accounts, cx)),
        ))
    });
    let left = div()
        .debug_selector(|| "ov-hero".into())
        .flex()
        .flex_col()
        .flex_grow(1.05)
        .flex_basis(px(380.))
        .min_w(px(300.))
        .child(div().text_color(t.ink2).child(t!("overview.free").into_owned()))
        .child(amount)
        .child(div().mt(px(10.)).max_w(px(560.)).text_color(t.ink2).child(hero.sentence.clone()))
        .children(hero.tight.clone().map(|text| notice(&t, "ov-tight", t.neg, text)))
        .children(stale)
        .children(no_balance);
    let facts =
        div().flex().flex_wrap().gap(px(12.)).flex_grow(1.).flex_basis(px(480.)).children(
            hero.facts.iter().zip(["ov-fact-now", "ov-fact-low", "ov-fact-end"]).map(|(f, id)| fact(&t, id, f)),
        );
    div().flex().flex_wrap().items_end().gap(px(28.)).child(left).child(facts)
}

fn fact(t: &Theme, id: &'static str, f: &Fact) -> Div {
    ui::card(t)
        .debug_selector(move || id.into())
        .flex_grow(1.)
        .flex_basis(px(150.))
        .px(px(18.))
        .py(px(14.))
        .flex()
        .flex_col()
        .child(div().text_size(px(13.)).text_color(t.ink2).child(f.label.clone()))
        .child(
            div()
                .mt(px(2.))
                .text_size(px(21.))
                .font_weight(FontWeight::SEMIBOLD)
                .font_features(chart::tabular_numbers())
                .child(f.value.clone()),
        )
        .child(div().text_size(px(12.5)).text_color(t.ink3).child(f.detail.clone()))
}

/// A tinted message box under the hero sentence.
fn notice(t: &Theme, id: &'static str, color: Hsla, text: String) -> Div {
    div()
        .debug_selector(move || id.into())
        .mt(px(12.))
        .max_w(px(560.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(t.soft(color))
        .text_color(t.ink)
        .text_size(px(14.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
        .child(div().flex_1().min_w(px(200.)).child(text))
}

fn ghost(t: &Theme, id: &'static str, label: String, on_click: ui::ClickHandler) -> impl IntoElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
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

/// Segmented control like `ui::segmented`, but wrapping and with a test selector `{id}-{i}` on
/// every segment.
fn segmented(t: &Theme, id: &'static str, selected: usize, items: Vec<(String, ui::ClickHandler)>) -> Div {
    let mut row = div().flex().flex_wrap().p(px(3.)).gap(px(2.)).rounded(px(12.)).bg(t.control_bg());
    for (i, (label, on_click)) in items.into_iter().enumerate() {
        let active = i == selected;
        row = row.child(
            div()
                .id(ElementId::NamedInteger(id.into(), i as u64))
                .debug_selector(move || format!("{id}-{i}"))
                .px(px(14.))
                .py(px(7.))
                .rounded(px(9.))
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .text_color(if active { t.ink } else { t.ink2 })
                .when(active, |d| d.bg(t.card).shadow_xs())
                .when(!active, |d| d.hover(|s| s.text_color(t.ink)))
                .on_click(move |e, w, cx| on_click(e, w, cx))
                .child(label),
        );
    }
    row
}

fn legend_item(swatch: Div, label: String) -> Div {
    div().flex().items_center().gap(px(6.)).child(swatch).child(label)
}

fn chart_card(app: &RestgeldApp, data: &Rc<ChartData>, height: f32, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let lang = app.language;

    let mut views =
        vec![(t!("overview.view.all").into_owned(), on(cx, |this, cx| this.set_overview_account(None, cx)))];
    for a in &app.ledger.accounts {
        let id = a.id;
        views.push((a.name.clone(), on(cx, move |this, cx| this.set_overview_account(Some(id), cx))));
    }
    let view_index = selected(app).map_or(0, |(i, _)| i + 1);
    let ranges = PAST_RANGES
        .iter()
        .map(|&n| (t!("overview.range", n = n).into_owned(), on(cx, move |this, cx| this.set_past_months(n, cx))))
        .collect();
    let range_index = PAST_RANGES.iter().position(|&n| n == app.settings.forecast.past_months).unwrap_or(1);

    let swatch = |color: Hsla, h: f32| div().w(px(18.)).h(px(h)).rounded(px(2.)).bg(color);
    let legend = div()
        .flex()
        .flex_wrap()
        .gap_x(px(18.))
        .gap_y(px(4.))
        .text_size(px(13.))
        .text_color(t.ink2)
        .child(legend_item(swatch(t.past, 3.), t!("overview.legend.past").into_owned()))
        .child(legend_item(swatch(t.accent, 3.), t!("overview.legend.expected").into_owned()))
        .child(legend_item(swatch(t.accent.opacity(0.16), 10.), t!("overview.legend.band").into_owned()))
        .when(data.buffer.is_some(), |d| {
            d.child(
                legend_item(swatch(t.neg, 2.), t!("overview.legend.buffer").into_owned())
                    .debug_selector(|| "ov-legend-buffer".into()),
            )
        });

    let style = ChartStyle {
        theme: t,
        lang,
        today: t!("overview.chart.today").into_owned(),
        lowest: data.lowest.map(|(_, m)| {
            t!("overview.chart.lowest", amount = format::money_whole(m, data.currency, lang)).into_owned()
        }),
    };
    let hover = app.overview.hover;
    let layer = {
        let (data, probe) = (data.clone(), app.overview.probe.clone());
        div().absolute().top_0().left_0().size_full().with_animation(
            ElementId::NamedInteger("ov-chart-draw".into(), app.overview.chart_generation),
            Animation::new(motion::CHART),
            move |layer, progress| {
                let (data, style, probe) = (data.clone(), style.clone(), probe.clone());
                layer.child(
                    canvas(
                        move |bounds, _, _| {
                            probe.bounds.set(Some(bounds));
                            probe
                        },
                        move |bounds, probe, window, cx| {
                            probe.progress.set(progress);
                            chart::paint(&data, &style, bounds, progress, hover, window, cx);
                        },
                    )
                    .size_full(),
                )
            },
        )
    };
    let tip = tooltip_box(&t, data, hover, app.overview.probe.bounds.get(), lang);
    let (start, end) = (data.start, data.end);
    let area = div()
        .id("ov-chart")
        .debug_selector(|| "ov-chart".into())
        .relative()
        .w_full()
        .h(px(height))
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
            let Some(b) = this.overview.probe.bounds.get() else { return };
            let scale = Scale::frame(start, end, f32::from(b.size.width), f32::from(b.size.height));
            this.hover_chart(Some(scale.date_at(f32::from(ev.position.x - b.origin.x))), cx);
        }))
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            if !*hovered {
                this.hover_chart(None, cx);
            }
        }))
        .child(layer)
        .children(tip);

    ui::card(&t)
        .mt(px(22.))
        .px(px(22.))
        .pt(px(20.))
        .pb(px(14.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(segmented(&t, "ov-view", view_index, views))
                .child(segmented(&t, "ov-past", range_index, ranges)),
        )
        .child(legend)
        .child(area)
}

/// The tooltip beside the hover guide, on the side with more room so it stays inside the chart.
/// Positioned from the chart size of the last paint (a hover always follows a paint).
fn tooltip_box(
    t: &Theme,
    data: &ChartData,
    hover: Option<NaiveDate>,
    bounds: Option<Bounds<Pixels>>,
    lang: Language,
) -> Option<impl IntoElement> {
    let (day, bounds) = (hover?, bounds?);
    let mut lines = tooltip(data, day, lang)?.into_iter();
    let title = lines.next()?;
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let scale = Scale::fit(data, w, h);
    let value = match data.value_on(day)? {
        DayValue::Past(m) => m,
        DayValue::Future(v) => v[Scenario::Expected.index()],
    };
    let x = scale.x(day);
    let top = (scale.y(value) - 36.0).clamp(4.0, (h - 84.0).max(4.0));
    let tip = div()
        .id("ov-tooltip")
        .debug_selector(|| "ov-tooltip".into())
        .absolute()
        .top(px(top))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(10.))
        .bg(t.ink)
        .text_color(t.paper)
        .text_size(px(13.))
        .whitespace_nowrap()
        .font_features(chart::tabular_numbers())
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .children(lines.map(|l| div().child(l)));
    Some(if x > w / 2.0 { tip.right(px(w - x + 12.0)) } else { tip.left(px(x + 12.0)) })
}

fn lower_row(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> Div {
    let t = app.theme;
    let rows = upcoming(app);
    let empty = rows.is_empty();
    // Explicit minimum widths: GPUI measures a text's min-content as its unwrapped width, which
    // would keep both cards from sharing a line.
    let next = ui::card(&t)
        .debug_selector(|| "ov-next".into())
        .flex_grow(1.4)
        .flex_basis(px(420.))
        .min_w(px(300.))
        .px(px(20.))
        .py(px(18.))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .mb(px(6.))
                .child(t!("overview.next.title").into_owned()),
        )
        .children(rows.into_iter().enumerate().map(|(i, r)| upcoming_el(&t, i, r)))
        .when(empty, |d| d.child(div().py(px(9.)).text_color(t.ink2).child(t!("overview.next.empty").into_owned())));
    let hint = review_hint(app).map(|text| {
        ui::card(&t)
            .debug_selector(|| "ov-hint".into())
            .flex_grow(1.)
            .flex_basis(px(260.))
            .min_w(px(240.))
            .px(px(20.))
            .py(px(18.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("overview.hint.title").into_owned()),
            )
            .child(div().text_color(t.ink2).child(text))
            .child(ui::button(
                &t,
                "ov-hint-go",
                t!("overview.hint.button").into_owned(),
                on(cx, |this, cx| this.select(Tab::Detected, cx)),
            ))
    });
    div().flex().flex_wrap().items_start().gap(px(18.)).mt(px(18.)).child(next).children(hint)
}

fn upcoming_el(t: &Theme, i: usize, r: UpcomingRow) -> Div {
    let (color, weight) = match r.tone {
        Tone::In => (t.pos, FontWeight::SEMIBOLD),
        Tone::Out => (t.ink, FontWeight::SEMIBOLD),
        Tone::Neutral => (t.ink3, FontWeight::MEDIUM),
    };
    div()
        .debug_selector(move || format!("ov-row-{i}"))
        .flex()
        .items_center()
        .gap(px(12.))
        .py(px(9.))
        .when(i > 0, |d| d.border_t_1().border_color(t.line))
        .child(
            div()
                .w(px(62.))
                .flex_none()
                .text_size(px(13.))
                .text_color(t.ink3)
                .font_features(chart::tabular_numbers())
                .child(r.date),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(r.name)
                        .children(r.tag.map(|tag| ui::tag(t, tag, None))),
                )
                .child(div().text_size(px(12.5)).text_color(t.ink3).child(r.note)),
        )
        .child(
            div()
                .flex_none()
                .font_weight(weight)
                .font_features(chart::tabular_numbers())
                .text_color(color)
                .child(r.amount),
        )
}
