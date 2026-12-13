//! "Edit" and "Merge with…" (detection-review: Edit series, Merge groups): modal
//! dialogs over the whole window, drawn on top with `deferred` so the screen needs no change in the
//! app root.

use chrono::Weekday;
use gpui::{
    AnyElement, Context, Div, FontWeight, KeyDownEvent, SharedString, Window, anchored, deferred, div, point,
    prelude::*, px,
};
use restgeld_core::detect::{Cadence, UserDecision};
use rust_i18n::t;

use super::{
    EditForm, MergeForm,
    actions::merge_candidates,
    card::{
        Choice, amount_text, cadence_label, card_id, choice_row, ghost_button, handler, rhythm_text, weekday_short,
    },
};
use crate::{analysis::Section, app::RestgeldApp, scrollbar::scrollbar, theme::Theme, ui};

const WEEKDAYS: [Weekday; 7] =
    [Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri, Weekday::Sat, Weekday::Sun];

fn label(t: &Theme, text: String) -> Div {
    div().mt(px(6.)).text_size(px(13.)).text_color(t.ink2).child(text)
}

fn title(text: String) -> Div {
    div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(text)
}

fn error_line(t: &Theme, error: Option<&SharedString>) -> Div {
    div().min_h(px(18.)).text_size(px(13.)).text_color(t.neg).children(error.cloned())
}

/// The open dialog, if any, over a dimmed window.
pub(super) fn render(app: &RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> Option<AnyElement> {
    let viewport = window.viewport_size();
    let body = match (&app.review.edit, &app.review.merge) {
        (Some(f), _) => edit(app, f, cx),
        (None, Some(f)) => merge(app, f, cx),
        (None, None) => return None,
    };
    if app.review.focus_dialog.take() {
        let input = app
            .review
            .edit
            .as_ref()
            .map(|f| f.name.clone())
            .or_else(|| app.review.merge.as_ref().map(|f| f.name.clone()));
        if let Some(input) = input {
            let handle = input.read(cx).focus_handle_ref().clone();
            window.focus(&handle, cx);
        }
    }
    let scroll = match (&app.review.edit, &app.review.merge) {
        (Some(f), _) => &f.scroll,
        (None, Some(f)) => &f.scroll,
        (None, None) => return None,
    };
    let content = div()
        .id("review-dialog-card")
        .max_h(viewport.height - px(32.))
        .p(px(28.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(body);
    let card = ui::card(&app.theme).relative().w_full().max_w(px(580.)).child(scroll.track(content)).child(scrollbar(
        &app.theme,
        scroll,
        "review-dialog",
        ui::CARD_RADIUS,
    ));
    Some(
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("review-dialog")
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
                            this.close_review_dialog(cx);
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

fn edit(app: &RestgeldApp, f: &EditForm, cx: &mut Context<RestgeldApp>) -> AnyElement {
    let t = app.theme;
    let Some(view) = app.analysis.series_by_key(&f.key) else { return div().into_any_element() };
    // A group is a sum per week or per month; other rhythms would not fit its amounts.
    let group = view.is_group();
    let cadences = Cadence::ALL
        .iter()
        .enumerate()
        .filter(|(_, c)| !group || matches!(c, Cadence::Weekly | Cadence::Monthly))
        .map(|(i, &c)| Choice {
            selector: format!("edit-cadence-{i}"),
            label: cadence_label(c),
            active: f.cadence == c,
            on_click: Some(handler(cx, move |this, _, cx| this.set_edit_cadence(c, cx))),
        })
        .collect();
    let anchor = if f.cadence.days().is_some() {
        let days = WEEKDAYS
            .iter()
            .enumerate()
            .map(|(i, &w)| Choice {
                selector: format!("edit-weekday-{i}"),
                label: weekday_short(w),
                active: f.weekday == w,
                on_click: Some(handler(cx, move |this, _, cx| this.set_edit_weekday(w, cx))),
            })
            .collect();
        div().child(label(&t, t!("review.edit.weekday").to_string())).child(div().flex().child(choice_row(&t, days)))
    } else {
        let end = Choice {
            selector: "edit-eom".into(),
            label: t!("review.edit.end_of_month").to_string(),
            active: f.end_of_month,
            on_click: Some(handler(cx, |this, _, cx| this.toggle_edit_end_of_month(cx))),
        };
        div().child(label(&t, t!("review.edit.day").to_string())).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(96.)).when(f.end_of_month, |d| d.opacity(0.4)).child(f.day.clone()))
                .child(choice_row(&t, vec![end])),
        )
    };
    let amount = f.amount.as_ref().map(|input| {
        let detected = match view.detected.kind {
            restgeld_core::detect::SeriesKind::Fixed { amount } => amount,
            restgeld_core::detect::SeriesKind::Group { .. } => view.amount,
        };
        div()
            .child(label(&t, t!("review.edit.amount").to_string()))
            .child(div().max_w(px(220.)).child(input.clone()))
            .child(
                div().mt(px(4.)).text_size(px(12.5)).text_color(t.ink3).child(
                    t!("review.edit.amount_hint", amount = amount_text(detected, false, app.currency(), app.language))
                        .to_string(),
                ),
            )
    });
    let undecided = view.decision.decision == UserDecision::None && view.section == Section::Review;
    let left = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .when(view.manual, |d| {
            let key = f.key.clone();
            d.child(ui::danger_button(
                &t,
                "edit-delete-own".into(),
                t!("tx.recurring.delete").to_string(),
                handler(cx, move |this, _, cx| {
                    this.close_review_dialog(cx);
                    this.delete_user_series(&key, cx);
                }),
            ))
        })
        .when(!view.manual && view.section != Section::Rejected, |d| {
            d.child(ui::danger_button(
                &t,
                "edit-reject".into(),
                t!("review.edit.reject").to_string(),
                handler(cx, |this, _, cx| this.reject_from_edit(cx)),
            ))
        })
        .when(view.decision.is_edited(), |d| {
            d.child(ghost_button(
                &t,
                "edit-reset".into(),
                t!("review.edit.reset").to_string(),
                Some(handler(cx, |this, _, cx| this.reset_series_edit(cx))),
            ))
        });
    let right = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(ghost_button(
            &t,
            "edit-cancel".into(),
            t!("review.cancel").to_string(),
            Some(handler(cx, |this, _, cx| this.close_review_dialog(cx))),
        ))
        .child(ui::button(
            &t,
            "edit-save",
            t!("review.edit.save").to_string(),
            handler(cx, |this, _, cx| this.save_series_edit(cx)),
        ));
    div()
        .id("edit-dialog")
        .debug_selector(|| "edit-dialog".into())
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(title(t!("review.edit.title").to_string()))
        .child(div().text_color(t.ink2).truncate().child(view.name.clone()))
        .child(label(&t, t!("review.edit.name").to_string()))
        .child(f.name.clone())
        .child(label(&t, t!("review.edit.cadence").to_string()))
        .child(div().flex().child(choice_row(&t, cadences)))
        .child(anchor)
        .children(amount)
        .when(undecided, |d| {
            d.child(
                div()
                    .mt(px(6.))
                    .text_size(px(13.))
                    .text_color(t.ink2)
                    .child(t!("review.edit.confirm_hint").to_string()),
            )
        })
        .child(error_line(&t, f.error.as_ref()))
        .child(div().flex().flex_wrap().justify_between().items_center().gap(px(12.)).child(left).child(right))
        .into_any_element()
}

fn merge(app: &RestgeldApp, f: &MergeForm, cx: &mut Context<RestgeldApp>) -> AnyElement {
    let t = app.theme;
    let lang = app.language;
    let Some(view) = app.analysis.series_by_key(&f.key) else { return div().into_any_element() };
    let candidates = merge_candidates(&app.analysis.series, &f.key);
    // The right padding keeps the rows' borders clear of the scroll indicator.
    let mut list = div()
        .id("merge-list")
        .debug_selector(|| "merge-list".into())
        .flex()
        .flex_col()
        .gap(px(6.))
        .max_h(px(320.))
        .pr(px(14.));
    if candidates.is_empty() {
        list = list.child(div().text_color(t.ink2).child(t!("review.merge.none").to_string()));
    }
    for s in candidates {
        let id = card_id(s.key());
        let active = f.target.as_ref() == Some(s.key());
        let key = s.key().clone();
        let choose = handler(cx, move |this, _, cx| this.choose_merge_target(&key, cx));
        let eff = s.effective();
        let sel = format!("merge-target-{id}");
        list = list.child(
            div()
                .id(SharedString::from(sel.clone()))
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
                .cursor_pointer()
                .on_click(move |e, w, cx| choose(e, w, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(s.name.clone()))
                        .child(div().text_size(px(13.)).text_color(t.ink2).truncate().child(rhythm_text(
                            eff.cadence,
                            eff.anchor,
                            s.is_group(),
                            s.detected.last_date,
                            lang,
                        ))),
                )
                .child(div().flex_none().whitespace_nowrap().font_weight(FontWeight::SEMIBOLD).child(amount_text(
                    s.amount,
                    s.is_group(),
                    app.currency(),
                    lang,
                ))),
        );
    }
    div()
        .id("merge-dialog")
        .debug_selector(|| "merge-dialog".into())
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(title(t!("review.merge.title").to_string()))
        .child(div().text_color(t.ink2).child(t!("review.merge.body", name = view.name).to_string()))
        .child(div().relative().mt(px(6.)).child(f.list_scroll.track_nested(list)).child(scrollbar(
            &t,
            &f.list_scroll,
            "merge-list",
            0.,
        )))
        .child(label(&t, t!("review.merge.name").to_string()))
        .child(f.name.clone())
        .child(error_line(&t, f.error.as_ref()))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(ghost_button(
                    &t,
                    "merge-cancel".into(),
                    t!("review.cancel").to_string(),
                    Some(handler(cx, |this, _, cx| this.close_review_dialog(cx))),
                ))
                .child(ui::button(
                    &t,
                    "merge-ok",
                    t!("review.merge.button").to_string(),
                    handler(cx, |this, _, cx| this.confirm_series_merge(cx)),
                )),
        )
        .into_any_element()
}
