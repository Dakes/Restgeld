//! Throwaway GPUI feel spike for restgeld (bootstrap-workspace task group 1).
//! Not production code: no tests, hard-coded data, German texts only.
//!
//! Keys: Ctrl+1..6 switch tabs, T toggles light/Mocha theme.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    Animation, AnimationExt as _, App, AssetSource, Bounds, Context, ElementId, FocusHandle, Hsla,
    KeyDownEvent, MouseButton, MouseMoveEvent, PathBuilder, Pixels, SharedString, Window,
    WindowBounds, WindowOptions, canvas, div, ease_out_quint, point, prelude::*, px, quad,
    quadratic, rgb, size, svg,
};
use gpui_platform::application;

// ---------------------------------------------------------------- theme

#[derive(Clone, Copy)]
struct Theme {
    paper: Hsla,
    card: Hsla,
    line: Hsla,
    ink: Hsla,
    ink2: Hsla,
    ink3: Hsla,
    rail: Hsla,
    rail_ink: Hsla,
    rail_active: Hsla,
    rail_pill: Hsla,
    accent: Hsla,
    pos: Hsla,
    neg: Hsla,
    warn: Hsla,
    past: Hsla,
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn light() -> Theme {
    Theme {
        paper: c(0xF4F5F8),
        card: c(0xFFFFFF),
        line: c(0xE1E5EC),
        ink: c(0x1B2232),
        ink2: c(0x5A6375),
        ink3: c(0x8A92A3),
        rail: c(0x1B2232),
        rail_ink: c(0xAEB6C6),
        rail_active: c(0xFFFFFF),
        rail_pill: c(0xFFFFFF).opacity(0.10),
        accent: c(0x5E3A8C),
        pos: c(0x1F8A70),
        neg: c(0xC8423B),
        warn: c(0xB7791F),
        past: c(0x1B2232),
    }
}

fn mocha() -> Theme {
    Theme {
        paper: c(0x1E1E2E),
        card: c(0x313244),
        line: c(0x45475A),
        ink: c(0xCDD6F4),
        ink2: c(0xA6ADC8),
        ink3: c(0x6C7086),
        rail: c(0x181825),
        rail_ink: c(0x7F849C),
        rail_active: c(0xCDD6F4),
        rail_pill: c(0x313244),
        accent: c(0xCBA6F7),
        pos: c(0xA6E3A1),
        neg: c(0xF38BA8),
        warn: c(0xF9E2AF),
        past: c(0xCDD6F4),
    }
}

// ---------------------------------------------------------------- icons

const ICONS: &[(&str, &str)] = &[
    ("overview", r#"<path d="M3 17l5-5 4 3 8-9"/><path d="M3 21h18"/>"#),
    ("detected", r#"<path d="M17 2l4 4-4 4"/><path d="M3 11V9a3 3 0 0 1 3-3h15"/><path d="M7 22l-4-4 4-4"/><path d="M21 13v2a3 3 0 0 1-3 3H3"/>"#),
    ("planned", r#"<rect x="3" y="5" width="18" height="16" rx="3"/><path d="M3 10h18M8 3v4M16 3v4"/>"#),
    ("tx", r#"<path d="M9 6h12M9 12h12M9 18h12"/><circle cx="4" cy="6" r="1.2"/><circle cx="4" cy="12" r="1.2"/><circle cx="4" cy="18" r="1.2"/>"#),
    ("accounts", r#"<rect x="2" y="5" width="20" height="15" rx="3"/><path d="M2 10h20M6 15h4"/>"#),
    ("settings", r#"<path d="M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1"/><circle cx="15" cy="6" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="17" cy="18" r="2"/>"#),
    ("x", r#"<path d="M6 6l12 12M18 6L6 18"/>"#),
    ("ok", r#"<path d="M4.5 12.5l5 5 10-11"/>"#),
];

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        let name = path.trim_start_matches("icons/").trim_end_matches(".svg");
        Ok(ICONS.iter().find(|(n, _)| *n == name).map(|(_, body)| {
            let width = if name == "x" || name == "ok" { 2.4 } else { 1.8 };
            std::borrow::Cow::Owned(
                format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
                )
                .into_bytes(),
            )
        }))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

// ---------------------------------------------------------------- data

struct ChartData {
    past: Vec<f32>,
    exp: Vec<f32>,
    pess: Vec<f32>,
    opt: Vec<f32>,
    today: usize,
    days: usize,
}

/// Same synthetic story as mockups/ui-v2.html: Jun 2026 .. Dec 2027, today = 10 Dec 2026.
fn simulate() -> ChartData {
    let days = 579; // 2026-06-01 .. 2027-12-31
    let today = 192; // 2026-12-10
    let month_starts = [0, 30, 61, 92, 122, 153, 183, 214, 245, 273, 304, 334, 365, 395, 426, 457, 487, 518, 548];
    let day_of = |i: usize| -> (usize, usize) {
        let m = month_starts.iter().rposition(|&s| s <= i).unwrap();
        (m, i - month_starts[m] + 1)
    };
    let mut seed: u32 = 7;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 10_000) as f32 / 10_000.0
    };
    let mut out = [vec![], vec![], vec![]];
    let rand: Vec<(f32, f32)> = (0..days).map(|_| (rnd(), rnd())).collect();
    for (s, series) in out.iter_mut().enumerate() {
        let (sup, cc_rate) = [(72.0, 25.0), (84.0, 29.0), (64.0, 22.0)][s];
        let (mut giro, mut cc) = (4300.0f32, 0.0f32);
        for (i, &(r1, r2)) in rand.iter().enumerate() {
            let (m, d) = day_of(i);
            let past = i <= today;
            if d == 1 { giro -= 1150.0 }
            if d == 28 { giro += if m < 3 { 3450.0 } else { 3620.0 } }
            if d == 15 { giro -= 85.0 }
            if d == 3 { giro -= 450.0 }
            if d == 8 { giro -= 250.0 }
            if d == 5 { giro -= 31.0 }
            if m == 7 && d == 15 { giro -= 480.0 }
            if i % 7 == 5 { giro -= if past { 55.0 + r1 * 40.0 } else { sup } }
            cc -= if past { r2 * 50.0 } else { cc_rate };
            if d == 2 { giro += cc; cc = 0.0 }
            if !past {
                match (s, m, d) {
                    (1, 9, 1) => giro -= 600.0,
                    (0, 10, 15) => giro -= 400.0,
                    (2, 11, 31) => giro -= 200.0,
                    _ => {}
                }
                if m == 13 && d == 10 { giro -= 1200.0 }
            }
            series.push(giro + cc);
        }
    }
    let [exp, pess, opt] = out;
    ChartData { past: exp[..=today].to_vec(), exp, pess, opt, today, days }
}

// ---------------------------------------------------------------- state

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Overview,
    Detected,
    Planned,
    Tx,
    Accounts,
    Settings,
}

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Overview, "overview", "Übersicht"),
    (Tab::Detected, "detected", "Erkannt"),
    (Tab::Planned, "planned", "Geplant"),
    (Tab::Tx, "tx", "Umsätze"),
    (Tab::Accounts, "accounts", "Konten"),
    (Tab::Settings, "settings", "Einstellungen"),
];

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Flying(bool),
    Collapsing(bool),
}

struct DetCard {
    id: usize,
    name: &'static str,
    rhythm: &'static str,
    basis: &'static str,
    amount: &'static str,
    per: &'static str,
    conf: u8,
    phase: Phase,
}

const FLY: Duration = Duration::from_millis(170);
const COLLAPSE: Duration = Duration::from_millis(80);
const CHART: Duration = Duration::from_millis(450);
const CARD_H: f32 = 104.0;
const CHART_W: f32 = 1060.0;
const CHART_H: f32 = 340.0;
const PAD_L: f32 = 70.0;
const PAD_T: f32 = 16.0;
const PAD_B: f32 = 28.0;

struct Spike {
    focus: FocusHandle,
    tab: Tab,
    dark: bool,
    cards: Vec<DetCard>,
    data: Rc<ChartData>,
    chart_gen: usize,
    hover_x: Option<f32>,
    chart_origin: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Spike {
    fn new(cx: &mut Context<Self>) -> Self {
        let cards = vec![
            ("Stadtwerke", "monatlich, um den 15.", "7 Vorkommen, immer gleich", "−85 €", "pro Monat", 92),
            ("Supermarkt", "Gruppe: REWE, 3 Filialen", "Vorhersage rechnet mit: Vorsichtig 84 €", "−84 €", "pro Woche", 81),
            ("Spotify", "monatlich, um den 5.", "12 Vorkommen, immer gleich", "−10,99 €", "pro Monat", 97),
            ("Tanken", "Gruppe: Aral, Shell", "Vorhersage rechnet mit: Vorsichtig 71 €", "−71 €", "pro Monat", 64),
            ("Sportverein", "vierteljährlich", "3 Vorkommen, immer gleich", "−45 €", "pro Quartal", 71),
        ]
        .into_iter()
        .enumerate()
        .map(|(id, (name, rhythm, basis, amount, per, conf))| DetCard { id, name, rhythm, basis, amount, per, conf, phase: Phase::Idle })
        .collect();
        Self {
            focus: cx.focus_handle(),
            tab: Tab::Overview,
            dark: false,
            cards,
            data: Rc::new(simulate()),
            chart_gen: 0,
            hover_x: None,
            chart_origin: Rc::new(Cell::new(None)),
        }
    }

    fn theme(&self) -> Theme {
        if self.dark { mocha() } else { light() }
    }

    fn select(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab == Tab::Overview && self.tab != Tab::Overview {
            self.chart_gen += 1;
        }
        self.tab = tab;
        cx.notify();
    }

    fn decide(&mut self, id: usize, yes: bool, cx: &mut Context<Self>) {
        let Some(card) = self.cards.iter_mut().find(|c| c.id == id) else { return };
        if card.phase != Phase::Idle {
            return;
        }
        card.phase = Phase::Flying(yes);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLY).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(card) = this.cards.iter_mut().find(|c| c.id == id) {
                    card.phase = Phase::Collapsing(yes);
                }
                cx.notify();
            });
            cx.background_executor().timer(COLLAPSE).await;
            let _ = this.update(cx, |this, cx| {
                this.cards.retain(|c| c.id != id);
                cx.notify();
            });
        })
        .detach();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.modifiers.control {
            if let Some(n) = k.key.parse::<usize>().ok().filter(|n| (1..=6).contains(n)) {
                self.select(TABS[n - 1].0, cx);
            }
        } else if k.key == "t" {
            self.dark = !self.dark;
            cx.notify();
        } else if k.key == "r" {
            *self = Spike { focus: self.focus.clone(), ..Spike::new(cx) };
            cx.notify();
        }
    }

    // ------------------------------------------------------------ rail

    fn rail(&self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let tab_button = |tab: Tab, icon: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let active = self.tab == tab;
            div()
                .id(ElementId::Name(label.into()))
                .w(px(80.))
                .h(px(78.))
                .rounded(px(18.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(if active { t.rail_active } else { t.rail_ink })
                .when(active, |d| d.bg(t.rail_pill))
                .hover(|s| s.text_color(t.rail_active))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.select(tab, cx)))
                .child(svg().path(format!("icons/{icon}.svg")).size(px(28.)).text_color(if active { t.rail_active } else { t.rail_ink }))
                .child(label)
                .when(tab == Tab::Detected && !self.cards.is_empty(), |d| {
                    d.relative().child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .right(px(14.))
                            .min_w(px(20.))
                            .h(px(20.))
                            .px(px(6.))
                            .rounded(px(10.))
                            .bg(t.warn)
                            .text_color(c(0x1B2232))
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.cards.len().to_string()),
                    )
                })
        };
        let mut rail = div().w(px(104.)).flex_none().h_full().bg(t.rail).flex().flex_col().items_center().pt(px(14.)).pb(px(16.)).gap(px(6.));
        for (tab, icon, label) in TABS.iter().take(5) {
            rail = rail.child(tab_button(*tab, icon, label, cx));
        }
        rail.child(div().flex_1()).child(tab_button(TABS[5].0, TABS[5].1, TABS[5].2, cx))
    }

    // ------------------------------------------------------------ overview

    fn overview(&self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.data.clone();
        let low_i = (d.today..d.days).min_by(|&a, &b| d.pess[a].total_cmp(&d.pess[b])).unwrap();
        let free = ((d.pess[low_i] - 1000.0) / 10.0).floor() * 10.0;
        div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_color(t.ink2).child("Frei verfügbar"))
                    .child(div().text_size(px(76.)).font_weight(gpui::FontWeight::BOLD).line_height(px(84.)).text_color(t.ink).child(eur(free)))
                    .child(div().text_color(t.ink2).max_w(px(560.)).child(
                        "So viel kannst du jetzt ausgeben oder investieren und bleibst bis Dezember 2027 auch im vorsichtigen Fall über deinem Puffer von 1.000 €.",
                    )),
            )
            .child(
                div()
                    .bg(t.card)
                    .rounded(px(22.))
                    .p(px(20.))
                    .shadow_sm()
                    .child(self.chart(t, low_i, cx)),
            )
    }

    fn chart(&self, t: Theme, low_i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.data.clone();
        let (mut lo, mut hi) = (1000.0f32, f32::MIN);
        for v in d.exp.iter().chain(&d.pess).chain(&d.opt) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        let pad = (hi - lo) * 0.08;
        let (lo, hi) = (lo - pad, hi + pad);
        let plot_w = CHART_W - PAD_L - 10.0;
        let days = d.days;
        let x_of = move |i: usize| PAD_L + i as f32 / (days - 1) as f32 * plot_w;
        let y_of = move |v: f32| PAD_T + (hi - v) / (hi - lo) * (CHART_H - PAD_T - PAD_B);

        let origin = self.chart_origin.clone();
        let data = self.data.clone();
        let painter = canvas(
            move |bounds, _, _| origin.set(Some(bounds)),
            move |bounds, _, window, _| {
                let o = bounds.origin;
                let p = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
                // grid
                let step = 4000.0;
                let mut v = (lo / step).ceil() * step;
                while v <= hi {
                    let mut b = PathBuilder::stroke(px(1.));
                    b.move_to(p(PAD_L, y_of(v)));
                    b.line_to(p(CHART_W - 10.0, y_of(v)));
                    if let Ok(path) = b.build() { window.paint_path(path, t.line) }
                    v += step;
                }
                // buffer zone + dashed line
                window.paint_quad(quad(
                    Bounds::from_corners(p(PAD_L, y_of(1000.0)), p(CHART_W - 10.0, CHART_H - PAD_B)),
                    px(0.),
                    t.neg.opacity(0.06),
                    px(0.),
                    gpui::transparent_black(),
                    Default::default(),
                ));
                let mut b = PathBuilder::stroke(px(1.4)).dash_array(&[px(5.), px(5.)]);
                b.move_to(p(PAD_L, y_of(1000.0)));
                b.line_to(p(CHART_W - 10.0, y_of(1000.0)));
                if let Ok(path) = b.build() { window.paint_path(path, t.neg) }
                // band
                let mut b = PathBuilder::fill();
                b.move_to(p(x_of(data.today), y_of(data.opt[data.today])));
                for i in data.today..data.days { b.line_to(p(x_of(i), y_of(data.opt[i]))) }
                for i in (data.today..data.days).rev() { b.line_to(p(x_of(i), y_of(data.pess[i]))) }
                b.close();
                if let Ok(path) = b.build() { window.paint_path(path, t.accent.opacity(0.16)) }
                // lines
                let line = |vals: &[f32], from: usize, color: Hsla, window: &mut Window| {
                    let mut b = PathBuilder::stroke(px(2.3));
                    b.move_to(p(x_of(from), y_of(vals[from])));
                    for (i, v) in vals.iter().enumerate().skip(from + 1) { b.line_to(p(x_of(i), y_of(*v))) }
                    if let Ok(path) = b.build() { window.paint_path(path, color) }
                };
                line(&data.past, 0, t.past, window);
                line(&data.exp, data.today, t.accent, window);
                // today
                let mut b = PathBuilder::stroke(px(1.));
                b.move_to(p(x_of(data.today), PAD_T - 6.0));
                b.line_to(p(x_of(data.today), CHART_H - PAD_B));
                if let Ok(path) = b.build() { window.paint_path(path, t.ink3) }
                // lowest point
                let (lx, ly) = (x_of(low_i), y_of(data.pess[low_i]));
                window.paint_quad(quad(
                    Bounds::from_corners(p(lx - 5.0, ly - 5.0), p(lx + 5.0, ly + 5.0)),
                    px(5.),
                    t.card,
                    px(2.2),
                    t.neg,
                    Default::default(),
                ));
            },
        )
        .w(px(CHART_W))
        .h(px(CHART_H));

        // labels as text elements on top of the canvas
        let mut labels = div().absolute().top_0().left_0().w(px(CHART_W)).h(px(CHART_H)).text_size(px(12.)).text_color(t.ink3);
        let step = 4000.0;
        let mut v = (lo / step).ceil() * step;
        while v <= hi {
            labels = labels.child(div().absolute().left(px(0.)).w(px(PAD_L - 10.)).top(px(y_of(v) - 8.)).flex().justify_end().child(eur(v)));
            v += step;
        }
        for (i, name) in [(30, "Jul"), (92, "Sep"), (153, "Nov"), (214, "Jan ’27"), (273, "Mär"), (334, "Mai"), (395, "Jul"), (457, "Sep"), (518, "Nov")] {
            labels = labels.child(div().absolute().left(px(x_of(i) - 20.)).w(px(40.)).top(px(CHART_H - 20.)).flex().justify_center().child(name));
        }
        labels = labels
            .child(div().absolute().left(px(x_of(self.data.today) + 6.)).top(px(PAD_T - 8.)).text_color(t.ink2).font_weight(gpui::FontWeight::SEMIBOLD).child("Heute"))
            .child(
                div()
                    .absolute()
                    .left(px(x_of(low_i) - 70.))
                    .w(px(140.))
                    .top(px(y_of(self.data.pess[low_i]) + 10.))
                    .flex()
                    .justify_center()
                    .text_color(t.neg)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("Tiefster Punkt {}", eur(self.data.pess[low_i]))),
            );

        // hover tooltip
        let tooltip = self.hover_x.map(|hx| {
            let i = (((hx - PAD_L) / plot_w) * (self.data.days - 1) as f32).round().clamp(0.0, (self.data.days - 1) as f32) as usize;
            let x = x_of(i);
            let v = self.data.exp[i];
            let text = if i <= self.data.today {
                format!("Kontostand {}", eur(v))
            } else {
                format!("Erwartet {}\nSpanne {} – {}", eur(v), eur(self.data.pess[i]), eur(self.data.opt[i]))
            };
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(div().absolute().left(px(x)).top(px(PAD_T)).w(px(1.)).h(px(CHART_H - PAD_T - PAD_B)).bg(t.ink3))
                .child(
                    div()
                        .absolute()
                        .left(px((x - 90.).clamp(0., CHART_W - 190.)))
                        .top(px((y_of(v) - 76.).max(0.)))
                        .w(px(180.))
                        .px(px(12.))
                        .py(px(9.))
                        .rounded(px(10.))
                        .bg(t.ink)
                        .text_color(t.paper)
                        .text_size(px(13.))
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(day_label(i)))
                        .children(text.lines().map(|l| div().child(l.to_string()))),
                )
        });

        let reveal = div()
            .w(px(CHART_W))
            .h(px(CHART_H))
            .overflow_hidden()
            .child(painter)
            .with_animation(
                ElementId::Name(format!("chart-{}", self.chart_gen).into()),
                Animation::new(CHART).with_easing(ease_out_quint()),
                |el, delta| el.w(px(CHART_W * delta)),
            );

        div()
            .id("chart")
            .relative()
            .w(px(CHART_W))
            .h(px(CHART_H))
            .child(reveal)
            .child(labels)
            .children(tooltip)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(b) = this.chart_origin.get() {
                    let x = f32::from(ev.position.x - b.origin.x);
                    this.hover_x = (x >= PAD_L && x <= CHART_W - 10.0).then_some(x);
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.hover_x = None;
                    cx.notify();
                }
            }))
    }

    // ------------------------------------------------------------ detected

    fn detected(&self, t: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col();
        for card in &self.cards {
            list = list.child(self.card(card, t, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().text_size(px(26.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(t.ink).child("Erkannte Umsätze"))
            .child(div().text_color(t.ink2).mb(px(20.)).child("Modus „Automatisch“: Alles hier zählt schon mit. Bestätige, was stimmt, und verwirf Fehlerkennungen."))
            .child(list)
            .when(self.cards.is_empty(), |d| d.child(div().bg(t.card).rounded(px(22.)).p(px(28.)).text_color(t.ink2).child("Alles geprüft. (R setzt den Test zurück)")))
    }

    fn card(&self, card: &DetCard, t: Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        let id = card.id;
        let ring = match card.phase {
            Phase::Flying(true) | Phase::Collapsing(true) => Some(t.pos),
            Phase::Flying(false) | Phase::Collapsing(false) => Some(t.neg),
            Phase::Idle => None,
        };
        let button = |yes: bool, cx: &mut Context<Self>| {
            let (fg, bg) = if yes { (t.pos, t.pos.opacity(0.16)) } else { (t.neg, t.neg.opacity(0.16)) };
            div()
                .id(ElementId::Name(format!("{}-{id}", if yes { "yes" } else { "no" }).into()))
                .size(px(50.))
                .rounded(px(14.))
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(fg))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| this.decide(id, yes, cx)))
                .child(svg().path(if yes { "icons/ok.svg" } else { "icons/x.svg" }).size(px(24.)).text_color(fg))
        };
        let meter = div()
            .w(px(120.))
            .h(px(6.))
            .rounded(px(3.))
            .bg(t.ink.opacity(0.10))
            .child(div().h_full().w(px(1.2 * card.conf as f32)).rounded(px(3.)).bg(t.accent));
        let body = div()
            .relative()
            .h(px(CARD_H - 12.))
            .px(px(22.))
            .bg(t.card)
            .rounded(px(22.))
            .shadow_sm()
            .border_3()
            .border_color(ring.unwrap_or(t.card))
            .flex()
            .items_center()
            .gap(px(24.))
            .child(
                div()
                    .w(px(260.))
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(17.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(t.ink).child(card.name))
                    .child(div().text_size(px(13.5)).text_color(t.ink2).child(card.rhythm))
                    .child(div().mt(px(6.)).text_size(px(11.5)).text_color(t.warn).child("Zählt mit, noch nicht bestätigt")),
            )
            .child(div().flex_1().text_size(px(13.)).text_color(t.ink2).child(card.basis))
            .child(div().flex().flex_col().items_end().gap(px(5.)).text_size(px(13.)).text_color(t.ink2).child(format!("Konfidenz {} %", card.conf)).child(meter))
            .child(
                div()
                    .w(px(120.))
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(t.ink).child(card.amount))
                    .child(div().text_size(px(12.5)).text_color(t.ink3).child(card.per)),
            )
            .child(div().flex().gap(px(8.)).child(button(false, cx)).child(button(true, cx)));

        let wrapper = div().h(px(CARD_H)).pb(px(12.)).overflow_hidden();
        match card.phase {
            Phase::Idle => wrapper.child(body).into_any_element(),
            Phase::Flying(yes) => {
                let dir = if yes { 1.0 } else { -1.0 };
                wrapper
                    .child(body.with_animation(
                        ElementId::Name(format!("fly-{id}").into()),
                        Animation::new(FLY).with_easing(quadratic),
                        move |el, d| el.left(px(dir * d * 750.)).opacity(1.0 - d),
                    ))
                    .into_any_element()
            }
            Phase::Collapsing(_) => wrapper
                .with_animation(
                    ElementId::Name(format!("collapse-{id}").into()),
                    Animation::new(COLLAPSE),
                    |el, d| el.h(px(CARD_H * (1.0 - d))).pb(px(12.0 * (1.0 - d))),
                )
                .into_any_element(),
        }
    }
}

fn eur(v: f32) -> String {
    let n = v.round() as i64;
    let digits = n.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{}{} €", if n < 0 { "−" } else { "" }, grouped)
}

fn day_label(i: usize) -> String {
    let months = ["Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez", "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"];
    let starts = [0, 30, 61, 92, 122, 153, 183, 214, 245, 273, 304, 334, 365, 395, 426, 457, 487, 518, 548];
    let m = starts.iter().rposition(|&s| s <= i).unwrap();
    format!("{}. {} {}", i - starts[m] + 1, months[m], if m < 7 { 2026 } else { 2027 })
}

impl Render for Spike {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let content: gpui::AnyElement = match self.tab {
            Tab::Overview => self.overview(t, cx).into_any_element(),
            Tab::Detected => self.detected(t, cx).into_any_element(),
            other => div()
                .text_size(px(26.))
                .text_color(t.ink)
                .child(TABS.iter().find(|x| x.0 == other).unwrap().2)
                .into_any_element(),
        };
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .bg(t.paper)
            .font_family("Instrument Sans")
            .text_size(px(15.))
            .child(self.rail(t, cx))
            .child(div().id("main").flex_1().h_full().overflow_y_scroll().px(px(44.)).py(px(34.)).child(content))
    }
}

fn main() {
    application().with_assets(Assets).run(|cx: &mut App| {
        let font_dir = std::env::var("SPIKE_FONT_DIR").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/fonts").into());
        if let Ok(entries) = std::fs::read_dir(&font_dir) {
            let fonts = entries
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().is_some_and(|x| x == "ttf"))
                .filter_map(|e| std::fs::read(e.path()).ok().map(std::borrow::Cow::Owned))
                .collect::<Vec<_>>();
            let _ = cx.text_system().add_fonts(fonts);
        }
        let bounds = Bounds::centered(None, size(px(1280.), px(840.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_decorations: Some(gpui::WindowDecorations::Server),
                app_id: Some("restgeld-spike".into()),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(Spike::new);
                let focus = view.read(cx).focus.clone();
                window.focus(&focus, cx);
                view
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
