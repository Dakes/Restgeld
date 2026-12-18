//! Scrollbars for every scrolling area (app-shell: Scrollbars): a thin thumb at the right edge
//! whose length and position follow the visible part, a bit wider under the pointer, draggable;
//! a click on its track moves the thumb there. GPUI 0.3 brings no scrollbar of its own.

use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, DispatchPhase, Div, HitboxBehavior, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollEvent, ScrollHandle, Stateful, UniformList, UniformListScrollHandle, Window, canvas,
    div, fill, point, prelude::*, px, size,
};

use crate::theme::Theme;

/// Width of the strip along the right edge that reacts to the pointer.
const STRIP: f32 = 14.;
/// Width of the thumb at rest and under the pointer or while dragged.
const THIN: f32 = 4.;
const WIDE: f32 = 8.;
/// Distance of the thumb from the right, top and bottom edges of the area.
const INSET: f32 = 3.;
/// The thumb never gets shorter than this, so it stays easy to see and grab in a long list.
const MIN_THUMB: f32 = 24.;

/// Scroll position and scrollbar state of one scrolling area. Keep it in state: it holds the
/// offset and must outlive renders.
#[derive(Clone, Default)]
pub struct ScrollArea {
    handle: ScrollHandle,
    /// Set for a `uniform_list`, which tracks its own handle around `handle`.
    list: Option<UniformListScrollHandle>,
    bar: Rc<Bar>,
}

impl std::fmt::Debug for ScrollArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollArea").field("offset", &self.handle.offset()).finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Bar {
    hovered: Cell<bool>,
    /// Where the pointer holds the thumb, measured from its top, while it is dragged.
    grab: Cell<Option<Pixels>>,
}

impl ScrollArea {
    /// The area of a `uniform_list`; attach it with [`ScrollArea::track_list`].
    pub fn uniform_list() -> Self {
        let list = UniformListScrollHandle::new();
        let handle = list.0.borrow().base_handle.clone();
        Self { handle, list: Some(list), bar: Rc::default() }
    }

    /// Makes `content` scroll vertically at this area's position.
    pub fn track(&self, content: Stateful<Div>) -> Stateful<Div> {
        content.overflow_y_scroll().track_scroll(&self.handle)
    }

    /// [`ScrollArea::track`] for a list inside a scrolling page or dialog (app-shell: Nested
    /// scrolling): the wheel over the list scrolls only the list while it can scroll at all.
    /// GPUI hands the wheel to every scroll area under the pointer, so the page would run off
    /// with the list.
    pub fn track_nested(&self, content: Stateful<Div>) -> Stateful<Div> {
        self.track(content).on_scroll(self.keep_wheel())
    }

    /// Attaches a `uniform_list` made by [`ScrollArea::uniform_list`].
    pub fn track_list(&self, list: UniformList) -> UniformList {
        match &self.list {
            Some(handle) => list.track_scroll(handle),
            None => list,
        }
    }

    /// [`ScrollArea::track_list`] for a list inside a scrolling dialog, as
    /// [`ScrollArea::track_nested`].
    pub fn track_list_nested(&self, list: UniformList) -> UniformList {
        self.track_list(list).on_scroll(self.keep_wheel())
    }

    /// Stops the wheel at this area while it can scroll at all.
    fn keep_wheel(&self) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
        let probe = self.handle.clone();
        // Runs after the list's own scrolling: GPUI calls an element's `on_scroll` listener last.
        move |_, _, cx| {
            if probe.max_offset().y > px(0.) {
                cx.stop_propagation();
            }
        }
    }

    pub fn to_top(&self) {
        self.handle.set_offset(point(px(0.), px(0.)));
    }

    #[cfg(test)]
    pub(crate) fn hovered(&self) -> bool {
        self.bar.hovered.get()
    }

    #[cfg(test)]
    pub(crate) fn offset(&self) -> Pixels {
        self.handle.offset().y
    }
}

/// The scrollbar of `area`, drawn over the right edge of its parent, which must be `relative`
/// and exactly as high as the scrolling element; `corner` is the parent's corner radius, which the
/// thumb keeps clear of. Nothing shows while everything fits. Its strip blocks clicks and hover
/// for what lies below but lets the wheel through. `name` gives the test selector
/// `<name>-scrollbar`.
pub fn scrollbar(t: &Theme, area: &ScrollArea, name: &'static str, corner: f32) -> impl IntoElement {
    let inset = px(INSET.max(corner / 2.));
    let (handle, bar) = (area.handle.clone(), area.bar.clone());
    let probe = handle.clone();
    let t = *t;
    let strip = canvas(
        // After the area's own prepaint in this frame, so its scroll range is current.
        move |track: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            let thumb = thumb(track.size.height, probe.bounds().size.height, probe.max_offset().y, probe.offset().y)?;
            Some((window.insert_hitbox(track, HitboxBehavior::BlockMouseExceptScroll), thumb))
        },
        move |track: Bounds<Pixels>, state, window: &mut Window, _: &mut App| {
            let Some((hitbox, (top, length))) = state else { return };
            let max = handle.max_offset().y;
            let travel = track.size.height - length;
            let state = match (bar.grab.get().is_some(), hitbox.is_hovered(window)) {
                (true, _) => Thumb::Pressed,
                (false, true) => Thumb::Hovered,
                (false, false) => Thumb::Rest,
            };
            let width = px(if state == Thumb::Rest { THIN } else { WIDE });
            let at = point(track.right() - px(INSET) - width, track.top() + top);
            window.paint_quad(
                fill(Bounds::new(at, size(width, length)), thumb_color(&t, state)).corner_radii(width / 2.),
            );

            let scroll_to = {
                let handle = handle.clone();
                move |thumb_top: Pixels| handle.set_offset(point(handle.offset().x, offset_for(thumb_top, travel, max)))
            };
            window.on_mouse_event({
                let (bar, hitbox, scroll_to) = (bar.clone(), hitbox.clone(), scroll_to.clone());
                move |e: &MouseMoveEvent, phase, window, _| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let hovered = hitbox.is_hovered(window);
                    let mut changed = bar.hovered.replace(hovered) != hovered;
                    if let Some(grab) = bar.grab.get() {
                        // The button came up outside the window: the drag is over.
                        if e.pressed_button == Some(MouseButton::Left) {
                            scroll_to(e.position.y - track.top() - grab);
                        } else {
                            bar.grab.set(None);
                        }
                        changed = true;
                    }
                    if changed {
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event({
                let bar = bar.clone();
                move |e: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || e.button != MouseButton::Left || !hitbox.is_hovered(window) {
                        return;
                    }
                    let y = e.position.y - track.top();
                    let grab = if (top..=top + length).contains(&y) {
                        y - top
                    } else {
                        scroll_to(y - length / 2.);
                        length / 2.
                    };
                    bar.grab.set(Some(grab));
                    window.refresh();
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && bar.grab.take().is_some() {
                    window.refresh();
                }
            });
        },
    )
    .size_full();
    div()
        .absolute()
        .top(inset)
        .bottom(inset)
        .right_0()
        .w(px(STRIP))
        .debug_selector(move || format!("{name}-scrollbar"))
        .child(strip)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Thumb {
    Rest,
    Hovered,
    /// The button is down on it (dragging, or a click on the track).
    Pressed,
}

/// Darker than the card under the pointer, and a step lighter again while pressed, so a press
/// shows; in a dark theme the ink is light, so "lighter" means more of it.
fn thumb_color(t: &Theme, state: Thumb) -> Hsla {
    let alpha = match (state, t.dark) {
        (Thumb::Rest, _) => 0.3,
        (Thumb::Hovered, _) => 0.5,
        (Thumb::Pressed, true) => 0.7,
        (Thumb::Pressed, false) => 0.38,
    };
    t.ink.opacity(alpha)
}

/// Top and length of the thumb in a `track`, for an area showing `visible` of its height that can
/// scroll by `max_offset` and is at `offset` (0 at the top, negative further down); `None` when
/// everything fits.
fn thumb(track: Pixels, visible: Pixels, max_offset: Pixels, offset: Pixels) -> Option<(Pixels, Pixels)> {
    if max_offset <= px(0.) || visible <= px(0.) || track <= px(0.) {
        return None;
    }
    let length = (track * (visible / (visible + max_offset))).max(px(MIN_THUMB)).min(track);
    let progress = (-offset / max_offset).clamp(0., 1.);
    Some(((track - length) * progress, length))
}

/// The scroll offset that puts the thumb's top at `thumb_top`, when the thumb can travel `travel`
/// and the area scroll by `max_offset`.
fn offset_for(thumb_top: Pixels, travel: Pixels, max_offset: Pixels) -> Pixels {
    if travel <= px(0.) {
        return px(0.);
    }
    -max_offset * (thumb_top / travel).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    // app-shell: Scrollbars / Scroll indicator
    #[test]
    fn the_thumb_follows_the_visible_part() {
        // 264 px of a 1056 px list are visible: a quarter of the track, at the top first.
        let at = |offset: f32| thumb(px(256.), px(264.), px(792.), px(offset));
        assert_eq!(at(0.), Some((px(0.), px(64.))));
        assert_eq!(at(-396.), Some((px(96.), px(64.))), "halfway");
        assert_eq!(at(-792.), Some((px(192.), px(64.))), "at the end");
        assert_eq!(thumb(px(256.), px(264.), px(0.), px(0.)), None, "everything fits");
        // A very long list keeps a thumb that can be seen and grabbed.
        assert_eq!(thumb(px(256.), px(264.), px(100_000.), px(0.)), Some((px(0.), px(MIN_THUMB))));
    }

    // app-shell: Scrollbars / Press feedback
    #[test]
    fn a_pressed_thumb_turns_lighter_in_every_theme() {
        for id in crate::theme::ThemeId::ALL {
            let t = id.theme();
            // What the eye sees: the thumb over the card it sits on.
            let shown = |state| t.card.blend(thumb_color(&t, state)).l;
            let (rest, hovered, pressed) = (shown(Thumb::Rest), shown(Thumb::Hovered), shown(Thumb::Pressed));
            assert!(pressed > hovered, "{id:?}: pressed {pressed} not lighter than hovered {hovered}");
            assert!((pressed - rest).abs() > 0.01, "{id:?}: pressed looks like rest");
            assert!((hovered - rest).abs() > 0.05, "{id:?}: hover does not show");
        }
    }

    #[test]
    fn dragging_maps_the_thumb_back_to_the_offset() {
        assert_eq!(offset_for(px(96.), px(192.), px(792.)), px(-396.), "halfway");
        assert_eq!(offset_for(px(-20.), px(192.), px(792.)), px(0.), "above the track");
        assert_eq!(offset_for(px(500.), px(192.), px(792.)), px(-792.), "below the track");
        assert_eq!(offset_for(px(10.), px(0.), px(792.)), px(0.));
    }
}
