//! Match suggestions on top of "Planned" (planned-entries: Match suggestion, Match decision).
//!
//! ✓ marks the entry done with the transaction, ✗ rejects the pair for good. The decision is
//! stored at once; a snapshot of the card flies out (right on ✓, left on ✗) over `motion::FLY`
//! and its gap closes over `motion::COLLAPSE`, within the 250 ms action budget.

use gpui::{
    Animation, AnimationExt as _, Context, Div, FontWeight, IntoElement, SharedString, div, ease_out_quint, prelude::*,
    px, quadratic,
};
use restgeld_core::{
    TransactionId,
    forecast::{PlannedId, PlannedStatus},
};
use rust_i18n::t;

use super::widgets::handler;
use crate::{app::RestgeldApp, format, motion, theme::Theme, ui};

/// How far a card travels sideways while fading out.
const FLY_DISTANCE: f32 = 420.;
/// Upper bound of a suggestion card's height (with its gap); the collapse starts from here.
const COLLAPSE_FROM: f32 = 140.;
/// Space between suggestion cards (as bottom padding, so it collapses with the card).
const GAP: f32 = 12.;
/// Room for card shadows inside the clipped strip.
const SHADOW_ROOM: f32 = 6.;

/// What a suggestion card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestionView {
    pub entry: PlannedId,
    pub tx: TransactionId,
    pub question: String,
    /// Date · counterparty.
    pub detail: String,
    pub amount: String,
}

/// A decided suggestion on its way out.
#[derive(Clone, Debug)]
pub struct Leaving {
    pub view: SuggestionView,
    pub accepted: bool,
    /// Position in the strip when it was decided.
    pub index: usize,
    pub flight: u64,
}

/// Current suggestions with the transaction's date, counterparty and amount.
pub fn suggestion_views(app: &RestgeldApp) -> Vec<SuggestionView> {
    let lang = app.language;
    app.analysis
        .suggestions
        .iter()
        .filter_map(|&(entry, tx)| {
            let e = app.analysis.planned.iter().find(|r| r.entry.id == entry)?;
            let x = app.ledger.transactions.iter().find(|x| x.id == tx)?;
            let who = x.data.counterparty_name.clone().or_else(|| x.data.remittance.clone()).unwrap_or_default();
            Some(SuggestionView {
                entry,
                tx,
                question: t!("planned.suggest.question", name = e.entry.name).to_string(),
                detail: format!("{} · {who}", format::date(x.data.booking_date, lang)),
                amount: format::money(x.data.amount, app.currency(), lang),
            })
        })
        .collect()
}

fn card(t: &Theme, v: &SuggestionView, buttons: Option<(ui::ClickHandler, ui::ClickHandler)>) -> Div {
    let (e, x) = (v.entry.0, v.tx.0);
    ui::card(t)
        .px(px(22.))
        .py(px(16.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(16.))
        .child(
            div()
                .flex_1()
                .min_w(px(200.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(ui::tag(t, t!("planned.suggest.tag").to_string(), Some(t.accent)))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(v.question.clone())),
                )
                .child(div().text_size(px(13.5)).text_color(t.ink2).child(v.detail.clone())),
        )
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(v.amount.clone()))
        .child(match buttons {
            Some((no, yes)) => div()
                .flex_none()
                .flex()
                .gap(px(10.))
                .child(ui::decide_button(t, false, SharedString::from(format!("planned-suggest-no-{e}-{x}")), no))
                .child(ui::decide_button(t, true, SharedString::from(format!("planned-suggest-yes-{e}-{x}")), yes)),
            None => div().flex_none().w(px(110.)).h(px(50.)),
        })
}

/// The strip; empty when there is nothing to decide.
pub(super) fn strip(app: &RestgeldApp, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let mut items: Vec<gpui::AnyElement> = suggestion_views(app)
        .into_iter()
        .map(|v| {
            let (entry, tx) = (v.entry, v.tx);
            let no = handler(cx, move |this, _, cx| this.reject_planned_suggestion(entry, tx, cx));
            let yes = handler(cx, move |this, _, cx| this.confirm_planned_suggestion(entry, tx, cx));
            let sel = format!("planned-suggest-{}-{}", entry.0, tx.0);
            div()
                .id(SharedString::from(sel.clone()))
                .debug_selector(move || sel.clone())
                .pb(px(GAP))
                .child(card(&t, &v, Some((no, yes))))
                .into_any_element()
        })
        .collect();
    let mut leaving: Vec<&Leaving> = app.planned.leaving.iter().collect();
    leaving.sort_by_key(|l| l.index);
    for l in leaving {
        let dir = if l.accepted { 1. } else { -1. };
        let el = div()
            .id(("planned-leaving", l.flight))
            .relative()
            .pb(px(GAP))
            .child(card(&t, &l.view, None))
            .with_animations(
                ("planned-fly", l.flight),
                vec![
                    Animation::new(motion::FLY).with_easing(quadratic),
                    Animation::new(motion::COLLAPSE).with_easing(ease_out_quint()),
                ],
                move |el, phase, d| {
                    if phase == 0 {
                        el.left(px(dir * FLY_DISTANCE * d)).opacity(1. - d)
                    } else {
                        el.left(px(dir * FLY_DISTANCE))
                            .opacity(0.)
                            .overflow_hidden()
                            .max_h(px(COLLAPSE_FROM * (1. - d)))
                            .pb(px(GAP * (1. - d)))
                    }
                },
            );
        items.insert(l.index.min(items.len()), el.into_any_element());
    }
    // Clip sideways so a flying card does not paint over the rail; the small inset keeps the
    // cards' shadows.
    div()
        .id("planned-suggestions")
        .flex()
        .flex_col()
        .mx(px(-SHADOW_ROOM))
        .px(px(SHADOW_ROOM))
        .overflow_x_hidden()
        .children(items)
}

impl RestgeldApp {
    /// ✓: the entry is done and the transaction is its real booking.
    pub fn confirm_planned_suggestion(&mut self, entry: PlannedId, tx: TransactionId, cx: &mut Context<Self>) {
        self.decide_planned_suggestion(entry, tx, true, cx);
    }

    /// ✗: never suggest this transaction for this entry again; the entry stays open.
    pub fn reject_planned_suggestion(&mut self, entry: PlannedId, tx: TransactionId, cx: &mut Context<Self>) {
        self.decide_planned_suggestion(entry, tx, false, cx);
    }

    fn decide_planned_suggestion(&mut self, entry: PlannedId, tx: TransactionId, accept: bool, cx: &mut Context<Self>) {
        let views = suggestion_views(self);
        let Some(index) = views.iter().position(|v| v.entry == entry && v.tx == tx) else { return };
        let stored = self.store.as_ref().map(|store| {
            if accept {
                store.set_planned_status(entry, PlannedStatus::Done, Some(tx))
            } else {
                store.reject_planned_match(entry, tx)
            }
        });
        if let Some(Err(e)) = stored {
            self.report_store_error("cannot store match decision", &e);
            cx.notify();
            return;
        }
        self.planned.flights += 1;
        let flight = self.planned.flights;
        self.planned.leaving.push(Leaving { view: views[index].clone(), accepted: accept, index, flight });
        self.after_data_change();
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::FLY + motion::COLLAPSE).await;
            let _ = this.update(cx, |this, cx| {
                this.planned.leaving.retain(|l| l.flight != flight);
                cx.notify();
            });
        })
        .detach();
    }
}
