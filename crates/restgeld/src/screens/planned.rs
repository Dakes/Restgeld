//! "Planned" (planned-entries spec): match suggestions on top, entry cards with the automatic
//! unassigned-spending entry, the collapsed "Done" list, and the side panel to create or edit
//! entries (add-balance-forecast design D6).

mod cards;
mod form;
mod suggest;
pub(crate) mod widgets;

use std::cell::OnceCell;

use gpui::{Context, FontWeight, IntoElement, Window, div, prelude::*, px};
use restgeld_core::forecast::PlannedId;
use rust_i18n::t;

pub use cards::{EntryCard, RangeBar, Status, When, active_records, card_model};
pub use form::{EntryForm, Field, FormKind, Input};
pub use suggest::{Leaving, SuggestionView, suggestion_views};

use crate::{app::RestgeldApp, format, screens::settings::BufferField, ui};

/// Screen state kept on the app.
#[derive(Default)]
pub struct PlannedState {
    /// The open side panel.
    pub panel: Option<EntryForm>,
    /// Decided suggestion cards flying out.
    pub leaving: Vec<Leaving>,
    /// "Done" expanded.
    pub done_open: bool,
    /// Entry whose card asks "Delete …?".
    pub confirm_delete: Option<PlannedId>,
    /// Settings "Forecast": "Advanced" expanded. Lives here because the app has no settings
    /// screen state of its own.
    pub advanced_open: bool,
    /// Settings "Forecast": the buffer field, created on the first render of the section.
    pub(crate) buffer: OnceCell<BufferField>,
    /// Settings "Forecast": the threshold while its slider is dragged (applied on release).
    pub threshold_preview: Option<u8>,
    flights: u64,
}

impl std::fmt::Debug for PlannedState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlannedState")
            .field("panel", &self.panel)
            .field("leaving", &self.leaving.len())
            .field("done_open", &self.done_open)
            .field("confirm_delete", &self.confirm_delete)
            .field("advanced_open", &self.advanced_open)
            .finish_non_exhaustive()
    }
}

pub fn render(app: &RestgeldApp, window: &mut Window, cx: &mut Context<RestgeldApp>) -> impl IntoElement {
    let t = app.theme;
    let free = app.analysis.forecast.as_ref().map(|f| {
        div()
            .id("planned-free")
            .debug_selector(|| "planned-free".into())
            .px(px(12.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(t.soft(t.accent))
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                t!("planned.free", amount = format::money_whole(f.free_to_spend, app.currency(), app.language))
                    .to_string(),
            )
    });
    let header = div()
        .flex()
        .flex_wrap()
        .items_start()
        .justify_between()
        .gap_x(px(20.))
        .child(div().flex_1().min_w(px(260.)).child(ui::screen_header(
            &t,
            t!("nav.planned").to_string(),
            Some(t!("planned.lead").to_string().into()),
        )))
        .child(div().flex().flex_wrap().items_center().gap(px(12.)).mb(px(20.)).children(free).child(ui::button(
            &t,
            "planned-new",
            t!("planned.new").to_string(),
            widgets::handler(cx, |this, window, cx| this.open_planned_panel(None, window, cx)),
        )));
    // One grid column of `minmax(0, 1fr)`: GPUI measures text's min-content unwrapped, and without
    // this a long line would widen the whole main area instead of wrapping in narrow windows.
    div()
        .id("screen-planned")
        .grid()
        .grid_cols(1)
        .child(header)
        .child(suggest::strip(app, cx))
        .child(cards::active_list(app, cx))
        .children(cards::done_list(app, cx))
        .children(app.planned.panel.as_ref().map(|f| form::panel(app, f, window, cx)))
}
