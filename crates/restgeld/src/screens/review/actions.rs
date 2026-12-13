//! What the "Detected" screen does to the app: decisions with undo, estimate choice, edit, merge and
//! restore. Every change goes to the store at once and the analysis is recomputed.

use std::time::Duration;

use chrono::{Datelike, Weekday};
use gpui::{AppContext, Context, SharedString, Window};
use restgeld_core::{
    Money,
    detect::{Anchor, Cadence, EstimateChoice, SeriesKey, SeriesKind, Sign, UserDecision},
};
use rust_i18n::t;

use super::{EditForm, Entering, Leaving, MergeForm, Side, Subs, Toast, UNDO_WINDOW, Undo};
use crate::{
    analysis::{Section, SeriesView},
    app::{FocusTarget, RestgeldApp},
    motion,
    screens::{accounts::parse_amount, planned::widgets::amount_input_text},
    scrollbar::ScrollArea,
    text_input::{TextInput, TextInputEvent},
};

/// Other spending a group can be merged with: groups first, then fixed debits, by name.
pub(crate) fn merge_candidates<'a>(series: &'a [SeriesView], key: &SeriesKey) -> Vec<&'a SeriesView> {
    let mut out: Vec<&SeriesView> = series
        .iter()
        .filter(|s| s.key() != key && s.key().sign == Sign::Debit && s.section != Section::Rejected)
        .collect();
    out.sort_by_key(|s| (!s.is_group(), s.name.to_lowercase()));
    out
}

impl RestgeldApp {
    /// Runs `f` after `delay` (fake clock in tests).
    fn review_after(delay: Duration, cx: &mut Context<Self>, f: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, f);
        })
        .detach();
    }

    fn show_review_toast(&mut self, text: String, undo: Option<Undo>, cx: &mut Context<Self>) {
        let serial = self.review.next_serial();
        self.review.toast = Some(Toast { serial, text, undo });
        Self::review_after(UNDO_WINDOW, cx, move |this, cx| {
            if this.review.toast.as_ref().is_some_and(|t| t.serial == serial) {
                this.review.toast = None;
                cx.notify();
            }
        });
        cx.notify();
    }

    /// ✓ confirms, ✗ rejects (detection-review: Accept and reject). The decision is stored at once;
    /// the card flies out to the right (✓) or left (✗) and a toast offers undo for 5 seconds.
    pub fn decide_series(&mut self, key: &SeriesKey, accept: bool, cx: &mut Context<Self>) {
        let Some(view) = self.analysis.series_by_key(key).cloned() else { return };
        let decision = if accept { UserDecision::Confirmed } else { UserDecision::Rejected };
        if view.decision.decision == decision {
            return;
        }
        let index = self.review.drawn_index(&self.analysis.series, view.section, key);
        let previous = view.decision.clone();
        let side = if accept { Side::Right } else { Side::Left };
        let height = self.review.height(key);
        let name = view.name.clone();
        self.update_series_decision(key, |d| d.decision = decision, cx);
        self.review.entering.retain(|e| &e.key != key);
        self.review.leaving.retain(|l| &l.key != key);
        // A certain series confirmed stays where it is: nothing to fly.
        let moved = self.analysis.series_by_key(key).is_none_or(|s| s.section != view.section);
        if moved && !cx.reduce_motion() {
            let serial = self.review.next_serial();
            self.review.leaving.push(Leaving {
                serial,
                key: key.clone(),
                section: view.section,
                index,
                view,
                side,
                started: cx.background_executor().now(),
                height,
            });
            Self::review_after(motion::FLY + motion::COLLAPSE, cx, move |this, cx| {
                this.review.finish_leaving(serial);
                cx.notify();
            });
        }
        let text =
            if accept { t!("review.toast.confirmed", name = name) } else { t!("review.toast.rejected", name = name) };
        self.show_review_toast(text.into_owned(), Some(Undo { key: key.clone(), previous, side, height }), cx);
    }

    /// "Undo": restores the previous decision; the card comes back from the side it left.
    pub fn undo_review(&mut self, cx: &mut Context<Self>) {
        let Some(Toast { undo: Some(undo), .. }) = self.review.toast.take() else {
            cx.notify();
            return;
        };
        let Undo { key, previous, side, height } = undo;
        self.update_series_decision(&key, move |d| *d = previous, cx);
        self.review.leaving.retain(|l| l.key != key);
        self.review.entering.retain(|e| e.key != key);
        if !cx.reduce_motion() {
            let serial = self.review.next_serial();
            self.review.entering.push(Entering { serial, key, side, started: cx.background_executor().now(), height });
            Self::review_after(motion::COLLAPSE + motion::FLY, cx, move |this, cx| {
                this.review.entering.retain(|e| e.serial != serial);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// "Forecast uses" on a group card.
    pub fn set_series_estimate(&mut self, key: &SeriesKey, choice: EstimateChoice, cx: &mut Context<Self>) {
        self.update_series_decision(key, |d| d.estimate = choice, cx);
    }

    /// "Restore": rejected → undecided, ended → active again until a booking newer than
    /// its latest one arrives. The stored date is that latest booking, not today: the bank data
    /// lags behind today, so the next booking may be dated before the day of the restore.
    pub fn restore_series(&mut self, key: &SeriesKey, cx: &mut Context<Self>) {
        let Some((section, latest)) = self.analysis.series_by_key(key).map(|s| (s.section, s.detected.last_date))
        else {
            return;
        };
        match section {
            Section::Rejected => self.update_series_decision(key, |d| d.decision = UserDecision::None, cx),
            Section::Ended => self.update_series_decision(key, |d| d.restored_at = Some(latest), cx),
            Section::Review | Section::Sure => {}
        }
    }

    // ---------------------------------------------------------------- edit dialog

    /// Opens "Edit" with the series' current values.
    pub fn open_series_edit(&mut self, key: &SeriesKey, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.analysis.series_by_key(key).cloned() else { return };
        let eff = view.effective();
        let (lang, currency) = (self.language, self.currency());
        let name = cx.new(|cx| {
            let mut i = TextInput::plain(t!("review.edit.name").to_string(), "edit-name", cx);
            i.set_text(view.name.clone(), cx);
            i
        });
        let day = cx.new(|cx| {
            let mut i = TextInput::plain(t!("review.edit.day").to_string(), "edit-day", cx);
            if let Anchor::Day(d) = eff.anchor {
                i.set_text(d.to_string(), cx);
            }
            i
        });
        let amount = matches!(view.detected.kind, SeriesKind::Fixed { .. }).then(|| {
            cx.new(|cx| {
                let mut i = TextInput::plain(t!("review.edit.amount").to_string(), "edit-amount", cx);
                i.set_text(amount_input_text(view.amount, currency, lang), cx);
                i
            })
        });
        let mut subs = vec![
            cx.subscribe(&name, |this, _, ev: &TextInputEvent, cx| this.on_edit_input(ev, cx)),
            cx.subscribe(&day, |this, _, ev: &TextInputEvent, cx| this.on_edit_input(ev, cx)),
        ];
        if let Some(a) = &amount {
            subs.push(cx.subscribe(a, |this, _, ev: &TextInputEvent, cx| this.on_edit_input(ev, cx)));
        }
        self.review.merge = None;
        self.review.edit = Some(EditForm {
            key: key.clone(),
            name,
            day,
            amount,
            cadence: eff.cadence,
            weekday: match eff.anchor {
                Anchor::Weekday(w) => w,
                // Switching to a weekly rhythm starts from the weekday of the latest booking.
                Anchor::Day(_) | Anchor::EndOfMonth => view.detected.last_date.weekday(),
            },
            end_of_month: eff.anchor == Anchor::EndOfMonth,
            error: None,
            scroll: ScrollArea::default(),
            _subs: Subs(subs),
        });
        self.review.focus_dialog.set(true);
        cx.notify();
    }

    fn on_edit_input(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Submit => self.save_series_edit(cx),
            TextInputEvent::Changed => {
                if let Some(f) = self.review.edit.as_mut().filter(|f| f.error.is_some()) {
                    f.error = None;
                    cx.notify();
                }
            }
        }
    }

    pub fn close_review_dialog(&mut self, cx: &mut Context<Self>) {
        self.review.edit = None;
        self.review.merge = None;
        self.review_dialog_closed();
        cx.notify();
    }

    /// The dialog's fields are gone: give the keyboard back to the window (Ctrl+1..6).
    fn review_dialog_closed(&mut self) {
        self.focus_request = Some(FocusTarget::Root);
    }

    pub fn set_edit_cadence(&mut self, cadence: Cadence, cx: &mut Context<Self>) {
        if let Some(f) = self.review.edit.as_mut() {
            f.cadence = cadence;
            f.error = None;
            cx.notify();
        }
    }

    pub fn set_edit_weekday(&mut self, weekday: Weekday, cx: &mut Context<Self>) {
        if let Some(f) = self.review.edit.as_mut() {
            f.weekday = weekday;
            cx.notify();
        }
    }

    pub fn toggle_edit_end_of_month(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = self.review.edit.as_mut() {
            f.end_of_month = !f.end_of_month;
            f.error = None;
            cx.notify();
        }
    }

    fn edit_error(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(f) = self.review.edit.as_mut() {
            f.error = Some(SharedString::from(t!(key).into_owned()));
            cx.notify();
        }
    }

    /// "Save": edited values override the detected ones (until reset); an undecided series
    /// is confirmed (detection-review: Edit series).
    pub fn save_series_edit(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.review.edit else { return };
        let Some(view) = self.analysis.series_by_key(&form.key).cloned() else {
            self.close_review_dialog(cx);
            return;
        };
        let name = form.name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return self.edit_error("review.edit.error.name", cx);
        }
        let cadence = form.cadence;
        let anchor = if cadence.days().is_some() {
            Anchor::Weekday(form.weekday)
        } else if form.end_of_month {
            Anchor::EndOfMonth
        } else {
            match form.day.read(cx).text().trim().parse::<u32>() {
                Ok(d @ 1..=31) => Anchor::Day(d),
                _ => return self.edit_error("review.edit.error.day", cx),
            }
        };
        let typed = form.amount.as_ref().map_or_default(|a| a.read(cx).text().trim().to_owned());
        let amount = if typed.is_empty() {
            None
        } else {
            match parse_amount(&typed, self.currency()).filter(|m| *m != Money::ZERO) {
                // The sign follows the series: what is typed is the size of the amount.
                Some(m) => Some(if view.key().sign == Sign::Debit { -m.abs() } else { m.abs() }),
                None => return self.edit_error("review.edit.error.amount", cx),
            }
        };
        let key = form.key.clone();
        self.review.edit = None;
        self.review_dialog_closed();
        let detected = view.detected;
        let detected_amount = match detected.kind {
            SeriesKind::Fixed { amount } => Some(amount),
            SeriesKind::Group { .. } => None,
        };
        self.update_series_decision(
            &key,
            move |d| {
                d.user_name = (name != detected.display_name).then_some(name);
                // Detection already applies a stored rhythm, so an unchanged value keeps it.
                d.user_cadence =
                    if cadence == detected.cadence { d.user_cadence.filter(|&c| c == cadence) } else { Some(cadence) };
                d.user_anchor =
                    if anchor == detected.anchor { d.user_anchor.filter(|&a| a == anchor) } else { Some(anchor) };
                d.user_amount = amount.filter(|a| Some(*a) != detected_amount);
                if d.decision == UserDecision::None {
                    d.decision = UserDecision::Confirmed;
                }
            },
            cx,
        );
    }

    /// "Reset to detected": drops every edited value.
    pub fn reset_series_edit(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.review.edit.take() else { return };
        self.review_dialog_closed();
        self.update_series_decision(
            &form.key,
            |d| {
                d.user_name = None;
                d.user_amount = None;
                d.user_cadence = None;
                d.user_anchor = None;
            },
            cx,
        );
    }

    /// "Reject" inside the dialog, also for certain series.
    pub fn reject_from_edit(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.review.edit.take() else { return };
        self.review_dialog_closed();
        self.decide_series(&form.key, false, cx);
    }

    // ---------------------------------------------------------------- merge dialog

    /// Opens "Merge with…" on a group card.
    pub fn open_series_merge(&mut self, key: &SeriesKey, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.analysis.series_by_key(key) else { return };
        let current = view.name.clone();
        let name = cx.new(|cx| {
            let mut i = TextInput::plain(t!("review.merge.name").to_string(), "merge-name", cx);
            i.set_text(current, cx);
            i
        });
        let subs = vec![cx.subscribe(&name, |this, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Submit => this.confirm_series_merge(cx),
            TextInputEvent::Changed => {
                if let Some(f) = this.review.merge.as_mut().filter(|f| f.error.is_some()) {
                    f.error = None;
                    cx.notify();
                }
            }
        })];
        self.review.edit = None;
        self.review.merge = Some(MergeForm {
            key: key.clone(),
            target: None,
            name,
            error: None,
            scroll: ScrollArea::default(),
            list_scroll: ScrollArea::default(),
            _subs: Subs(subs),
        });
        self.review.focus_dialog.set(true);
        cx.notify();
    }

    pub fn choose_merge_target(&mut self, target: &SeriesKey, cx: &mut Context<Self>) {
        if let Some(f) = self.review.merge.as_mut() {
            f.target = Some(target.clone());
            f.error = None;
            cx.notify();
        }
    }

    /// Merges the dialog's series into the chosen one under the chosen name; stored, so it
    /// survives the next import (detection-review: Merge groups).
    pub fn confirm_series_merge(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.review.merge else { return };
        let name = form.name.read(cx).text().trim().to_owned();
        let error = match (&form.target, name.is_empty()) {
            (None, _) => Some("review.merge.error.target"),
            (_, true) => Some("review.edit.error.name"),
            _ => None,
        };
        if let Some(key) = error {
            if let Some(f) = self.review.merge.as_mut() {
                f.error = Some(t!(key).into_owned().into());
            }
            cx.notify();
            return;
        }
        let Some(MergeForm { key, target: Some(target), .. }) = self.review.merge.take() else { return };
        self.review_dialog_closed();
        let merged = self.store.as_mut().map(|store| {
            store.merge_series(&key, &target)?;
            let mut d = store.series_decision(&target)?;
            d.user_name = Some(name);
            store.set_series_decision(&target, &d)
        });
        if let Some(Err(e)) = merged {
            self.report_store_error("cannot merge series", &e);
        }
        self.after_data_change();
        cx.notify();
    }
}
