//! The side panel "New entry" / "Edit entry" (planned-entries: Entry kinds, Entry
//! validation, Entry panel).

use chrono::NaiveDate;
use gpui::{
    Animation, AnimationExt as _, App, Context, Entity, FocusHandle, FontWeight, IntoElement, KeyDownEvent,
    SharedString, Subscription, Window, anchored, deferred, div, ease_out_quint, point, prelude::*, px,
};
use restgeld_core::{
    AccountId, AccountKind, Currency, Money,
    forecast::{Cadence, EntryError, PlannedEntry, PlannedId, PlannedKind, PlannedStatus},
};
use rust_i18n::t;

use super::widgets::{self, handler};
use crate::{
    app::{FocusTarget, RestgeldApp},
    i18n::Language,
    motion,
    screens::accounts::{parse_amount, parse_date},
    scrollbar::{ScrollArea, scrollbar},
    text_input::{TextInput, TextInputEvent},
    ui,
};

/// The three entry kinds of the segmented control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormKind {
    Once,
    Recurring,
    Range,
}

impl FormKind {
    pub const ALL: [FormKind; 3] = [FormKind::Once, FormKind::Recurring, FormKind::Range];

    pub fn label(self) -> String {
        match self {
            FormKind::Once => t!("planned.kind.once"),
            FormKind::Recurring => t!("planned.kind.recurring"),
            FormKind::Range => t!("planned.kind.range"),
        }
        .to_string()
    }

    pub fn of(kind: &PlannedKind) -> Self {
        match kind {
            PlannedKind::Once { .. } => FormKind::Once,
            PlannedKind::Recurring { .. } => FormKind::Recurring,
            PlannedKind::Range { .. } => FormKind::Range,
        }
    }
}

/// Where a validation message is shown, in the panel's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    Name,
    Account,
    /// "Amount in €" (one-off, recurring).
    Amount,
    /// "Date" (one-off) or "First date" (recurring).
    Date,
    /// "End" (recurring).
    End,
    /// "Amount between" (range).
    RangeAmount,
    /// "Expected between" (range).
    RangeDate,
}

/// The text fields of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Name,
    Note,
    Amount,
    Date,
    End,
    Min,
    Max,
    From,
    To,
}

impl Input {
    fn field(self) -> Option<Field> {
        Some(match self {
            Input::Name => Field::Name,
            Input::Note => return None,
            Input::Amount => Field::Amount,
            Input::Date => Field::Date,
            Input::End => Field::End,
            Input::Min | Input::Max => Field::RangeAmount,
            Input::From | Input::To => Field::RangeDate,
        })
    }
}

/// State of the open side panel.
pub struct EntryForm {
    /// The entry being edited; `None` for a new one.
    pub editing: Option<PlannedEntry>,
    pub kind: FormKind,
    pub income: bool,
    pub account: Option<AccountId>,
    pub cadence: Cadence,
    /// The app's currency when the panel opened: amounts are read with its decimals.
    pub currency: Currency,
    pub name: Entity<TextInput>,
    pub note: Entity<TextInput>,
    pub amount: Entity<TextInput>,
    pub date: Entity<TextInput>,
    pub end: Entity<TextInput>,
    pub min: Entity<TextInput>,
    pub max: Entity<TextInput>,
    pub from: Entity<TextInput>,
    pub to: Entity<TextInput>,
    /// Messages of the last save attempt, at most one per field.
    pub errors: Vec<(Field, SharedString)>,
    pub(crate) focus: FocusHandle,
    /// Scroll position of the panel.
    pub(crate) scroll: ScrollArea,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for EntryForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryForm")
            .field("editing", &self.editing.as_ref().map(|e| e.id))
            .field("kind", &self.kind)
            .field("income", &self.income)
            .field("account", &self.account)
            .field("errors", &self.errors)
            .finish_non_exhaustive()
    }
}

fn error_text(e: EntryError) -> SharedString {
    match e {
        EntryError::EmptyName => t!("planned.error.name"),
        EntryError::ZeroAmount => t!("planned.error.amount"),
        EntryError::RangeSwapped => t!("planned.error.swapped"),
        EntryError::RangeMixedSigns => t!("planned.error.mixed"),
        EntryError::EndBeforeStart => t!("planned.error.end_before_start"),
    }
    .to_string()
    .into()
}

impl EntryForm {
    fn new(
        editing: Option<PlannedEntry>,
        default_account: Option<AccountId>,
        lang: Language,
        currency: Currency,
        window: &mut Window,
        cx: &mut Context<RestgeldApp>,
    ) -> Self {
        let date_ph = t!("planned.field.date.placeholder").to_string();
        let mut make = |which: Input, name: &'static str, placeholder: String, text: String| {
            let input = cx.new(|cx| {
                let mut i = TextInput::plain(placeholder, name, cx);
                i.set_text(text, cx);
                i
            });
            let sub = cx.subscribe_in(&input, window, move |this, _, ev, window, cx| {
                this.on_planned_input(which, ev, window, cx);
            });
            (input, sub)
        };
        let e = editing.as_ref();
        let amount_text = |m: Money| widgets::amount_input_text(m, currency, lang);
        let (amount, date, end, cadence) = match e.map(|e| e.kind) {
            Some(PlannedKind::Once { amount, date }) => {
                (amount_text(amount), widgets::date_input_text(date), None, None)
            }
            Some(PlannedKind::Recurring { amount, cadence, first, end }) => {
                (amount_text(amount), widgets::date_input_text(first), end, Some(cadence))
            }
            _ => (String::new(), String::new(), None, None),
        };
        let (min, max, from, to) = match e.map(|e| e.kind) {
            Some(PlannedKind::Range { min, max, from, to }) => {
                (amount_text(min), amount_text(max), widgets::date_input_text(from), widgets::date_input_text(to))
            }
            _ => Default::default(),
        };
        let (name, s1) = make(
            Input::Name,
            "planned-name",
            t!("planned.field.name.placeholder").to_string(),
            e.map_or_default(|e| e.name.clone()),
        );
        let (note, s2) = make(Input::Note, "planned-note", String::new(), e.map_or_default(|e| e.note.clone()));
        let (amount, s3) = make(Input::Amount, "planned-amount", "0".into(), amount);
        let (date, s4) = make(Input::Date, "planned-date", date_ph.clone(), date);
        let (end, s5) = make(Input::End, "planned-end", date_ph.clone(), end.map_or_default(widgets::date_input_text));
        let (min, s6) = make(Input::Min, "planned-min", t!("planned.field.from").to_string(), min);
        let (max, s7) = make(Input::Max, "planned-max", t!("planned.field.to").to_string(), max);
        let (from, s8) = make(Input::From, "planned-from", date_ph.clone(), from);
        let (to, s9) = make(Input::To, "planned-to", date_ph, to);
        Self {
            kind: e.map_or(FormKind::Once, |e| FormKind::of(&e.kind)),
            income: e.is_some_and(PlannedEntry::is_income),
            account: e.map(|e| e.account).or(default_account),
            cadence: cadence.unwrap_or(Cadence::Monthly),
            currency,
            editing,
            name,
            note,
            amount,
            date,
            end,
            min,
            max,
            from,
            to,
            errors: Vec::new(),
            focus: cx.focus_handle(),
            scroll: ScrollArea::default(),
            _subscriptions: vec![s1, s2, s3, s4, s5, s6, s7, s8, s9],
        }
    }

    pub fn input(&self, which: Input) -> &Entity<TextInput> {
        match which {
            Input::Name => &self.name,
            Input::Note => &self.note,
            Input::Amount => &self.amount,
            Input::Date => &self.date,
            Input::End => &self.end,
            Input::Min => &self.min,
            Input::Max => &self.max,
            Input::From => &self.from,
            Input::To => &self.to,
        }
    }

    /// Text fields in Tab order for the current kind.
    pub fn visible_inputs(&self) -> Vec<Input> {
        let mut v = vec![Input::Name];
        v.extend_from_slice(match self.kind {
            FormKind::Once => &[Input::Amount, Input::Date][..],
            FormKind::Recurring => &[Input::Amount, Input::Date, Input::End],
            FormKind::Range => &[Input::Min, Input::Max, Input::From, Input::To],
        });
        v.push(Input::Note);
        v
    }

    pub fn error(&self, field: Field) -> Option<SharedString> {
        self.errors.iter().find(|(f, _)| *f == field).map(|(_, e)| e.clone())
    }

    fn text(&self, which: Input, cx: &App) -> String {
        self.input(which).read(cx).text().trim().to_owned()
    }

    /// Signed amount of a field; typed signs are ignored, the direction decides.
    fn amount_of(&self, which: Input, cx: &App) -> Option<Money> {
        let m = parse_amount(&self.text(which, cx), self.currency)?.abs();
        Some(if self.income { m } else { -m })
    }

    /// The entry as typed, or every problem at its field (Entry validation).
    pub fn build(&self, today: NaiveDate, cx: &App) -> Result<PlannedEntry, Vec<(Field, SharedString)>> {
        let mut errors: Vec<(Field, SharedString)> = Vec::new();
        let date_error: SharedString = t!("planned.error.date").to_string().into();
        let amount_error: SharedString = t!("planned.error.amount").to_string().into();
        let date = |which: Input, field: Field, errors: &mut Vec<_>| {
            parse_date(&self.text(which, cx)).unwrap_or_else(|| {
                errors.push((field, date_error.clone()));
                today
            })
        };
        let kind = match self.kind {
            FormKind::Once => PlannedKind::Once {
                amount: self.amount_of(Input::Amount, cx).unwrap_or(Money::ZERO),
                date: date(Input::Date, Field::Date, &mut errors),
            },
            FormKind::Recurring => {
                let first = date(Input::Date, Field::Date, &mut errors);
                let end = if self.text(Input::End, cx).is_empty() {
                    None
                } else {
                    Some(date(Input::End, Field::End, &mut errors))
                };
                PlannedKind::Recurring {
                    amount: self.amount_of(Input::Amount, cx).unwrap_or(Money::ZERO),
                    cadence: self.cadence,
                    first,
                    end,
                }
            }
            FormKind::Range => {
                // "from" may be 0 (income 0 to 900 €) but neither bound may be missing.
                let mut bound = |which: Input| {
                    self.amount_of(which, cx).unwrap_or_else(|| {
                        errors.push((Field::RangeAmount, amount_error.clone()));
                        Money::ZERO
                    })
                };
                let (min, max) = (bound(Input::Min), bound(Input::Max));
                PlannedKind::Range {
                    min,
                    max,
                    from: date(Input::From, Field::RangeDate, &mut errors),
                    to: date(Input::To, Field::RangeDate, &mut errors),
                }
            }
        };
        let account = self.account.unwrap_or_else(|| {
            errors.push((Field::Account, t!("planned.error.account").to_string().into()));
            AccountId(0)
        });
        let entry = PlannedEntry {
            id: self.editing.as_ref().map_or(PlannedId(0), |e| e.id),
            name: self.text(Input::Name, cx),
            note: self.text(Input::Note, cx),
            account,
            kind,
            status: self.editing.as_ref().map_or(PlannedStatus::Open, |e| e.status),
            matched_tx: self.editing.as_ref().and_then(|e| e.matched_tx),
        };
        let unparsed_dates = errors.iter().any(|(f, _)| matches!(f, Field::Date | Field::End | Field::RangeDate));
        for e in entry.validation_errors() {
            let field = match (e, self.kind) {
                (EntryError::EmptyName, _) => Field::Name,
                (EntryError::ZeroAmount, FormKind::Range)
                | (EntryError::RangeSwapped | EntryError::RangeMixedSigns, _) => Field::RangeAmount,
                (EntryError::ZeroAmount, _) => Field::Amount,
                (EntryError::EndBeforeStart, _) if unparsed_dates => continue,
                (EntryError::EndBeforeStart, FormKind::Range) => Field::RangeDate,
                (EntryError::EndBeforeStart, _) => Field::End,
            };
            errors.push((field, error_text(e)));
        }
        let mut seen = Vec::new();
        errors.retain(|(f, _)| {
            let first = !seen.contains(f);
            seen.push(*f);
            first
        });
        errors.sort_by_key(|(f, _)| *f);
        if errors.is_empty() { Ok(entry) } else { Err(errors) }
    }

    /// The worst case the forecast's "Free to spend" assumes for a range (Entry panel): the
    /// larger expense on the first day, or the smaller income on the last day.
    pub fn worst_case(&self, cx: &App) -> Option<(Money, NaiveDate)> {
        let min = self.amount_of(Input::Min, cx)?;
        let max = self.amount_of(Input::Max, cx)?;
        let from = parse_date(&self.text(Input::From, cx))?;
        let to = parse_date(&self.text(Input::To, cx))?;
        let (small, large) = if min.abs() <= max.abs() { (min, max) } else { (max, min) };
        Some(if self.income { (small, from.max(to)) } else { (large, from.min(to)) })
    }

    /// The hint under the range fields.
    pub fn range_hint(&self, lang: Language, cx: &App) -> String {
        match self.worst_case(cx) {
            Some((amount, date)) => t!(
                "planned.hint.range",
                amount = widgets::signed_amount(amount, self.income, self.currency, lang),
                date = widgets::long_date(date, lang)
            )
            .to_string(),
            None => t!("planned.hint.range_incomplete").to_string(),
        }
    }
}

impl RestgeldApp {
    /// Opens the side panel for a new entry (`None`) or to edit one.
    pub fn open_planned_panel(&mut self, id: Option<PlannedId>, window: &mut Window, cx: &mut Context<Self>) {
        let editing =
            id.and_then(|id| self.analysis.planned.iter().find(|r| r.entry.id == id)).map(|r| r.entry.clone());
        let accounts = &self.ledger.accounts;
        let default_account =
            accounts.iter().find(|a| a.kind == AccountKind::Checking).or_else(|| accounts.first()).map(|a| a.id);
        let form = EntryForm::new(editing, default_account, self.language, self.currency(), window, cx);
        let name_focus = form.name.read(cx).focus_handle_ref().clone();
        window.focus(&name_focus, cx);
        self.planned.panel = Some(form);
        self.planned.confirm_delete = None;
        cx.notify();
    }

    pub fn close_planned_panel(&mut self, cx: &mut Context<Self>) {
        if self.planned.panel.take().is_some() {
            self.focus_request = Some(FocusTarget::Root);
            cx.notify();
        }
    }

    /// Validates and stores the panel's entry; on errors the panel stays open and shows them.
    pub fn save_planned_entry(&mut self, cx: &mut Context<Self>) {
        let today = self.today();
        let Some(form) = self.planned.panel.as_mut() else { return };
        let entry = match form.build(today, cx) {
            Ok(entry) => entry,
            Err(errors) => {
                form.errors = errors;
                cx.notify();
                return;
            }
        };
        let editing = form.editing.is_some();
        let saved = self.store.as_ref().map(|store| {
            if editing { store.update_planned(&entry) } else { store.insert_planned(&entry, today).map(|_| ()) }
        });
        if let Some(Err(e)) = saved {
            // The panel stays open with what was typed; the notice says why.
            self.report_store_error("cannot save planned entry", &e);
            cx.notify();
            return;
        }
        self.planned.panel = None;
        self.focus_request = Some(FocusTarget::Root);
        self.after_data_change();
        cx.notify();
    }

    pub fn set_planned_form(&mut self, change: impl FnOnce(&mut EntryForm), cx: &mut Context<Self>) {
        if let Some(form) = self.planned.panel.as_mut() {
            change(form);
            cx.notify();
        }
    }

    fn on_planned_input(&mut self, which: Input, ev: &TextInputEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.planned.panel.as_mut() else { return };
        match ev {
            TextInputEvent::Changed => {
                if let Some(field) = which.field() {
                    form.errors.retain(|(f, _)| *f != field);
                }
                cx.notify();
            }
            TextInputEvent::Submit => self.save_planned_entry(cx),
        }
    }
}

/// The panel over the whole window: dimmed backdrop and the sheet sliding in from the right.
pub(super) fn panel(
    app: &RestgeldApp,
    form: &EntryForm,
    window: &mut Window,
    cx: &mut Context<RestgeldApp>,
) -> impl IntoElement {
    let t = app.theme;
    let lang = app.language;
    let viewport = window.viewport_size();
    let width = viewport.width.min(px(440.));
    let set = |f: fn(&mut EntryForm)| handler(cx, move |this, _, cx| this.set_planned_form(f, cx));

    let kinds = FormKind::ALL
        .iter()
        .map(|&k| {
            let label: SharedString = k.label().into();
            (label, handler(cx, move |this, _, cx| this.set_planned_form(|f| (f.kind, f.errors) = (k, vec![]), cx)))
        })
        .collect();
    let kind_idx = FormKind::ALL.iter().position(|k| *k == form.kind).unwrap_or(0);
    let directions = vec![
        (t!("planned.dir.expense").to_string().into(), set(|f| f.income = false)),
        (t!("planned.dir.income").to_string().into(), set(|f| f.income = true)),
    ];
    let accounts: Vec<_> = app
        .ledger
        .accounts
        .iter()
        .map(|a| {
            let id = a.id;
            let label: SharedString = a.name.clone().into();
            (label, handler(cx, move |this, _, cx| this.set_planned_form(|f| f.account = Some(id), cx)))
        })
        .collect();
    let account_idx = app.ledger.accounts.iter().position(|a| Some(a.id) == form.account).unwrap_or(usize::MAX);

    let amount_label = t!("planned.field.amount", currency = form.currency.symbol());
    let specific = match form.kind {
        FormKind::Once => div().flex().flex_col().gap(px(16.)).child(widgets::two(
            widgets::field(&t, amount_label.clone(), form.amount.clone(), form.error(Field::Amount)),
            widgets::field(&t, t!("planned.field.date"), form.date.clone(), form.error(Field::Date)),
        )),
        FormKind::Recurring => {
            let cadences = [Cadence::Weekly, Cadence::Monthly, Cadence::Quarterly, Cadence::Yearly];
            let idx = cadences.iter().position(|c| *c == form.cadence).unwrap_or(1);
            let segments = cadences
                .iter()
                .map(|&c| {
                    let label: SharedString = super::cards::cadence_label(c).into();
                    (label, handler(cx, move |this, _, cx| this.set_planned_form(|f| f.cadence = c, cx)))
                })
                .collect();
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(widgets::field(&t, amount_label, form.amount.clone(), form.error(Field::Amount)))
                .child(widgets::field(
                    &t,
                    t!("planned.field.cadence"),
                    widgets::choice(&t, "planned-cadence", idx, segments, true),
                    None,
                ))
                .child(widgets::two(
                    widgets::field(&t, t!("planned.field.first"), form.date.clone(), form.error(Field::Date)),
                    widgets::field(&t, t!("planned.field.end"), form.end.clone(), form.error(Field::End)),
                ))
        }
        FormKind::Range => div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(widgets::field(
                &t,
                t!("planned.field.range_amount", currency = form.currency.symbol()),
                widgets::two(form.min.clone(), form.max.clone()),
                form.error(Field::RangeAmount),
            ))
            .child(widgets::field(
                &t,
                t!("planned.field.range_date"),
                widgets::two(form.from.clone(), form.to.clone()),
                form.error(Field::RangeDate),
            ))
            .child(
                div()
                    .id("planned-range-hint")
                    .debug_selector(|| "planned-range-hint".into())
                    .text_size(px(13.))
                    .text_color(t.ink2)
                    .child(form.range_hint(lang, cx)),
            ),
    };

    let title = if form.editing.is_some() { t!("planned.edit_title") } else { t!("planned.new") };
    let content = div()
        .id("planned-panel")
        .debug_selector(|| "planned-panel".into())
        .track_focus(&form.focus)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "escape" {
                this.close_planned_panel(cx);
                cx.stop_propagation();
            }
        }))
        .size_full()
        .px(px(if width < px(400.) { 20. } else { 30. }))
        .py(px(30.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .child(widgets::choice(&t, "planned-kind", kind_idx, kinds, true))
        .child(widgets::field(&t, t!("planned.field.name"), form.name.clone(), form.error(Field::Name)))
        .child(widgets::field(
            &t,
            t!("planned.field.direction"),
            widgets::choice(&t, "planned-dir", usize::from(form.income), directions, true),
            None,
        ))
        .when(app.ledger.accounts.len() > 1 || form.account.is_none(), |d| {
            d.child(widgets::field(
                &t,
                t!("planned.field.account"),
                widgets::choice(&t, "planned-account", account_idx, accounts, true),
                form.error(Field::Account),
            ))
        })
        .child(specific)
        .child(widgets::field(&t, t!("planned.field.note"), form.note.clone(), None))
        .child(div().flex_1().min_h(px(8.)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(10.))
                .child(ui::button(
                    &t,
                    "planned-save",
                    t!("planned.save").to_string(),
                    handler(cx, |this, _, cx| this.save_planned_entry(cx)),
                ))
                .child(widgets::ghost_button(
                    &t,
                    "planned-cancel",
                    t!("planned.cancel"),
                    handler(cx, |this, _, cx| this.close_planned_panel(cx)),
                )),
        );
    let sheet = div()
        .absolute()
        .top_0()
        .right_0()
        .h(viewport.height)
        .w(width)
        // Clicks on the sheet must not reach the backdrop below (which closes it).
        .occlude()
        .bg(t.card)
        .shadow_2xl()
        .child(form.scroll.track(content))
        .child(scrollbar(&t, &form.scroll, "planned-panel", 0.))
        .with_animation(
            "planned-panel-in",
            Animation::new(motion::MOVE).with_easing(ease_out_quint()),
            move |el, d| el.right(-width * (1. - d)),
        );

    let backdrop = div()
        .id("planned-backdrop")
        .debug_selector(|| "planned-backdrop".into())
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(gpui::black().opacity(0.32))
        .on_click(cx.listener(|this, _, _, cx| this.close_planned_panel(cx)))
        .with_animation("planned-backdrop-in", Animation::new(motion::FAST), Styled::opacity);

    deferred(
        anchored().position(point(px(0.), px(0.))).child(
            div()
                .id("planned-overlay")
                .relative()
                .w(viewport.width)
                .h(viewport.height)
                .occlude()
                .child(backdrop)
                .child(sheet),
        ),
    )
    .with_priority(1)
}
