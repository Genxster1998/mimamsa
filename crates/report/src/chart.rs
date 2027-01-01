//! Charts, drawn with the same simple shapes as models.

use mimamsa_model::{Ink, Picture, Point, Rect, SMALL, Shape, cut, width};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Rule, number};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Chart {
    /// How large some results are.
    Bars { title: String, bars: Vec<(String, f64)>, rule: Option<Rule> },
    /// How often bootstrap samples gave which result.
    Histogram {
        title: String,
        /// From where to where the counts go, in equal steps.
        range: [f64; 2],
        counts: Vec<u32>,
        /// The result from the whole sample.
        original: f64,
        interval: [f64; 2],
    },
    /// Three straight lines: a path while its moderator is low, average and high.
    Slopes { title: String, across: String, up: String, names: [String; 3], lines: [[[f64; 2]; 2]; 3] },
    /// The same results in two or three groups.
    Groups { title: String, names: Vec<String>, bars: Vec<(String, Vec<f64>)> },
    /// How something goes from one step to the next, such as from one number of segments to another.
    Steps {
        title: String,
        across: String,
        steps: Vec<(String, f64)>,
        /// Where what counts begins.
        limit: Option<f64>,
    },
    /// Where things are in two directions. Lines show the average of both.
    Map { title: String, across: String, up: String, points: Vec<(String, [f64; 2])> },
}

/// Something in a chart that can be pointed at.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub at: Rect,
    /// What it says then.
    pub says: String,
}

/// A chart as shapes. Its upper left corner is at 0, 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub picture: Picture,
    pub size: Point,
    pub spots: Vec<Spot>,
}

/// How thick bars are, and how far apart.
const THICK: f32 = 14.0;
const STEP: f32 = 22.0;
/// More bars than this say nothing any more.
const MOST: usize = 60;

impl Chart {
    pub fn title(&self) -> &str {
        match self {
            Self::Bars { title, .. } | Self::Histogram { title, .. } | Self::Slopes { title, .. } | Self::Groups { title, .. } | Self::Steps { title, .. } | Self::Map { title, .. } => title,
        }
    }

    /// Draws it as wide as this, or a little less.
    pub fn draw(&self, wide: f32, digits: usize) -> Drawn {
        match self {
            Self::Bars { bars, rule, .. } => draw_bars(bars, *rule, wide.min(760.0), digits),
            Self::Histogram { range, counts, original, interval, .. } => draw_histogram(*range, counts, *original, *interval, wide.min(520.0), digits),
            Self::Slopes { across, up, names, lines, .. } => draw_slopes(across, up, names, lines, wide.min(560.0)),
            Self::Groups { names, bars, .. } => draw_groups(names, bars, wide.min(760.0), digits),
            Self::Steps { across, steps, limit, .. } => draw_steps(across, steps, *limit, wide.min(520.0), digits),
            Self::Map { across, up, points, .. } => draw_map(across, up, points, wide.min(640.0), digits),
        }
    }

    /// The chart as an SVG image on white, where pointing at things explains them.
    pub fn svg(&self, wide: f32, digits: usize) -> String {
        let drawn = self.draw(wide, digits);
        let mut svg = drawn.picture.svg(Rect { min: Point::new(-8.0, -8.0), max: drawn.size + Point::new(8.0, 8.0) }, true);
        svg.truncate(svg.trim_end().trim_end_matches("</svg>").len());
        for spot in &drawn.spots {
            let size = spot.at.size();
            svg += &format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#fff\" fill-opacity=\"0\"><title>{}</title></rect>\n",
                spot.at.min.x,
                spot.at.min.y,
                size.x,
                size.y,
                crate::html::escaped(&spot.says)
            );
        }
        svg + "</svg>\n"
    }
}

fn text(at: Point, left: bool, ink: Ink, text: impl Into<String>) -> Shape {
    Shape::Text { at, size: SMALL, strong: false, left, ink, text: text.into() }
}

fn line(from: Point, to: Point, width: f32, dashed: bool, ink: Ink) -> Shape {
    Shape::Line { points: vec![from, to], width, dashed, ink }
}

fn draw_bars(bars: &[(String, f64)], rule: Option<Rule>, wide: f32, digits: usize) -> Drawn {
    let bars = &bars[..bars.len().min(MOST)];
    let names = bars.iter().map(|(name, _)| width(name, SMALL)).fold(0.0, f32::max).min(wide * 0.4).ceil();
    let (low, high) = bars.iter().fold((0.0f64, 0.0f64), |(low, high), (_, v)| (low.min(*v), high.max(*v)));
    let limit = rule.and_then(Rule::limit).filter(|l| !bars.is_empty() && *l <= high.max(1.0) * 1.5);
    let high = high.max(limit.unwrap_or(0.0)).max(if low < 0.0 { 0.0 } else { 1e-9 });
    // Numbers stand at the ends of the bars, outside.
    let room = bars.iter().map(|(_, v)| width(&number(*v, digits), SMALL)).fold(0.0, f32::max) + 8.0;
    let (start, end) = (names + 12.0 + if low < 0.0 { room } else { 0.0 }, wide - room);
    let x = |v: f64| start + ((v - low) / (high - low)) as f32 * (end - start).max(40.0);
    let bottom = bars.len() as f32 * STEP + if limit.is_some() { 18.0 } else { 0.0 };
    let mut out = Drawn { size: Point::new(wide, bottom), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    let top = bottom - bars.len() as f32 * STEP;
    if let Some(limit) = limit {
        let at = x(limit);
        shapes.push(text(Point::new(at, 7.0), false, Ink::Label, number(limit, 2)));
        shapes.push(line(Point::new(at, top - 2.0), Point::new(at, bottom), 1.0, true, Ink::Label));
    }
    for (i, (name, value)) in bars.iter().enumerate() {
        let y = top + (i as f32 + 0.5) * STEP;
        shapes.push(text(Point::new(0.0, y), true, Ink::Label, cut(name, SMALL, names + 1.0)));
        let (from, to) = (x(0.0).min(x(*value)), x(0.0).max(x(*value)).max(x(0.0).min(x(*value)) + 1.0));
        let bar = Rect { min: Point::new(from, y - THICK / 2.0), max: Point::new(to, y + THICK / 2.0) };
        shapes.push(Shape::Box { rect: bar, corner: 2.0, fill: Ink::Bar, line: Ink::Bar });
        let said = number(*value, digits);
        let at = if *value < 0.0 { from - 6.0 - width(&said, SMALL) } else { to + 6.0 };
        shapes.push(text(Point::new(at, y), true, Ink::Number, said.clone()));
        out.spots.push(Spot { at: Rect { min: Point::new(0.0, y - STEP / 2.0), max: Point::new(wide, y + STEP / 2.0) }, says: format!("{name}: {said}") });
    }
    shapes.push(line(Point::new(x(0.0), top), Point::new(x(0.0), bottom), 1.0, false, Ink::Label));
    out
}

fn draw_histogram(range: [f64; 2], counts: &[u32], original: f64, interval: [f64; 2], wide: f32, digits: usize) -> Drawn {
    const HIGH: f32 = 130.0;
    const TOP: f32 = 20.0;
    let most = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
    let all: u32 = counts.iter().sum();
    let x = |v: f64| ((v - range[0]) / (range[1] - range[0]).max(1e-300)) as f32 * wide;
    let mut out = Drawn { size: Point::new(wide, TOP + HIGH + 36.0), ..Drawn::default() };
    let bottom = TOP + HIGH;
    let step = wide / counts.len().max(1) as f32;
    let shapes = &mut out.picture.shapes;
    for (i, count) in counts.iter().enumerate() {
        let from = i as f32 * step;
        let bar = Rect { min: Point::new(from + 0.75, bottom - (*count as f32 / most * HIGH).max(if *count > 0 { 1.0 } else { 0.0 })), max: Point::new(from + step - 0.75, bottom) };
        if *count > 0 {
            shapes.push(Shape::Box { rect: bar, corner: 1.0, fill: Ink::Bar, line: Ink::Bar });
        }
        let at = |i: usize| range[0] + (range[1] - range[0]) * i as f64 / counts.len() as f64;
        let says = format!("{} to {}: {} of {} samples", number(at(i), digits), number(at(i + 1), digits), mimamsa_data::grouped(*count as usize), mimamsa_data::grouped(all as usize));
        out.spots.push(Spot { at: Rect { min: Point::new(from, TOP), max: Point::new(from + step, bottom) }, says });
    }
    shapes.push(line(Point::new(0.0, bottom), Point::new(wide, bottom), 1.0, false, Ink::Label));
    // Names of marks stay inside the chart and apart from each other.
    let centred = |v: f64, text: &str| x(v).clamp(width(text, SMALL) / 2.0, wide - width(text, SMALL) / 2.0);
    let said = number(original, digits);
    shapes.push(line(Point::new(x(original), TOP - 4.0), Point::new(x(original), bottom), 1.5, false, Ink::Mark));
    shapes.push(text(Point::new(centred(original, &said), 7.0), false, Ink::Number, said));
    let ends = interval.map(|v| number(v, digits));
    let mut at = [centred(interval[0], &ends[0]), centred(interval[1], &ends[1])];
    let apart = (width(&ends[0], SMALL) + width(&ends[1], SMALL)) / 2.0 + 10.0;
    if at[1] - at[0] < apart {
        let middle = ((at[0] + at[1]) / 2.0).clamp(apart, wide - apart);
        at = [middle - apart / 2.0, middle + apart / 2.0];
    }
    for i in 0..2 {
        shapes.push(line(Point::new(x(interval[i]), TOP), Point::new(x(interval[i]), bottom + 6.0), 1.0, true, Ink::Mark));
        shapes.push(text(Point::new(at[i], bottom + 15.0), false, Ink::Number, ends[i].clone()));
    }
    out
}

/// Where to say what each colour stands for, in as many rows as that needs, and
/// where the last row is.
fn legend(names: &[String], wide: f32) -> (Vec<(Point, String)>, f32) {
    let mut all = Vec::new();
    let mut place = Point::new(0.0, 7.0);
    for name in names {
        let name = cut(name, SMALL, wide - 24.0);
        let needs = 24.0 + width(&name, SMALL);
        if place.x > 0.0 && place.x + needs > wide {
            place = Point::new(0.0, place.y + 18.0);
        }
        all.push((place, name));
        place.x += needs + 20.0;
    }
    (all, place.y)
}

fn draw_slopes(across: &str, up: &str, names: &[String; 3], lines: &[[[f64; 2]; 2]; 3], wide: f32) -> Drawn {
    const INKS: [Ink; 3] = [Ink::Low, Ink::Middle, Ink::High];
    const HIGH: f32 = 220.0;
    let points = || lines.iter().flatten();
    let ends = |at: usize| points().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), p| (low.min(p[at]), high.max(p[at])));
    let ((left, right), (low, high)) = (ends(0), ends(1));
    let spare = ((high - low) * 0.06).max(1e-9);
    let (low, high) = (low - spare, high + spare);
    let (steps, digits) = ticks(low, high);
    let margin = steps.iter().map(|s| width(&number(*s, digits), SMALL)).fold(0.0, f32::max) + 8.0;
    let (legend, lowest) = legend(names, wide);
    let top = lowest + 37.0;
    let bottom = top + HIGH;
    let x = |v: f64| margin + 8.0 + ((v - left) / (right - left).max(1e-300)) as f32 * (wide - margin - 24.0);
    let y = |v: f64| bottom - ((v - low) / (high - low)) as f32 * HIGH;
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    for ((at, name), ink) in legend.into_iter().zip(INKS) {
        shapes.push(line(at, at + Point::new(18.0, 0.0), 2.0, false, ink));
        shapes.push(text(at + Point::new(24.0, 0.0), true, Ink::Number, name));
    }
    shapes.push(text(Point::new(0.0, top - 14.0), true, Ink::Label, up));
    for step in steps {
        shapes.push(line(Point::new(margin, y(step)), Point::new(wide, y(step)), 1.0, false, Ink::Grid));
        let said = number(step, digits);
        shapes.push(text(Point::new(margin - 8.0 - width(&said, SMALL), y(step)), true, Ink::Label, said));
    }
    for at in [left, (left + right) / 2.0, right] {
        shapes.push(text(Point::new(x(at), bottom + 12.0), false, Ink::Label, number(at, 1)));
    }
    shapes.push(text(Point::new((margin + wide) / 2.0, bottom + 32.0), false, Ink::Label, across));
    for ((name, ends), ink) in names.iter().zip(lines).zip(INKS) {
        let [a, b] = ends.map(|p| Point::new(x(p[0]), y(p[1])));
        shapes.push(line(a, b, 2.0, false, ink));
        for (at, p) in [a, b].into_iter().zip(ends) {
            out.spots.push(Spot { at: Rect::around(at, Point::new(20.0, 20.0)), says: format!("{name}: {} at {}", number(p[1], 3), number(p[0], 2)) });
        }
    }
    out
}

/// The groups that are drawn beside each other at most.
pub(crate) const GROUPS: usize = 3;

fn draw_groups(names: &[String], bars: &[(String, Vec<f64>)], wide: f32, digits: usize) -> Drawn {
    const INKS: [Ink; GROUPS] = [Ink::Bar, Ink::Second, Ink::Third];
    const THIN: f32 = 11.0;
    let names = &names[..names.len().min(GROUPS)];
    let bars = &bars[..bars.len().min(MOST)];
    let (legend, lowest) = legend(names, wide);
    let top = lowest + 17.0;
    let each = names.len() as f32 * (THIN + 2.0) + 10.0;
    let labels = bars.iter().map(|(name, _)| width(name, SMALL)).fold(0.0, f32::max).min(wide * 0.4).ceil();
    let values = || bars.iter().flat_map(|(_, v)| v).filter(|v| v.is_finite());
    let (low, high) = values().fold((0.0f64, 0.0f64), |(low, high), v| (low.min(*v), high.max(*v)));
    let high = high.max(if low < 0.0 { 0.0 } else { 1e-9 });
    let room = values().map(|v| width(&number(*v, digits), SMALL)).fold(0.0, f32::max) + 8.0;
    let (start, end) = (labels + 12.0 + if low < 0.0 { room } else { 0.0 }, wide - room);
    let x = |v: f64| start + ((v - low) / (high - low)) as f32 * (end - start).max(40.0);
    let bottom = top + bars.len() as f32 * each;
    let mut out = Drawn { size: Point::new(wide, bottom), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    for ((at, name), ink) in legend.into_iter().zip(INKS) {
        let patch = Rect { min: at + Point::new(0.0, -5.0), max: at + Point::new(18.0, 5.0) };
        shapes.push(Shape::Box { rect: patch, corner: 2.0, fill: ink, line: ink });
        shapes.push(text(at + Point::new(24.0, 0.0), true, Ink::Number, name));
    }
    for (i, (label, values)) in bars.iter().enumerate() {
        let from = top + i as f32 * each;
        shapes.push(text(Point::new(0.0, from + each / 2.0), true, Ink::Label, cut(label, SMALL, labels + 1.0)));
        for (g, ((value, name), ink)) in values.iter().zip(names).zip(INKS).enumerate().filter(|(_, ((v, _), _))| v.is_finite()) {
            let y = from + 5.0 + g as f32 * (THIN + 2.0);
            let (a, b) = (x(0.0).min(x(*value)), x(0.0).max(x(*value)).max(x(0.0).min(x(*value)) + 1.0));
            shapes.push(Shape::Box { rect: Rect { min: Point::new(a, y), max: Point::new(b, y + THIN) }, corner: 2.0, fill: ink, line: ink });
            let said = number(*value, digits);
            let at = if *value < 0.0 { a - 6.0 - width(&said, SMALL) } else { b + 6.0 };
            shapes.push(text(Point::new(at, y + THIN / 2.0), true, Ink::Number, said.clone()));
            out.spots.push(Spot { at: Rect { min: Point::new(0.0, y - 1.0), max: Point::new(wide, y + THIN + 1.0) }, says: format!("{label}, {name}: {said}") });
        }
    }
    shapes.push(line(Point::new(x(0.0), top), Point::new(x(0.0), bottom), 1.0, false, Ink::Label));
    out
}

/// Lines across a chart at round numbers, from a margin that holds them on.
struct Scale {
    low: f64,
    high: f64,
    top: f32,
    bottom: f32,
    margin: f32,
}

impl Scale {
    fn new(low: f64, high: f64, top: f32, tall: f32) -> Self {
        let (steps, digits) = ticks(low, high);
        let margin = steps.iter().map(|s| width(&number(*s, digits), SMALL)).fold(0.0, f32::max) + 8.0;
        Self { low, high, top, bottom: top + tall, margin }
    }

    fn y(&self, v: f64) -> f32 {
        self.bottom - ((v - self.low) / (self.high - self.low)) as f32 * (self.bottom - self.top)
    }

    fn draw(&self, shapes: &mut Vec<Shape>, wide: f32) {
        let (steps, digits) = ticks(self.low, self.high);
        for step in steps {
            shapes.push(line(Point::new(self.margin, self.y(step)), Point::new(wide, self.y(step)), 1.0, false, Ink::Grid));
            let said = number(step, digits);
            shapes.push(text(Point::new(self.margin - 8.0 - width(&said, SMALL), self.y(step)), true, Ink::Label, said));
        }
    }
}

/// A dot with a ring around it that sets it off from what is behind.
fn dot(at: Point) -> Shape {
    Shape::Oval { centre: at, radii: Point::new(5.0, 5.0), fill: Ink::Bar, line: Ink::Paper, width: 2.0 }
}

fn draw_steps(across: &str, steps: &[(String, f64)], limit: Option<f64>, wide: f32, digits: usize) -> Drawn {
    let steps: Vec<&(String, f64)> = steps.iter().filter(|(_, v)| v.is_finite()).collect();
    let values = || steps.iter().map(|(_, v)| *v).chain(limit);
    let (low, high) = values().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)));
    let spare = ((high - low) * 0.08).max(1e-9);
    let (low, high) = if steps.is_empty() { (0.0, 1.0) } else { (low - spare, high + spare) };
    let scale = Scale::new(low, high, 8.0, 170.0);
    let (bottom, from) = (scale.bottom, scale.margin + 16.0);
    let apart = (wide - from - 16.0) / (steps.len().max(2) - 1) as f32;
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    scale.draw(shapes, wide);
    if let Some(limit) = limit {
        shapes.push(line(Point::new(scale.margin, scale.y(limit)), Point::new(wide, scale.y(limit)), 1.0, true, Ink::Mark));
    }
    let places: Vec<Point> = steps.iter().enumerate().map(|(i, (_, v))| Point::new(from + i as f32 * apart, scale.y(*v))).collect();
    if places.len() > 1 {
        shapes.push(Shape::Line { points: places.clone(), width: 2.0, dashed: false, ink: Ink::Bar });
    }
    // Names that would run into each other are left out.
    let widest = steps.iter().map(|(name, _)| width(name, SMALL)).fold(0.0, f32::max) + 8.0;
    let every = (widest / apart.max(1.0)).ceil().max(1.0) as usize;
    for (i, ((name, value), at)) in steps.iter().zip(&places).enumerate() {
        shapes.push(dot(*at));
        if i % every == 0 {
            shapes.push(text(Point::new(at.x, bottom + 12.0), false, Ink::Label, name.as_str()));
        }
        let half = (apart / 2.0).min(20.0);
        out.spots.push(Spot { at: Rect { min: Point::new(at.x - half, scale.top), max: Point::new(at.x + half, bottom) }, says: format!("{name}: {}", number(*value, digits)) });
    }
    shapes.push(text(Point::new((scale.margin + wide) / 2.0, bottom + 32.0), false, Ink::Label, cut(across, SMALL, wide)));
    out
}

fn draw_map(across: &str, up: &str, points: &[(String, [f64; 2])], wide: f32, digits: usize) -> Drawn {
    let points: Vec<&(String, [f64; 2])> = points.iter().filter(|(_, p)| p.iter().all(|v| v.is_finite())).collect();
    let ends = |at: usize| {
        let (low, high) = points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), (_, p)| (low.min(p[at]), high.max(p[at])));
        if points.is_empty() { (0.0, 1.0) } else { (low, high) }
    };
    let (left, right) = ends(0);
    // 0 says what has no importance at all.
    let (left, right) = (left.min(0.0), right.max(0.0));
    let spare = ((right - left) * 0.06).max(1e-9);
    let (left, right) = (if left < 0.0 { left - spare } else { left }, right + spare);
    let (low, high) = ends(1);
    let spare = ((high - low) * 0.12).max(1.0);
    let scale = Scale::new(low - spare, high + spare, 30.0, 300.0);
    let (bottom, from) = (scale.bottom, scale.margin + 6.0);
    let x = |v: f64| from + ((v - left) / (right - left)) as f32 * (wide - from - 6.0);
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    shapes.push(text(Point::new(0.0, 9.0), true, Ink::Label, cut(up, SMALL, wide)));
    scale.draw(shapes, wide);
    let (steps, few) = ticks(left, right);
    let inside = |at: f32, text: &str| at.clamp(width(text, SMALL) / 2.0, wide - width(text, SMALL) / 2.0);
    for step in steps {
        let said = number(step, few);
        shapes.push(line(Point::new(x(step), scale.top), Point::new(x(step), bottom), 1.0, false, Ink::Grid));
        shapes.push(text(Point::new(inside(x(step), &said), bottom + 12.0), false, Ink::Label, said));
    }
    shapes.push(text(Point::new((scale.margin + wide) / 2.0, bottom + 32.0), false, Ink::Label, cut(across, SMALL, wide)));
    let mut means: Vec<Rect> = Vec::new();
    if points.len() > 1 {
        let mean = |at: usize| points.iter().map(|(_, p)| p[at]).sum::<f64>() / points.len() as f64;
        shapes.push(line(Point::new(x(mean(0)), scale.top), Point::new(x(mean(0)), bottom), 1.0, true, Ink::Mark));
        shapes.push(line(Point::new(scale.margin, scale.y(mean(1))), Point::new(wide, scale.y(mean(1))), 1.0, true, Ink::Mark));
        means.push(Rect { min: Point::new(x(mean(0)) - 1.0, scale.top), max: Point::new(x(mean(0)) + 1.0, bottom) });
        means.push(Rect { min: Point::new(scale.margin, scale.y(mean(1)) - 1.0), max: Point::new(wide, scale.y(mean(1)) + 1.0) });
    }
    let places: Vec<Point> = points.iter().map(|(_, p)| Point::new(x(p[0]), scale.y(p[1]))).collect();
    shapes.extend(places.iter().map(|at| dot(*at)));
    // Names stand where nothing else is, or only show when pointed at.
    let room = Rect { min: Point::new(scale.margin, scale.top), max: Point::new(wide, bottom) };
    let mut taken: Vec<Rect> = places.iter().map(|at| Rect::around(*at, Point::new(12.0, 12.0))).collect();
    for ((name, p), at) in points.iter().zip(&places) {
        let half = Point::new(width(name, SMALL) / 2.0, 7.0);
        let (aside, over) = (half.x + 9.0, 14.0);
        let sides = [(aside, 0.0), (-aside, 0.0), (0.0, -over), (0.0, over), (half.x + 4.0, -over), (-half.x - 4.0, -over), (half.x + 4.0, over), (-half.x - 4.0, over)];
        let free = |r: &Rect| room.has(r.min) && room.has(r.max) && !taken.iter().any(|t| t.meets(*r));
        let free: Vec<Rect> = sides.into_iter().map(|(x, y)| Rect::around(*at + Point::new(x, y), half + half)).filter(free).collect();
        // Better away from the lines of the averages. If that can't be, the line stops for it.
        let clear = free.iter().find(|r| !means.iter().any(|m| m.meets(**r)));
        if let Some(r) = clear.or(free.first()).copied() {
            if clear.is_none() {
                shapes.push(Shape::Box { rect: r, corner: 0.0, fill: Ink::Paper, line: Ink::Paper });
            }
            shapes.push(text(r.centre(), false, Ink::Number, name.as_str()));
            taken.push(r);
        }
        let says = format!("{name}: importance {}, performance {}", number(p[0], digits), number(p[1], digits));
        out.spots.push(Spot { at: Rect::around(*at, Point::new(20.0, 20.0)), says });
    }
    out
}

/// Round numbers to put lines at, and how many digits they need.
fn ticks(low: f64, high: f64) -> (Vec<f64>, usize) {
    let rough = (high - low) / 6.0;
    let size = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].map(|s| s * size).into_iter().find(|s| *s >= rough).unwrap_or(rough);
    let first = (low / step).ceil() as i64;
    let last = (high / step).floor() as i64;
    ((first..=last).map(|i| i as f64 * step).collect(), (-step.log10().floor()).max(0.0) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(d: &Drawn) {
        for shape in &d.picture.shapes {
            let points = match shape {
                Shape::Line { points, .. } => points.clone(),
                Shape::Box { rect, .. } => vec![rect.min, rect.max],
                Shape::Text { at, left, text, .. } => {
                    let wide = width(text, SMALL);
                    let from = if *left { at.x } else { at.x - wide / 2.0 };
                    vec![Point::new(from, at.y - 7.0), Point::new(from + wide, at.y + 7.0)]
                }
                _ => Vec::new(),
            };
            let room = Rect { min: Point::default(), max: d.size }.grown(3.0);
            assert!(points.iter().all(|p| room.has(*p)), "{shape:?} is outside of {:?}", d.size);
        }
    }

    #[test]
    fn everything_stays_inside() {
        let bars = vec![("QUAL → TRUST".into(), 0.49), ("A very long name of a construct → another one just as long".into(), -0.2), ("nothing".into(), 0.0)];
        let charts = [
            Chart::Bars { title: "Paths".into(), bars: bars.clone(), rule: None },
            Chart::Bars { title: "Loadings".into(), bars: bars[..1].to_vec(), rule: Some(Rule::Loading) },
            Chart::Bars { title: "None".into(), bars: Vec::new(), rule: None },
            Chart::Histogram { title: "A".into(), range: [0.1, 0.5], counts: vec![1, 5, 0, 3], original: 0.3, interval: [0.29, 0.31] },
            Chart::Histogram { title: "B".into(), range: [0.1, 0.5], counts: vec![1, 5, 0, 3], original: 0.1, interval: [0.1, 0.5] },
            Chart::Slopes {
                title: "S".into(),
                across: "SAT".into(),
                up: "LOY".into(),
                names: ["Switching costs −1 SD".into(), "Switching costs at the mean".into(), "Switching costs +1 SD".into()],
                lines: [[[-1.0, -0.5], [1.0, 0.5]]; 3],
            },
            Chart::Groups {
                title: "G".into(),
                names: vec!["Loyal customers".into(), "All others, who come now and then".into(), "Third".into()],
                bars: vec![("QUAL → TRUST".into(), vec![0.4, -0.3, 0.1]), ("SAT → LOY".into(), vec![0.0, f64::NAN, 0.2])],
            },
            Chart::Steps { title: "Few".into(), across: "Segments".into(), steps: vec![("1".into(), 812.0), ("2".into(), 790.5)], limit: None },
            Chart::Steps { title: "Scree".into(), across: "Component".into(), steps: (1..=30).map(|i| (i.to_string(), 5.0 / f64::from(i))).collect(), limit: Some(1.0) },
            Chart::Steps { title: "One".into(), across: "Component".into(), steps: vec![("1".into(), 2.0)], limit: None },
            Chart::Map {
                title: "M".into(),
                across: "Importance: total effect on LOY".into(),
                up: "Performance".into(),
                points: vec![("QUAL".into(), [0.4, 70.0]), ("PRICE".into(), [0.4, 70.2]), ("SWITCH, a very long name".into(), [-0.2, 50.0]), ("SAT".into(), [0.0, 99.0])],
            },
            Chart::Map { title: "M".into(), across: "A".into(), up: "B".into(), points: vec![("QUAL".into(), [0.4, 70.0])] },
        ];
        for chart in charts {
            for wide in [300.0, 900.0] {
                let drawn = chart.draw(wide, 3);
                assert!(drawn.size.x <= wide);
                inside(&drawn);
            }
            let svg = chart.svg(500.0, 3);
            assert!(svg.ends_with("</svg>\n") && svg.matches("</svg>").count() == 1 && !svg.contains("NaN"), "{svg}");
        }
    }

    #[test]
    fn lines_are_at_round_numbers() {
        assert_eq!(ticks(-0.53, 0.61), (vec![-0.4, -0.2, 0.0, 0.2, 0.4, 0.6000000000000001], 1));
        assert_eq!(ticks(0.0, 0.01).1, 3);
        assert_eq!(ticks(12.0, 61.0), (vec![20.0, 30.0, 40.0, 50.0, 60.0], 0));
    }
}
