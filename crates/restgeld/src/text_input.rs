//! Single-line text field with the usual keyboard and mouse behaviour (app-shell: Text input):
//!
//! - cursor: Left/Right (Ctrl: by word), Home/End; Shift with any of them selects
//! - mouse: a click puts the cursor there, dragging selects (also past the field's edge), a
//!   double click selects a word and dragging on extends by words, a triple click selects
//!   everything, Shift+click selects up to the click
//! - Ctrl+A selects everything; typing or pasting replaces the selection
//! - Backspace/Delete remove the selection or one character (Ctrl: one word)
//! - Ctrl+C/X/V copy, cut, paste (copy and cut never for passwords)
//! - Tab/Shift+Tab move to the next/previous field of the window, Enter submits, Escape drops
//!   the selection.
//!
//! A long text scrolls sideways so the cursor stays in view. Masked mode shows bullets
//! (passwords, design D12); there a double click selects everything, so the password's word
//! boundaries do not show.

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, DispatchPhase, Element, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, GlobalElementId, Hsla, InspectorElementId, IntoElement, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ShapedLine, SharedString, Style,
    TextAlign, TextRun, Window, div, fill, point, prelude::*, px, relative, size,
};

use crate::theme::Theme;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputEvent {
    Changed,
    Submit,
}

pub struct TextInput {
    focus: FocusHandle,
    text: String,
    /// Cursor position in characters.
    cursor: usize,
    /// Other end of the selection, in characters.
    anchor: Option<usize>,
    placeholder: SharedString,
    debug_name: &'static str,
    masked: bool,
    /// The shown line and where it was painted last, to turn mouse positions into characters.
    line: Option<ShapedLine>,
    line_bounds: Bounds<Pixels>,
    /// How far the line is scrolled left, so the cursor stays in view in a long text.
    scroll_x: Pixels,
    /// The mouse button went down in the field and is still down: moving selects.
    drag: Option<Drag>,
}

/// What a mouse drag selects by, after one, two or three clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Chars,
    /// The word of the double click; the selection always covers it.
    Words {
        from: usize,
        to: usize,
    },
    All,
}

/// Shown for each character of a masked field.
const BULLET: char = '•';

impl std::fmt::Debug for TextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("TextInput");
        s.field("name", &self.debug_name);
        if self.masked {
            s.field("len", &self.len())
        } else {
            s.field("text", &self.text)
        };
        s.field("cursor", &self.cursor).finish_non_exhaustive()
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Character classes for word jumps: whitespace, word characters, punctuation.
fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() {
        1
    } else {
        2
    }
}

impl TextInput {
    /// A masked password field.
    pub fn password(placeholder: impl Into<SharedString>, debug_name: &'static str, cx: &mut Context<Self>) -> Self {
        Self {
            // A tab stop: Tab and Shift+Tab move between the fields of a window.
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            cursor: 0,
            anchor: None,
            placeholder: placeholder.into(),
            debug_name,
            masked: true,
            line: None,
            line_bounds: Bounds::default(),
            scroll_x: px(0.),
            drag: None,
        }
    }

    /// A plain text field.
    pub fn plain(placeholder: impl Into<SharedString>, debug_name: &'static str, cx: &mut Context<Self>) -> Self {
        Self { masked: false, ..Self::password(placeholder, debug_name, cx) }
    }

    pub fn focus_handle_ref(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Cursor position in characters.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The selected range in characters, if any.
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.anchor.filter(|&a| a != self.cursor).map(|a| (a.min(self.cursor), a.max(self.cursor)))
    }

    /// Whether the whole (non-empty) text is selected.
    pub fn all_selected(&self) -> bool {
        self.selection() == Some((0, self.len())) && self.len() > 0
    }

    /// Replaces the text; the cursor goes to its end.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.cursor = self.len();
        self.anchor = None;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.masked {
            // A password should not linger in freed memory.
            let mut bytes = std::mem::take(&mut self.text).into_bytes();
            bytes.fill(0);
            std::hint::black_box(&bytes);
        }
        self.set_text(String::new(), cx);
    }

    pub fn set_placeholder(&mut self, p: impl Into<SharedString>) {
        self.placeholder = p.into();
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// Byte offset of character `i`.
    fn byte(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map_or(self.text.len(), |(b, _)| b)
    }

    fn slice(&self, from: usize, to: usize) -> &str {
        &self.text[self.byte(from)..self.byte(to)]
    }

    /// Removes characters `from..to` and puts the cursor at `from`.
    fn remove(&mut self, from: usize, to: usize) {
        let (a, b) = (self.byte(from), self.byte(to));
        self.text.replace_range(a..b, "");
        self.cursor = from;
        self.anchor = None;
    }

    /// Removes the selection; `false` when there was none.
    fn delete_selection(&mut self) -> bool {
        if let Some((from, to)) = self.selection() {
            self.remove(from, to);
            true
        } else {
            self.anchor = None;
            false
        }
    }

    fn insert(&mut self, s: &str) {
        self.delete_selection();
        let at = self.byte(self.cursor);
        self.text.insert_str(at, s);
        self.cursor += s.chars().count();
    }

    /// Start of the word left of `i` (Ctrl+Left, Ctrl+Backspace).
    fn word_left(&self, i: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut j = i;
        while j > 0 && class(chars[j - 1]) == 0 {
            j -= 1;
        }
        if j > 0 {
            let c = class(chars[j - 1]);
            while j > 0 && class(chars[j - 1]) == c {
                j -= 1;
            }
        }
        j
    }

    /// End of the word right of `i` (Ctrl+Right, Ctrl+Delete).
    fn word_right(&self, i: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut j = i;
        while j < chars.len() && class(chars[j]) == 0 {
            j += 1;
        }
        if j < chars.len() {
            let c = class(chars[j]);
            while j < chars.len() && class(chars[j]) == c {
                j += 1;
            }
        }
        j
    }

    /// Moves the cursor to `to`; with `select` the selection grows from where it started.
    fn move_to(&mut self, to: usize, select: bool) {
        if select {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = to.min(self.len());
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        let command = m.control || m.platform;
        let changed = match k.key.as_str() {
            "enter" => {
                cx.emit(TextInputEvent::Submit);
                cx.stop_propagation();
                return;
            }
            "tab" => {
                if m.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
                return;
            }
            "escape" => {
                // Only consumed when there is a selection: otherwise Escape closes dialogs.
                if self.selection().is_some() {
                    self.anchor = None;
                    cx.stop_propagation();
                    cx.notify();
                }
                return;
            }
            "left" | "right" | "home" | "end" => {
                let to = match (k.key.as_str(), command) {
                    ("home", _) => 0,
                    ("end", _) => self.len(),
                    ("left", true) => self.word_left(self.cursor),
                    ("right", true) => self.word_right(self.cursor),
                    // Without Shift an existing selection collapses to its side.
                    ("left", false) => match self.selection().filter(|_| !m.shift) {
                        Some((from, _)) => from,
                        None => self.cursor.saturating_sub(1),
                    },
                    _ => match self.selection().filter(|_| !m.shift) {
                        Some((_, to)) => to,
                        None => self.cursor + 1,
                    },
                };
                self.move_to(to, m.shift);
                false
            }
            "a" if command => {
                self.anchor = Some(0);
                self.cursor = self.len();
                false
            }
            "c" | "x" if command => {
                if let Some((from, to)) = self.selection().filter(|_| !self.masked) {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.slice(from, to).to_owned()));
                    if k.key == "x" {
                        self.remove(from, to);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            "v" if command => match cx.read_from_clipboard().and_then(|item| item.text()) {
                Some(t) => {
                    self.insert(t.trim_end_matches(['\n', '\r']).replace(['\n', '\r'], " ").as_str());
                    true
                }
                None => false,
            },
            "backspace" => {
                if !self.delete_selection() && self.cursor > 0 {
                    let from = if command || m.alt { self.word_left(self.cursor) } else { self.cursor - 1 };
                    self.remove(from, self.cursor);
                }
                true
            }
            "delete" => {
                if !self.delete_selection() && self.cursor < self.len() {
                    let to = if command { self.word_right(self.cursor) } else { self.cursor + 1 };
                    self.remove(self.cursor, to);
                }
                true
            }
            _ => {
                let typed = k.key_char.as_deref().filter(|_| !m.control && !m.platform && !m.function);
                match typed {
                    Some(s) if !s.chars().any(char::is_control) => {
                        self.insert(s);
                        true
                    }
                    _ => return,
                }
            }
        };
        if changed {
            cx.emit(TextInputEvent::Changed);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The shown text: the text itself, or a bullet per character when masked.
    fn shown(&self) -> SharedString {
        if self.masked { BULLET.to_string().repeat(self.len()).into() } else { self.text.clone().into() }
    }

    /// Byte offset of character `i` in the shown text.
    fn shown_byte(&self, i: usize) -> usize {
        if self.masked { i * BULLET.len_utf8() } else { self.byte(i) }
    }

    /// Character index of byte offset `b` in the shown text.
    fn char_of_shown_byte(&self, b: usize) -> usize {
        if self.masked { b / BULLET.len_utf8() } else { self.text[..b.min(self.text.len())].chars().count() }
    }

    /// x on the last painted line, measured from its start, for a window position.
    fn line_x(&self, position: Point<Pixels>) -> Pixels {
        position.x - self.line_bounds.left() + self.scroll_x
    }

    /// The character gap closest to `position`: where a click puts the cursor.
    fn index_at(&self, position: Point<Pixels>) -> usize {
        match &self.line {
            Some(line) => self.char_of_shown_byte(line.closest_index_for_x(self.line_x(position))),
            None => self.len(),
        }
    }

    /// The character under `position`, the last one right of the text: what a double click hits.
    fn char_at(&self, position: Point<Pixels>) -> usize {
        let x = self.line_x(position);
        match self.line.as_ref().and_then(|line| line.index_for_x(x)) {
            Some(b) => self.char_of_shown_byte(b),
            None if x <= px(0.) => 0,
            None => self.len().saturating_sub(1),
        }
    }

    /// The run of characters of one class (word, spaces or punctuation) around character `i`.
    pub(crate) fn word_around(&self, i: usize) -> (usize, usize) {
        let chars: Vec<char> = self.text.chars().collect();
        if chars.is_empty() || self.masked {
            return (0, chars.len());
        }
        let i = i.min(chars.len() - 1);
        let c = class(chars[i]);
        let (mut from, mut to) = (i, i + 1);
        while from > 0 && class(chars[from - 1]) == c {
            from -= 1;
        }
        while to < chars.len() && class(chars[to]) == c {
            to += 1;
        }
        (from, to)
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        match ev.click_count {
            0 | 1 => {
                let at = self.index_at(ev.position);
                if ev.modifiers.shift {
                    self.anchor.get_or_insert(self.cursor);
                } else {
                    self.anchor = Some(at);
                }
                self.cursor = at;
                self.drag = Some(Drag::Chars);
            }
            2 => {
                let (from, to) = self.word_around(self.char_at(ev.position));
                (self.anchor, self.cursor) = (Some(from), to);
                self.drag = Some(Drag::Words { from, to });
            }
            _ => {
                (self.anchor, self.cursor) = (Some(0), self.len());
                self.drag = Some(Drag::All);
            }
        }
        cx.notify();
    }

    /// Window position of the gap before character `i` on the painted line (for tests).
    #[cfg(test)]
    pub(crate) fn gap_position(&self, i: usize) -> Point<Pixels> {
        let line = self.line.as_ref().expect("the field was painted");
        let x = self.line_bounds.left() - self.scroll_x + line.x_for_index(self.shown_byte(i));
        point(x, self.line_bounds.center().y)
    }

    /// Mouse moved with the button down after a press in the field.
    fn drag_to(&mut self, position: Point<Pixels>) {
        match self.drag {
            Some(Drag::Chars) => self.cursor = self.index_at(position),
            Some(Drag::Words { from, to }) => {
                let at = self.char_at(position);
                (self.anchor, self.cursor) = if at < from {
                    (Some(to), self.word_around(at).0)
                } else if at >= to {
                    (Some(from), self.word_around(at).1)
                } else {
                    (Some(from), to)
                };
            }
            Some(Drag::All) | None => {}
        }
    }

    pub fn render_with(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        if !focused {
            self.anchor = None;
            self.drag = None;
        }
        let n = self.len();
        let name = self.debug_name;
        // The placeholder makes room for typing as soon as the field has focus.
        let content = if n == 0 && !focused {
            self.line = None;
            div().child(self.placeholder.clone())
        } else {
            let line =
                TextLine { input: cx.entity(), caret: focused.then_some(t.accent), selection: t.accent.opacity(0.28) };
            div().flex_1().min_w_0().when(self.masked, |d| d.text_size(px(22.)).line_height(px(22.))).child(line)
        };
        div()
            .id(name)
            .debug_selector(move || name.to_owned())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .w_full()
            .h(px(42.))
            .px(px(12.))
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(px(12.))
            .border_2()
            .border_color(if focused { t.accent } else { t.line })
            .bg(t.paper)
            .cursor_text()
            .text_color(if n == 0 { t.ink3 } else { t.ink })
            .child(content)
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<Theme>();
        self.render_with(t, window, cx)
    }
}

/// The field's line: measured text with its selection and caret, scrolled so the caret stays in
/// view. Remembers its layout in the input for mouse positions, and follows the mouse while a
/// press that started in the field is held, also outside it.
struct TextLine {
    input: Entity<TextInput>,
    /// Caret colour, `None` without focus.
    caret: Option<Hsla>,
    selection: Hsla,
}

struct TextLinePrepaint {
    line: ShapedLine,
    scroll_x: Pixels,
    caret_x: Pixels,
    selection: Option<(Pixels, Pixels)>,
}

impl Element for TextLine {
    type RequestLayoutState = ();
    type PrepaintState = TextLinePrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> TextLinePrepaint {
        let input = self.input.read(cx);
        let shown = input.shown();
        let style = window.text_style();
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(shown, font_size, &[run], None);
        let caret_x = line.x_for_index(input.shown_byte(input.cursor));
        let selection = input
            .selection()
            .map(|(a, b)| (line.x_for_index(input.shown_byte(a)), line.x_for_index(input.shown_byte(b))));
        // Keep the caret in view; never scroll further than the text needs.
        let width = bounds.size.width - CARET_WIDTH;
        let mut scroll_x = input.scroll_x;
        if caret_x - scroll_x > width {
            scroll_x = caret_x - width;
        }
        scroll_x = scroll_x.min(caret_x).min((line.width - width).max(px(0.))).max(px(0.));
        TextLinePrepaint { line, scroll_x, caret_x, selection }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        state: &mut TextLinePrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let left = bounds.left() - state.scroll_x;
        // The field's padding stays free; text scrolled out of view is cut at the line's edges.
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some((from, to)) = state.selection {
                let area = Bounds::from_corners(point(left + from, bounds.top()), point(left + to, bounds.bottom()));
                window.paint_quad(fill(area, self.selection).corner_radii(px(3.)));
            }
            if let Err(e) =
                state.line.paint(point(left, bounds.top()), window.line_height(), TextAlign::Left, None, window, cx)
            {
                log::error!("cannot paint a text field: {e}");
            }
            if let Some(color) = self.caret {
                let caret = Bounds::new(
                    point(left + state.caret_x, bounds.top()),
                    size(px(CARET_WIDTH_PX), bounds.size.height),
                );
                window.paint_quad(fill(caret, color));
            }
        });
        let (line, scroll_x) = (state.line.clone(), state.scroll_x);
        self.input.update(cx, |input, _| {
            (input.line, input.line_bounds, input.scroll_x) = (Some(line), bounds, scroll_x);
        });

        // Window-wide, so a drag goes on outside the field and a release anywhere ends it.
        let input = self.input.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || input.read(cx).drag.is_none() {
                return;
            }
            input.update(cx, |input, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    input.drag_to(e.position);
                } else {
                    // Released outside the window.
                    input.drag = None;
                }
                cx.notify();
            });
        });
        let input = self.input.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && input.read(cx).drag.is_some() {
                input.update(cx, |input, _| input.drag = None);
            }
        });
    }
}

/// Width of the caret.
const CARET_WIDTH_PX: f32 = 2.;
const CARET_WIDTH: Pixels = px(CARET_WIDTH_PX);

#[cfg(test)]
mod tests {
    use super::class;

    #[test]
    fn word_classes() {
        assert_eq!((class(' '), class('a'), class('7'), class('-')), (0, 1, 1, 2));
    }
}
