//! Small widget layer on plain GPUI (design D2): only what the mockup needs.

use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, IntoElement, ParentElement, SharedString, Stateful,
    Styled, Window, div, prelude::*, px, svg,
};

use crate::{assets::icon, theme::Theme};

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Corner radius of [`card`].
pub const CARD_RADIUS: f32 = 22.;

/// A rounded card surface.
pub fn card(t: &Theme) -> Div {
    div().bg(t.card).rounded(px(CARD_RADIUS)).shadow_sm()
}

/// Screen title + lead text.
pub fn screen_header(t: &Theme, title: impl Into<SharedString>, lead: Option<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .mb(px(24.))
        .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).text_color(t.ink).child(title.into()))
        .when_some(lead, |d, lead| d.child(div().text_color(t.ink2).max_w(px(680.)).child(lead)))
}

/// Section heading above a card.
pub fn section_title(t: &Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.ink)
        .mt(px(8.))
        .mb(px(14.))
        .child(text.into())
}

/// One option of a segmented control.
pub struct Segment {
    pub label: SharedString,
    pub on_select: ClickHandler,
}

impl std::fmt::Debug for Segment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Segment").field("label", &self.label).finish_non_exhaustive()
    }
}

/// Segmented control; the selected segment is highlighted instantly (no sliding pill).
pub fn segmented(t: &Theme, id: impl Into<ElementId>, selected: usize, segments: Vec<Segment>) -> Stateful<Div> {
    let id = id.into();
    // Test selectors: "<id>" for the control and "<id>-<n>" for each segment.
    let sel = id.to_string();
    // Segments that do not fit side by side go on to the next line; a single one wider than
    // the space is cut short (account names on a card).
    let mut row = div()
        .id(id.clone())
        .debug_selector(move || sel.clone())
        .flex()
        .flex_wrap()
        .max_w_full()
        .p(px(3.))
        .gap(px(2.))
        .rounded(px(12.))
        .bg(t.control_bg());
    for (i, seg) in segments.into_iter().enumerate() {
        let active = i == selected;
        let handler = seg.on_select;
        let seg_sel = format!("{id}-{i}");
        row = row.child(
            div()
                .id(ElementId::NamedInteger(format!("{id}-seg").into(), i as u64))
                .debug_selector(move || seg_sel.clone())
                .min_w_0()
                .max_w_full()
                .truncate()
                .px(px(14.))
                .py(px(7.))
                .rounded(px(9.))
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .text_color(if active { t.ink } else { t.ink2 })
                .when(active, |d| d.bg(t.card).shadow_xs())
                .when(!active, |d| d.hover(|s| s.text_color(t.ink)))
                .on_click(move |e, w, cx| handler(e, w, cx))
                .child(seg.label),
        );
    }
    row
}

/// Primary button.
/// The id doubles as the test selector (`debug_bounds(id)`).
pub fn button(t: &Theme, id: &'static str, label: impl Into<SharedString>, on_click: ClickHandler) -> Stateful<Div> {
    button_enabled(t, id, label, true, on_click)
}

/// [`button`], dimmed and without effect while not `enabled`.
pub fn button_enabled(
    t: &Theme,
    id: &'static str,
    label: impl Into<SharedString>,
    enabled: bool,
    on_click: ClickHandler,
) -> Stateful<Div> {
    div()
        .debug_selector(move || id.to_owned())
        .id(id)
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

/// An icon tinted with `color`.
pub fn icon_el(name: &str, size: f32, color: gpui::Hsla) -> gpui::Svg {
    svg().path(icon(name)).size(px(size)).text_color(color)
}

/// Client-side title bar (app-shell: Window decorations): drag area plus window buttons.
pub fn title_bar(t: &Theme, title: &str, window: &Window) -> AnyElement {
    let controls = window.window_controls();
    let btn = |name: &'static str, label: SharedString, action: fn(&mut Window)| {
        div()
            .id(name)
            .size(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(t.rail_pill))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                action(window);
            })
            .tooltip(move |_, cx| cx.new(|_| crate::ui::TooltipText(label.clone())).into())
            .child(icon_el(name, 14., t.rail_ink))
    };
    div()
        .id("title-bar")
        .h(px(38.))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .pl(px(18.))
        .pr(px(8.))
        .bg(t.rail)
        .text_size(px(13.))
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.start_window_move())
        .on_click(|e, window, _| {
            if e.click_count() == 2 {
                window.zoom_window();
            }
        })
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.rail_active).child(title.to_owned()))
        .child(
            div()
                .flex()
                .gap(px(4.))
                .when(controls.minimize, |d| {
                    d.child(btn("minimize", rust_i18n::t!("window.minimize").into(), |w| w.minimize_window()))
                })
                .when(controls.maximize, |d| {
                    d.child(btn("maximize", rust_i18n::t!("window.maximize").into(), |w| w.zoom_window()))
                })
                .child(btn("close", rust_i18n::t!("window.close").into(), Window::remove_window)),
        )
        .into_any_element()
}

/// A small rounded label; `color` tints it (warn, pos, accent), `None` is neutral.
pub fn tag(t: &Theme, label: impl Into<SharedString>, color: Option<gpui::Hsla>) -> Div {
    let (bg, fg) = match color {
        Some(c) => (t.soft(c), c),
        None => (t.ink.opacity(0.08), t.ink2),
    };
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(20.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into())
}

/// Pressed state of a decide button: a little more of the colour than on hover.
fn pressed_bg(hover_bg: gpui::Hsla, fg: gpui::Hsla) -> gpui::Hsla {
    hover_bg.blend(fg.opacity(0.12))
}

/// Square rounded ✓ (accept) or ✗ (reject) button, as on the "Detected" cards.
pub fn decide_button(t: &Theme, yes: bool, id: SharedString, on_click: ClickHandler) -> Stateful<Div> {
    let (fg, icon) = if yes { (t.pos, "check") } else { (t.neg, "x") };
    let sel = id.to_string();
    // Hover deepens the tint and draws a ring; the icon keeps its colour and stays readable.
    let hover_bg = t.card.blend(fg.opacity(0.28));
    div()
        .id(id)
        .debug_selector(move || sel.clone())
        .flex_none()
        .size(px(50.))
        .rounded(px(14.))
        .bg(t.soft(fg))
        .border_2()
        .border_color(gpui::transparent_black())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).border_color(fg.opacity(0.55)))
        .active(move |s| s.bg(pressed_bg(hover_bg, fg)))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(icon_el(icon, 24., fg))
}

/// State of a [`checkbox`]; `Partial` for "some of them" (a header over a list).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Off,
    On,
    Partial,
}

/// A square checkbox with a larger click area around it. The id doubles as the test selector; the
/// click does not reach the parent (a checkbox in a clickable row).
pub fn checkbox(t: &Theme, id: SharedString, state: Check, on_click: ClickHandler) -> Stateful<Div> {
    let sel = id.to_string();
    let filled = state != Check::Off;
    let group = SharedString::from(format!("{sel}-box"));
    let box_ = div()
        .size(px(18.))
        .rounded(px(5.))
        .border_1()
        .border_color(if filled { t.accent } else { t.ink3 })
        .when(filled, |d| d.bg(t.accent))
        .group_hover(group.clone(), |s| s.border_color(t.accent))
        .flex()
        .items_center()
        .justify_center()
        .when(filled, |d| d.child(icon_el(if state == Check::On { "check" } else { "dash" }, 13., t.card)));
    div()
        .id(id)
        .group(group)
        .debug_selector(move || sel.clone())
        .flex_none()
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(move |e, w, cx| {
            cx.stop_propagation();
            on_click(e, w, cx);
        })
        .child(box_)
}

/// Red primary button for destructive actions.
pub fn danger_button(
    t: &Theme,
    id: SharedString,
    label: impl Into<SharedString>,
    on_click: ClickHandler,
) -> Stateful<Div> {
    let sel = id.to_string();
    div()
        .id(id)
        .debug_selector(move || sel.clone())
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(t.neg)
        .text_color(t.card)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .on_click(move |e, w, cx| on_click(e, w, cx))
        .child(label.into())
}

/// Plain text tooltip view.
#[derive(Debug)]
pub struct TooltipText(pub SharedString);

impl gpui::Render for TooltipText {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        tooltip_box().child(self.0.clone())
    }
}

/// A tooltip with a sentence or two, wrapped at a fixed width. GPUI lays tooltips out without a
/// width, so a long line would not fit beside the mouse and would move to the window's left edge.
#[derive(Debug)]
pub struct TooltipNote(pub SharedString);

impl gpui::Render for TooltipNote {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        tooltip_box().debug_selector(|| "tooltip-note".into()).w(px(320.)).child(self.0.clone())
    }
}

fn tooltip_box() -> Div {
    div()
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .bg(gpui::black().opacity(0.85))
        .text_color(gpui::white())
        .text_size(px(12.))
}
