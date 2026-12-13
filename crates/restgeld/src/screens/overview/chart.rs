//! The balance chart of "Overview" (overview-screen: Balance chart, Hover details, Chart motion;
//! design D5).
//!
//! [`geometry`] turns a [`ChartData`] and a size into pixel positions; it is pure, so it is tested
//! without a window, and [`paint`] only draws what it returns. All positions are relative to the
//! chart's top-left corner.

use std::sync::Arc;

use chrono::{Datelike, Days, Months, NaiveDate};
use gpui::{
    App, BorderStyle, Bounds, ContentMask, Font, FontFeatures, FontWeight, Hsla, LineJoin, PathBuilder, PathStyle,
    Pixels, Point, ShapedLine, StrokeOptions, TextAlign, TextRun, Window, fill, point, px, quad, size,
};
use restgeld_core::{Currency, Money, forecast::Scenario};

use crate::{assets::FONT_FAMILY, format, i18n::Language, theme::Theme};

/// Room for the value labels on the left.
pub const PAD_LEFT: f32 = 76.0;
pub const PAD_RIGHT: f32 = 16.0;
/// Room for the "Today" label above the plot.
pub const PAD_TOP: f32 = 26.0;
/// Room for the month labels below the plot.
pub const PAD_BOTTOM: f32 = 30.0;
/// Least horizontal distance between two month labels.
const MIN_MONTH_GAP: f32 = 64.0;
/// Share of the value range added above and below the data.
const Y_PAD: f64 = 0.08;
/// Smallest value range in units of the currency, so a flat line still gets a readable axis.
const MIN_RANGE_UNITS: f64 = 100.0;
/// Share of the draw-in during which the band fades in (design D5: the last 200 of 450 ms).
const BAND_FADE: f32 = 200.0 / 450.0;
/// Opacity of the band at the end of the draw-in (mockup: accent at 16 %).
const BAND_ALPHA: f32 = 0.16;

/// What the chart shows for one view (all accounts or one account).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChartData {
    /// First day on the x axis.
    pub start: NaiveDate,
    pub today: NaiveDate,
    /// Last day on the x axis (the horizon end).
    pub end: NaiveDate,
    /// Real end-of-day balances, one per day from `start`, ending at the data date.
    pub past: Vec<(NaiveDate, Money)>,
    /// Forecast per day (indexed by `Scenario::index`) from the end of the past on.
    pub future: Vec<(NaiveDate, [Money; 3])>,
    /// Drawn as a dashed line with a tinted zone below it.
    pub buffer: Option<Money>,
    /// Lowest cautious point from today on, marked with its amount.
    pub lowest: Option<(NaiveDate, Money)>,
    /// The currency of every amount above.
    pub currency: Currency,
}

/// The value of one day under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayValue {
    /// Real end-of-day balance.
    Past(Money),
    /// Forecast, indexed by `Scenario::index`.
    Future([Money; 3]),
}

impl ChartData {
    /// The real balance up to the end of the past, else the forecast. A day without a point of
    /// its own (a gap between past and forecast) takes the value of the day before.
    pub fn value_on(&self, date: NaiveDate) -> Option<DayValue> {
        fn at_or_before<T: Copy>(points: &[(NaiveDate, T)], date: NaiveDate) -> Option<T> {
            match points.binary_search_by_key(&date, |p| p.0) {
                Ok(i) => Some(points[i].1),
                Err(0) => None,
                Err(i) => Some(points[i - 1].1),
            }
        }
        match self.past.last() {
            Some(&(last, _)) if date <= last => at_or_before(&self.past, date).map(DayValue::Past),
            _ => at_or_before(&self.future, date).map(DayValue::Future),
        }
    }

    /// The point the hover dot and the tooltip refer to.
    fn hover_value(&self, date: NaiveDate) -> Option<(Money, bool)> {
        self.value_on(date).map(|v| match v {
            DayValue::Past(m) => (m, true),
            DayValue::Future(v) => (v[Scenario::Expected.index()], false),
        })
    }
}

/// Maps days and amounts to positions inside a chart of a given size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub start: NaiveDate,
    /// Days from the first to the last day on the x axis (at least 1).
    pub days: f32,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Value range in cents, padded.
    pub lo: f64,
    pub hi: f64,
}

impl Scale {
    /// The plot frame of a `width` × `height` chart from `start` to `end`, with a unit value range.
    pub fn frame(start: NaiveDate, end: NaiveDate, width: f32, height: f32) -> Self {
        Self {
            start,
            days: (end - start).num_days().max(1) as f32,
            left: PAD_LEFT,
            right: (width - PAD_RIGHT).max(PAD_LEFT + 1.0),
            top: PAD_TOP,
            bottom: (height - PAD_BOTTOM).max(PAD_TOP + 1.0),
            lo: 0.0,
            hi: 1.0,
        }
    }

    /// The frame with a value range covering past, all scenarios and the buffer, plus 8 %.
    pub fn fit(data: &ChartData, width: f32, height: f32) -> Self {
        let values = data
            .past
            .iter()
            .map(|p| p.1)
            .chain(data.future.iter().flat_map(|p| p.1))
            .chain(data.buffer)
            .map(|m| m.cents() as f64);
        let (mut lo, mut hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        if !lo.is_finite() {
            (lo, hi) = (0.0, 0.0);
        }
        let min_range = MIN_RANGE_UNITS * data.currency.unit() as f64;
        if hi - lo < min_range {
            let mid = f64::midpoint(lo, hi);
            (lo, hi) = (mid - min_range / 2.0, mid + min_range / 2.0);
        }
        let pad = (hi - lo) * Y_PAD;
        Self { lo: lo - pad, hi: hi + pad, ..Self::frame(data.start, data.end, width, height) }
    }

    pub fn x(&self, date: NaiveDate) -> f32 {
        self.left + (date - self.start).num_days() as f32 / self.days * (self.right - self.left)
    }

    pub fn y(&self, amount: Money) -> f32 {
        self.top + ((self.hi - amount.cents() as f64) / (self.hi - self.lo)) as f32 * (self.bottom - self.top)
    }

    /// The day nearest to `x`, clamped to the x axis.
    pub fn date_at(&self, x: f32) -> NaiveDate {
        let t = ((x - self.left) / (self.right - self.left)).clamp(0.0, 1.0);
        self.start + Days::new((t * self.days).round() as u64)
    }
}

/// Everything [`paint`] draws, in pixels relative to the chart's top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    pub scale: Scale,
    /// Grid lines: y and value.
    pub y_ticks: Vec<(f32, Money)>,
    /// Labelled months: x of the first day and that day.
    pub months: Vec<(f32, NaiveDate)>,
    pub past: Vec<Point<f32>>,
    pub expected: Vec<Point<f32>>,
    /// Closed polygon: optimistic forwards, then cautious backwards.
    pub band: Vec<Point<f32>>,
    pub buffer_y: Option<f32>,
    pub today_x: Option<f32>,
    pub lowest: Option<(Point<f32>, Money)>,
}

/// Lays out `data` in a `width` × `height` chart.
pub fn geometry(data: &ChartData, width: f32, height: f32) -> Geometry {
    let s = Scale::fit(data, width, height);
    let at = |date: NaiveDate, amount: Money| point(s.x(date), s.y(amount));
    let scenario = |sc: Scenario| decimate(data.future.iter().map(|(d, v)| at(*d, v[sc.index()])).collect());

    let step = nice_step((s.hi - s.lo) / 5.0);
    let y_ticks = ((s.lo / step).ceil() as i64..=(s.hi / step).floor() as i64)
        .map(|k| {
            let m = Money::from_cents((k as f64 * step).round() as i64);
            (s.y(m), m)
        })
        .collect();

    let mut band = scenario(Scenario::Optimistic);
    band.extend(scenario(Scenario::Cautious).into_iter().rev());

    Geometry {
        y_ticks,
        months: month_ticks(&s, data.end),
        past: decimate(data.past.iter().map(|&(d, m)| at(d, m)).collect()),
        expected: scenario(Scenario::Expected),
        band,
        buffer_y: data.buffer.map(|b| s.y(b)),
        today_x: (data.start..=data.end).contains(&data.today).then(|| s.x(data.today)),
        lowest: data.lowest.map(|(d, m)| (at(d, m), m)),
        scale: s,
    }
}

/// Gap between the lowest-point label and the graph.
const LABEL_GAP: f32 = 6.0;

/// Top-left corner of the lowest-point label (`w` × `h`) for the point `p`, placed so it never
/// covers the graph: below everything the lines and the band occupy in its columns when there
/// is room above the x axis, else above all of it, trying centred, right and left of the point and
/// taking the closest that fits. When nothing fits it sits just below (or above) the point.
pub fn lowest_label_position(geo: &Geometry, p: Point<f32>, w: f32, h: f32) -> Point<f32> {
    let s = &geo.scale;
    let max_left = (s.right - w).max(s.left);
    let lefts = [p.x - w / 2.0, p.x + 8.0, p.x - 8.0 - w].map(|l| l.clamp(s.left, max_left));
    // Lowest (largest y) and highest (smallest y) point of the graph in the columns of [l, l + w].
    let extent = |l: f32| -> (f32, f32) {
        let (mut top, mut bottom) = (p.y, p.y);
        let mut take = |a: Point<f32>, b: Point<f32>| {
            if a.x.max(b.x) >= l && a.x.min(b.x) <= l + w {
                top = top.min(a.y.min(b.y));
                bottom = bottom.max(a.y.max(b.y));
            }
        };
        for line in [&geo.past, &geo.expected] {
            for seg in line.windows(2) {
                take(seg[0], seg[1]);
            }
        }
        if let (Some(&first), Some(&last)) = (geo.band.first(), geo.band.last()) {
            for seg in geo.band.windows(2) {
                take(seg[0], seg[1]);
            }
            take(last, first);
        }
        (top, bottom)
    };
    let below = lefts
        .iter()
        .map(|&l| (l, extent(l).1 + LABEL_GAP))
        .filter(|&(_, top)| top + h <= s.bottom)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let above = || {
        lefts
            .iter()
            .map(|&l| (l, extent(l).0 - LABEL_GAP - h))
            .filter(|&(_, top)| top >= s.top)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    };
    let (left, top) = below.or_else(above).unwrap_or_else(|| {
        let top = if p.y + LABEL_GAP + h <= s.bottom { p.y + LABEL_GAP } else { p.y - LABEL_GAP - h };
        (lefts[0], top)
    });
    point(left, top)
}

/// The smallest step of 1, 2, 2.5 or 5 × 10ⁿ that is at least `raw`.
pub fn nice_step(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let magnitude = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * magnitude)
        .find(|step| *step >= raw * (1.0 - 1e-9))
        .unwrap_or(10.0 * magnitude)
}

/// First days of the labelled months: every other month (January, March, …), or every 3rd, 6th
/// or 12th month when the chart is too narrow for that. January is always among them.
fn month_ticks(s: &Scale, end: NaiveDate) -> Vec<(f32, NaiveDate)> {
    let per_month = (s.right - s.left) / s.days * 30.44;
    let step = [2u32, 3, 6, 12].into_iter().find(|&k| per_month * k as f32 >= MIN_MONTH_GAP).unwrap_or(12);
    let mut month = s.start.with_day(1).expect("every month has a first day");
    if month < s.start {
        month = month + Months::new(1);
    }
    let mut out = vec![];
    while month <= end {
        if month.month0().is_multiple_of(step) {
            out.push((s.x(month), month));
        }
        month = month + Months::new(1);
    }
    out
}

/// `Mär` (de) / `Mar` (en), and `Jan ’27` for January.
pub fn month_label(first: NaiveDate, lang: Language) -> String {
    let name = format::month_short(first.month0() as usize, lang);
    if first.month() == 1 { format!("{name} \u{2019}{:02}", first.year() % 100) } else { name.to_owned() }
}

/// `Mi., 9. Juni 2027` (de) / `Wed 9 June 2027` (en), the tooltip title.
pub fn long_date(date: NaiveDate, lang: Language) -> String {
    const DE: [&str; 7] = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let weekday = date.weekday().num_days_from_monday() as usize;
    let month = format::month_name(date.month0() as usize, lang);
    match lang {
        Language::De => format!("{}, {}. {month} {}", DE[weekday], date.day(), date.year()),
        Language::En => format!("{} {} {month} {}", EN[weekday], date.day(), date.year()),
    }
}

/// Keeps a polyline at pixel resolution: per pixel column the first, lowest, highest and last
/// point, in their order. Steps such as card settlements survive; flat stretches cost nothing.
pub fn decimate(points: Vec<Point<f32>>) -> Vec<Point<f32>> {
    if points.len() < 5 {
        return points;
    }
    let mut out = Vec::with_capacity(points.len().min(4 * 2048));
    let mut i = 0;
    while i < points.len() {
        let column = points[i].x.floor();
        let (mut j, mut low, mut high) = (i, i, i);
        while j + 1 < points.len() && points[j + 1].x.floor() <= column {
            j += 1;
            if points[j].y < points[low].y {
                low = j;
            }
            if points[j].y > points[high].y {
                high = j;
            }
        }
        let mut last = usize::MAX;
        for k in [i, low.min(high), low.max(high), j] {
            if k != last {
                out.push(points[k]);
                last = k;
            }
        }
        i = j + 1;
    }
    out
}

/// `tnum`: digits of equal width, so counting numbers and columns do not jitter.
pub fn tabular_numbers() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// Colours and texts the painter needs besides the data.
#[derive(Clone, Debug)]
pub struct ChartStyle {
    pub theme: Theme,
    pub lang: Language,
    /// "Today".
    pub today: String,
    /// "Lowest €3 359" (already formatted).
    pub lowest: Option<String>,
}

/// Paints the chart into `bounds`. `progress` is the linear draw-in time (0 to 1): the lines and
/// the lowest point are revealed from left to right, the band fades in at the end. `hover` adds
/// the vertical guide and a dot on the line.
pub fn paint(
    data: &ChartData,
    style: &ChartStyle,
    bounds: Bounds<Pixels>,
    progress: f32,
    hover: Option<NaiveDate>,
    window: &mut Window,
    cx: &mut App,
) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let geo = geometry(data, width, height);
    let sc = geo.scale;
    let theme = &style.theme;
    let origin = bounds.origin;
    let xy = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let at = |p: Point<f32>| xy(p.x, p.y);

    for &(y, value) in &geo.y_ticks {
        stroke(window, [xy(sc.left, y), xy(sc.right, y)], 1.0, theme.line, false);
        let label =
            shape(window, format::money_whole(value, data.currency, style.lang), 12.0, FontWeight::NORMAL, theme.ink3);
        let label_w = f32::from(label.width);
        draw_text(&label, xy(sc.left - 10.0 - label_w, y - 8.0), window, cx);
    }
    for &(x, month) in &geo.months {
        let label = shape(window, month_label(month, style.lang), 12.0, FontWeight::NORMAL, theme.ink3);
        let half = f32::from(label.width) / 2.0;
        if x - half >= sc.left - 8.0 && x + half <= width {
            draw_text(&label, xy(x - half, sc.bottom + 9.0), window, cx);
        }
    }
    if let Some(y) = geo.buffer_y {
        let zone = Bounds::from_corners(xy(sc.left, y), xy(sc.right, sc.bottom));
        window.paint_quad(fill(zone, theme.neg.opacity(0.06)));
        stroke(window, [xy(sc.left, y), xy(sc.right, y)], 1.4, theme.neg, true);
    }

    let progress = progress.clamp(0.0, 1.0);
    let band_alpha = ((progress - (1.0 - BAND_FADE)) / BAND_FADE).clamp(0.0, 1.0);
    if band_alpha > 0.0 && geo.band.len() > 2 {
        fill_polygon(window, geo.band.iter().map(|&p| at(p)), theme.accent.opacity(BAND_ALPHA * band_alpha));
    }
    let reveal = 1.0 - (1.0 - progress).powi(3);
    let clip = Bounds::from_corners(origin, xy(sc.left + reveal * (sc.right - sc.left) + 3.0, height));
    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
        stroke(window, geo.past.iter().map(|&p| at(p)), 2.2, theme.past, false);
        stroke(window, geo.expected.iter().map(|&p| at(p)), 2.4, theme.accent, false);
        if let Some((p, _)) = geo.lowest {
            dot(window, at(p), 5.0, theme.card, theme.neg);
            if let Some(text) = &style.lowest {
                let label = shape(window, text.clone(), 12.0, FontWeight::SEMIBOLD, theme.neg);
                let label_w = f32::from(label.width);
                let corner = lowest_label_position(&geo, p, label_w + 8.0, 16.0);
                let (left, top) = (corner.x + 4.0, corner.y);
                // A card-coloured backing keeps the label readable over the buffer and today lines.
                let backing = Bounds::from_corners(xy(left - 4.0, top), xy(left + label_w + 4.0, top + 16.0));
                window.paint_quad(fill(backing, theme.card.opacity(0.9)).corner_radii(px(4.)));
                draw_text(&label, xy(left, top), window, cx);
            }
        }
    });

    if let Some(x) = geo.today_x {
        stroke(window, [xy(x, sc.top - 6.0), xy(x, sc.bottom)], 1.0, theme.ink3, false);
        let label = shape(window, style.today.clone(), 12.0, FontWeight::SEMIBOLD, theme.ink2);
        let label_w = f32::from(label.width);
        let left = if x + 6.0 + label_w <= width { x + 6.0 } else { x - 6.0 - label_w };
        draw_text(&label, xy(left, sc.top - 24.0), window, cx);
    }

    if let Some(day) = hover
        && let Some((value, past)) = data.hover_value(day)
    {
        let x = sc.x(day);
        stroke(window, [xy(x, sc.top), xy(x, sc.bottom)], 1.0, theme.ink3, false);
        dot(window, xy(x, sc.y(value)), 4.5, theme.card, if past { theme.past } else { theme.accent });
    }
}

fn shape(window: &mut Window, text: String, size: f32, weight: FontWeight, color: Hsla) -> ShapedLine {
    let font = Font { weight, features: tabular_numbers(), ..gpui::font(FONT_FAMILY) };
    let run = TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.into(), px(size), &[run], None)
}

fn draw_text(line: &ShapedLine, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if let Err(e) = line.paint(origin, px(16.), TextAlign::Left, None, window, cx) {
        log::debug!("chart label: {e}");
    }
}

fn stroke(window: &mut Window, points: impl IntoIterator<Item = Point<Pixels>>, width: f32, color: Hsla, dashed: bool) {
    let options = StrokeOptions { line_width: width, line_join: LineJoin::Round, ..StrokeOptions::default() };
    let mut b = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(options));
    if dashed {
        b = b.dash_array(&[px(5.), px(5.)]);
    }
    let mut segments = 0;
    for (i, p) in points.into_iter().enumerate() {
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
            segments += 1;
        }
    }
    if segments > 0
        && let Ok(path) = b.build()
    {
        window.paint_path(path, color);
    }
}

fn fill_polygon(window: &mut Window, points: impl IntoIterator<Item = Point<Pixels>>, color: Hsla) {
    let mut b = PathBuilder::fill();
    for (i, p) in points.into_iter().enumerate() {
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// A ring marker: filled with `inner`, outlined in `ring`.
fn dot(window: &mut Window, center: Point<Pixels>, radius: f32, inner: Hsla, ring: Hsla) {
    let r = px(radius);
    let bounds = Bounds::new(point(center.x - r, center.y - r), size(r * 2., r * 2.));
    window.paint_quad(quad(bounds, r, inner, px(2.2), ring, BorderStyle::default()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn nice_steps() {
        assert!((nice_step(0.9) - 1.0).abs() < 1e-9);
        assert!((nice_step(1.7) - 2.0).abs() < 1e-9);
        assert!((nice_step(2.2) - 2.5).abs() < 1e-9);
        assert!((nice_step(3.0) - 5.0).abs() < 1e-9);
        assert!((nice_step(6.0) - 10.0).abs() < 1e-9);
        assert!((nice_step(180_000.0) - 200_000.0).abs() < 1e-6);
        assert!((nice_step(2_000.0) - 2_000.0).abs() < 1e-9);
    }

    #[test]
    fn decimation_keeps_steps_and_ends() {
        // 10 points per pixel column, with a drop in the middle of the second column.
        let pts: Vec<_> = (0..30)
            .map(|i| {
                let y = if i == 15 { 90.0 } else { 10.0 };
                point(i as f32 / 10.0, y)
            })
            .collect();
        let out = decimate(pts.clone());
        assert!(out.len() < pts.len());
        assert_eq!(out.first(), pts.first());
        assert_eq!(out.last(), pts.last());
        assert!(out.iter().any(|p| (p.y - 90.0).abs() < 1e-6), "the drop survives");
        assert!(out.windows(2).all(|w| w[0].x <= w[1].x), "order is kept");
    }

    /// A geometry with only the given lines (pixel coordinates) in a 600 × 300 chart.
    fn geo_with(past: Vec<Point<f32>>, expected: Vec<Point<f32>>, band: Vec<Point<f32>>) -> Geometry {
        let scale = Scale::frame(d(2026, 1, 1), d(2027, 1, 1), 600.0, 300.0);
        Geometry {
            scale,
            y_ticks: vec![],
            months: vec![],
            past,
            expected,
            band,
            buffer_y: None,
            today_x: None,
            lowest: None,
        }
    }

    /// True when the label rectangle crosses any segment of the graph.
    fn covers_graph(geo: &Geometry, at: Point<f32>, w: f32, h: f32) -> bool {
        let lines = [&geo.past, &geo.expected, &geo.band];
        lines.iter().flat_map(|l| l.windows(2)).any(|seg| {
            let (a, b) = (seg[0], seg[1]);
            a.x.max(b.x) >= at.x && a.x.min(b.x) <= at.x + w && a.y.max(b.y) >= at.y && a.y.min(b.y) <= at.y + h
        })
    }

    #[test]
    fn lowest_label_goes_below_the_graph_when_there_is_room() {
        let s = Scale::frame(d(2026, 1, 1), d(2027, 1, 1), 600.0, 300.0);
        let p = point(300.0, 150.0);
        // A dip of the real past just left of the lowest point reaches lower than the point.
        let past = vec![point(s.left, 100.0), point(250.0, 120.0), point(280.0, 190.0), point(290.0, 140.0)];
        let expected = vec![point(290.0, 140.0), p, point(s.right, 80.0)];
        let band = vec![point(290.0, 130.0), point(s.right, 60.0), point(s.right, 100.0), point(290.0, 150.0)];
        let geo = geo_with(past, expected, band);
        let (w, h) = (130.0, 16.0);
        let at = lowest_label_position(&geo, p, w, h);
        assert!(!covers_graph(&geo, at, w, h), "label at {at:?} covers the graph");
        assert!(at.y > p.y, "below the point");
        assert!(at.y + h <= s.bottom);
    }

    #[test]
    fn lowest_label_goes_above_when_the_bottom_is_full() {
        let s = Scale::frame(d(2026, 1, 1), d(2027, 1, 1), 600.0, 300.0);
        let p = point(300.0, s.bottom - 4.0);
        let expected = vec![point(s.left, s.bottom - 40.0), p, point(s.right, s.bottom - 30.0)];
        let geo = geo_with(vec![], expected, vec![]);
        let (w, h) = (130.0, 16.0);
        let at = lowest_label_position(&geo, p, w, h);
        assert!(!covers_graph(&geo, at, w, h), "label at {at:?} covers the graph");
        assert!(at.y + h < p.y, "above the point");
        assert!(at.y >= s.top);
    }

    #[test]
    fn month_labels_and_long_dates() {
        assert_eq!(month_label(d(2027, 1, 1), Language::De), "Jan \u{2019}27");
        assert_eq!(month_label(d(2027, 3, 1), Language::De), "Mär");
        assert_eq!(long_date(d(2027, 6, 9), Language::De), "Mi., 9. Juni 2027");
        assert_eq!(long_date(d(2027, 6, 9), Language::En), "Wed 9 June 2027");
    }

    #[test]
    fn value_lookup_prefers_the_past_and_fills_gaps() {
        let data = ChartData {
            start: d(2026, 12, 1),
            today: d(2026, 12, 4),
            end: d(2026, 12, 10),
            past: vec![(d(2026, 12, 1), Money::euros(10)), (d(2026, 12, 2), Money::euros(20))],
            future: vec![
                (d(2026, 12, 2), [Money::euros(20); 3]),
                (d(2026, 12, 5), [Money::euros(30), Money::euros(25), Money::euros(35)]),
            ],
            buffer: None,
            lowest: None,
            currency: Currency::EUR,
        };
        assert_eq!(data.value_on(d(2026, 12, 2)), Some(DayValue::Past(Money::euros(20))));
        assert_eq!(data.value_on(d(2026, 12, 3)), Some(DayValue::Future([Money::euros(20); 3])));
        assert_eq!(
            data.value_on(d(2026, 12, 9)),
            Some(DayValue::Future([Money::euros(30), Money::euros(25), Money::euros(35)]))
        );
        assert_eq!(data.value_on(d(2026, 11, 30)), None);
    }
}
