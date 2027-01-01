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
    /// Straight lines: a path while its moderator is low, average and high, or has one of its two answers.
    Slopes { title: String, across: String, up: String, names: Vec<String>, lines: Vec<[[f64; 2]; 2]> },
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
    /// Rows as dots, and lines through or above them.
    Plot {
        title: String,
        across: String,
        up: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        dots: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<Trace>,
    },
    /// How often a variable has which values.
    Spread {
        title: String,
        across: String,
        /// From where to where the counts go, in equal steps.
        range: [f64; 2],
        counts: Vec<u32>,
        /// The mean and the standard deviation of the normal distribution to compare it with.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        normal: Option<[f64; 2]>,
    },
    /// Results with their confidence intervals.
    Intervals {
        title: String,
        across: String,
        points: Vec<(String, f64, [f64; 2])>,
        /// Where it matters on which side they are.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<f64>,
    },
    /// Where the middle half of the values of each group is, and how far the others reach.
    Boxes { title: String, across: String, boxes: Vec<Boxed> },
    /// How results go from one group to the next, with a line for each group of another kind.
    Profile {
        title: String,
        across: String,
        up: String,
        /// The groups from left to right.
        names: Vec<String>,
        /// Each point has the place of its group, from 0 on, and a result.
        lines: Vec<Trace>,
    },
}

/// The values of one group, for a box plot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Boxed {
    pub name: String,
    /// The last value that isn't far out on the low side, the three quartiles, and the last one on the high side.
    pub five: [f64; 5],
    pub mean: f64,
    /// Values that are further out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beyond: Vec<f64>,
}

impl Chart {
    /// Leaves out what has no value, which a file of results couldn't hold.
    /// None if nothing is left to draw.
    pub(crate) fn whole(mut self) -> Option<Self> {
        let all = |values: &[f64]| values.iter().all(|v| v.is_finite());
        let some = match &mut self {
            Self::Bars { bars, .. } | Self::Steps { steps: bars, .. } => {
                bars.retain(|(_, v)| v.is_finite());
                !bars.is_empty()
            }
            Self::Histogram { range, original, interval, .. } => all(&[range[0], range[1], *original, interval[0], interval[1]]),
            Self::Slopes { lines, .. } => lines.iter().flatten().all(|p| all(p)),
            Self::Groups { bars, .. } => {
                bars.retain(|(_, v)| all(v));
                !bars.is_empty()
            }
            Self::Map { points, .. } => {
                points.retain(|(_, p)| all(p));
                !points.is_empty()
            }
            Self::Plot { dots, lines, .. } => {
                dots.retain(|p| all(p));
                lines.iter_mut().for_each(|l| l.points.retain(|p| all(p)));
                lines.retain(|l| !l.points.is_empty());
                !dots.is_empty() || !lines.is_empty()
            }
            Self::Spread { range, normal, .. } => {
                *normal = normal.filter(|n| all(n));
                all(range)
            }
            Self::Intervals { points, .. } => {
                points.retain(|(_, v, ends)| v.is_finite() && all(ends));
                !points.is_empty()
            }
            Self::Boxes { boxes, .. } => {
                boxes.retain(|b| all(&b.five) && b.mean.is_finite());
                !boxes.is_empty()
            }
            Self::Profile { lines, .. } => {
                lines.iter_mut().for_each(|l| l.points.retain(|p| all(p)));
                lines.retain(|l| !l.points.is_empty());
                !lines.is_empty()
            }
        };
        some.then_some(self)
    }
}

/// A line in a plot, from point to point.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Trace {
    /// Empty if it needs none.
    pub name: String,
    pub points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dashed: bool,
}

impl Trace {
    pub fn new(name: impl Into<String>, points: Vec<[f64; 2]>) -> Self {
        Self { name: name.into(), points, dashed: false }
    }

    pub fn dashed(name: impl Into<String>, points: Vec<[f64; 2]>) -> Self {
        Self { name: name.into(), points, dashed: true }
    }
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
            Self::Bars { title, .. }
            | Self::Histogram { title, .. }
            | Self::Slopes { title, .. }
            | Self::Groups { title, .. }
            | Self::Steps { title, .. }
            | Self::Map { title, .. }
            | Self::Plot { title, .. }
            | Self::Spread { title, .. }
            | Self::Intervals { title, .. }
            | Self::Boxes { title, .. }
            | Self::Profile { title, .. } => title,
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
            Self::Plot { across, up, dots, lines, .. } => draw_plot(across, up, dots, lines, wide.min(520.0), digits),
            Self::Spread { across, range, counts, normal, .. } => draw_spread(across, *range, counts, *normal, wide.min(520.0), digits),
            Self::Intervals { across, points, limit, .. } => draw_intervals(across, points, *limit, wide.min(640.0), digits),
            Self::Boxes { across, boxes, .. } => draw_boxes(across, boxes, wide.min(640.0), digits),
            Self::Profile { across, up, names, lines, .. } => draw_profile(across, up, names, lines, wide.min(560.0), digits),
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

fn draw_slopes(across: &str, up: &str, names: &[String], lines: &[[[f64; 2]; 2]], wide: f32) -> Drawn {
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
    let inks: &[Ink] = if lines.len() == 2 { &[Ink::Low, Ink::High] } else { &[Ink::Low, Ink::Middle, Ink::High] };
    for ((at, name), ink) in legend.into_iter().zip(inks) {
        shapes.push(line(at, at + Point::new(18.0, 0.0), 2.0, false, *ink));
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
    for ((name, ends), ink) in names.iter().zip(lines).zip(inks) {
        let [a, b] = ends.map(|p| Point::new(x(p[0]), y(p[1])));
        shapes.push(line(a, b, 2.0, false, *ink));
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

/// From the lowest to the highest of these, with a little room around them.
fn around(values: impl Iterator<Item = f64>, spare: f64) -> (f64, f64) {
    let (low, high) = values.filter(|v| v.is_finite()).fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)));
    if low > high {
        return (0.0, 1.0);
    }
    let spare = if high > low { (high - low) * spare } else { low.abs().max(1.0) * 0.1 };
    (low - spare, high + spare)
}

/// Numbers below a chart, and what they are.
struct Across {
    low: f64,
    high: f64,
    from: f32,
    to: f32,
}

impl Across {
    fn x(&self, v: f64) -> f32 {
        self.from + ((v - self.low) / (self.high - self.low)) as f32 * (self.to - self.from)
    }

    /// `lines` says from where lines go up from the numbers, if they do.
    fn draw(&self, shapes: &mut Vec<Shape>, lines: Option<f32>, bottom: f32, wide: f32, name: &str) {
        let (steps, digits) = ticks(self.low, self.high);
        let mut free = f32::NEG_INFINITY;
        for step in steps {
            let (said, at) = (number(step, digits), self.x(step));
            if let Some(top) = lines {
                shapes.push(line(Point::new(at, top), Point::new(at, bottom), 1.0, false, Ink::Grid));
            }
            let half = width(&said, SMALL) / 2.0;
            let middle = at.clamp(half, (wide - half).max(half));
            // Long numbers that would run into each other are left out.
            if middle - half > free {
                shapes.push(text(Point::new(middle, bottom + 12.0), false, Ink::Label, said));
                free = middle + half + 6.0;
            }
        }
        shapes.push(text(Point::new((self.from + self.to) / 2.0, bottom + 32.0), false, Ink::Label, cut(name, SMALL, self.to - self.from)));
    }
}

fn draw_plot(across: &str, up: &str, dots: &[[f64; 2]], lines: &[Trace], wide: f32, digits: usize) -> Drawn {
    const INKS: [Ink; 4] = [Ink::Second, Ink::Third, Ink::Bar, Ink::Label];
    // Without dots, the first line has the colour that they would have.
    let ink = |i: usize| if dots.is_empty() { [Ink::Bar, Ink::Second, Ink::Third, Ink::Label][i % 4] } else { INKS[i % 4] };
    let finite = |p: &&[f64; 2]| p.iter().all(|v| v.is_finite());
    let all = || dots.iter().chain(lines.iter().flat_map(|l| &l.points)).filter(finite);
    let ((left, right), (low, high)) = (around(all().map(|p| p[0]), 0.03), around(all().map(|p| p[1]), 0.05));
    let named: Vec<(usize, &Trace)> = lines.iter().enumerate().filter(|(_, l)| !l.name.is_empty()).collect();
    let (legend, lowest) = legend(&named.iter().map(|(_, l)| l.name.clone()).collect::<Vec<_>>(), wide);
    let top = if named.is_empty() { 24.0 } else { lowest + 35.0 };
    let scale = Scale::new(low, high, top, 250.0);
    let bottom = scale.bottom;
    let below = Across { low: left, high: right, from: scale.margin, to: wide };
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    for ((at, name), (i, l)) in legend.into_iter().zip(&named) {
        shapes.push(line(at, at + Point::new(18.0, 0.0), 2.0, l.dashed, ink(*i)));
        shapes.push(text(at + Point::new(24.0, 0.0), true, Ink::Number, name));
    }
    shapes.push(text(Point::new(0.0, top - 14.0), true, Ink::Label, cut(up, SMALL, wide)));
    scale.draw(shapes, wide);
    below.draw(shapes, Some(top), bottom, wide, across);
    // Dots at the same place are drawn once, and say how many they are.
    let mut places: std::collections::BTreeMap<(i32, i32), (usize, [f64; 2])> = std::collections::BTreeMap::new();
    for p in dots.iter().filter(finite) {
        let at = Point::new(below.x(p[0]), scale.y(p[1]));
        places.entry(((at.x * 2.0).round() as i32, (at.y * 2.0).round() as i32)).or_insert((0, *p)).0 += 1;
    }
    for (rows, p) in places.values() {
        let at = Point::new(below.x(p[0]), scale.y(p[1]));
        shapes.push(Shape::Oval { centre: at, radii: Point::new(2.5, 2.5), fill: Ink::Bar, line: Ink::Bar, width: 0.0 });
        let more = if *rows > 1 { format!(" ({rows} rows)") } else { String::new() };
        out.spots.push(Spot { at: Rect::around(at, Point::new(8.0, 8.0)), says: format!("{}, {}{more}", number(p[0], digits), number(p[1], digits)) });
    }
    for (i, l) in lines.iter().enumerate() {
        let points: Vec<[f64; 2]> = l.points.iter().filter(finite).copied().collect();
        let places: Vec<Point> = points.iter().map(|p| Point::new(below.x(p[0]), scale.y(p[1]))).collect();
        if places.len() > 1 {
            shapes.push(Shape::Line { points: places.clone(), width: 2.0, dashed: l.dashed, ink: ink(i) });
        }
        // Dots are easier to point at than lines, so they come first.
        if dots.is_empty() {
            let every = (points.len() / 40).max(1);
            let name = if l.name.is_empty() { up } else { l.name.as_str() };
            out.spots.extend(
                places
                    .iter()
                    .zip(&points)
                    .step_by(every)
                    .map(|(at, p)| Spot { at: Rect::around(*at, Point::new(12.0, 12.0)), says: format!("{name}: {} at {}", number(p[1], digits), number(p[0], digits)) }),
            );
        }
    }
    out
}

fn draw_spread(across: &str, range: [f64; 2], counts: &[u32], normal: Option<[f64; 2]>, wide: f32, digits: usize) -> Drawn {
    const TOP: f32 = 24.0;
    let all: u32 = counts.iter().sum();
    let step = (range[1] - range[0]) / counts.len().max(1) as f64;
    let density = |v: f64| normal.filter(|n| n[1] > 0.0).map_or(0.0, |[mean, spread]| (-((v - mean) / spread).powi(2) / 2.0).exp() / (spread * std::f64::consts::TAU.sqrt()) * step * f64::from(all));
    let most = f64::from(counts.iter().copied().max().unwrap_or(1).max(1)).max(normal.map_or(0.0, |[mean, _]| density(mean.clamp(range[0], range[1]))));
    let scale = Scale::new(0.0, most * 1.04, TOP, 170.0);
    let bottom = scale.bottom;
    let (low, high) = if range[1] > range[0] { (range[0], range[1]) } else { (range[0] - 0.5, range[0] + 0.5) };
    let below = Across { low, high, from: scale.margin + 4.0, to: wide - 4.0 };
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    shapes.push(text(Point::new(0.0, 7.0), true, Ink::Label, "Rows"));
    scale.draw(shapes, wide);
    below.draw(shapes, None, bottom, wide, across);
    let each = (below.to - below.from) / counts.len().max(1) as f32;
    for (i, count) in counts.iter().enumerate() {
        let from = below.from + i as f32 * each;
        if *count > 0 {
            let high = scale.y(f64::from(*count)).min(bottom - 1.0);
            shapes.push(Shape::Box { rect: Rect { min: Point::new(from + 0.75, high), max: Point::new(from + each - 0.75, bottom) }, corner: 1.0, fill: Ink::Bar, line: Ink::Bar });
        }
        let at = |i: usize| low + (high - low) * i as f64 / counts.len() as f64;
        let says = format!("{} to {}: {}", number(at(i), digits), number(at(i + 1), digits), mimamsa_data::count(*count as usize, "row", "rows"));
        out.spots.push(Spot { at: Rect { min: Point::new(from, TOP), max: Point::new(from + each, bottom) }, says });
    }
    shapes.push(line(Point::new(scale.margin, bottom), Point::new(wide, bottom), 1.0, false, Ink::Label));
    if normal.is_some_and(|n| n[1] > 0.0) {
        let points = (0..=80).map(|i| low + (high - low) * f64::from(i) / 80.0).map(|v| Point::new(below.x(v), scale.y(density(v)))).collect();
        shapes.push(Shape::Line { points, width: 2.0, dashed: false, ink: Ink::Second });
    }
    out
}

fn draw_intervals(across: &str, points: &[(String, f64, [f64; 2])], limit: Option<f64>, wide: f32, digits: usize) -> Drawn {
    let points: Vec<&(String, f64, [f64; 2])> = points.iter().filter(|(_, v, _)| v.is_finite()).take(MOST).collect();
    let names = points.iter().map(|(name, ..)| width(name, SMALL)).fold(0.0, f32::max).min(wide * 0.4).ceil();
    let values = points.iter().flat_map(|(_, v, ends)| [*v, ends[0], ends[1]]).chain(limit);
    let (low, high) = around(values, 0.04);
    let below = Across { low, high, from: names + 16.0, to: wide };
    let bottom = points.len() as f32 * STEP + 4.0;
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    below.draw(shapes, Some(0.0), bottom, wide, across);
    if let Some(limit) = limit {
        shapes.push(line(Point::new(below.x(limit), 0.0), Point::new(below.x(limit), bottom), 1.0, true, Ink::Mark));
    }
    for (i, (name, value, ends)) in points.iter().enumerate() {
        let y = (i as f32 + 0.5) * STEP + 2.0;
        shapes.push(text(Point::new(0.0, y), true, Ink::Label, cut(name, SMALL, names + 1.0)));
        let mut says = format!("{name}: {}", number(*value, digits));
        if ends.iter().all(|v| v.is_finite()) {
            shapes.push(line(Point::new(below.x(ends[0]), y), Point::new(below.x(ends[1]), y), 2.0, false, Ink::Bar));
            says += &format!(" ({} to {})", number(ends[0], digits), number(ends[1], digits));
        }
        shapes.push(dot(Point::new(below.x(*value), y)));
        out.spots.push(Spot { at: Rect { min: Point::new(0.0, y - STEP / 2.0), max: Point::new(wide, y + STEP / 2.0) }, says });
    }
    out
}

fn draw_boxes(across: &str, boxes: &[Boxed], wide: f32, digits: usize) -> Drawn {
    const EACH: f32 = 30.0;
    const HALF: f32 = 9.0;
    let boxes = &boxes[..boxes.len().min(MOST)];
    let names = boxes.iter().map(|b| width(&b.name, SMALL)).fold(0.0, f32::max).min(wide * 0.4).ceil();
    let (low, high) = around(boxes.iter().flat_map(|b| b.five.iter().chain(&b.beyond).copied()), 0.04);
    let below = Across { low, high, from: if names > 0.0 { names + 16.0 } else { 8.0 }, to: wide - 4.0 };
    let bottom = boxes.len() as f32 * EACH + 4.0;
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    below.draw(shapes, Some(0.0), bottom, wide, across);
    for (i, b) in boxes.iter().enumerate() {
        let y = (i as f32 + 0.5) * EACH + 2.0;
        shapes.push(text(Point::new(0.0, y), true, Ink::Label, cut(&b.name, SMALL, names + 1.0)));
        let [least, lower, middle, upper, most] = b.five.map(|v| below.x(v));
        for (from, to) in [(least, lower), (upper, most)] {
            shapes.push(line(Point::new(from, y), Point::new(to, y), 1.5, false, Ink::Bar));
        }
        for end in [least, most] {
            shapes.push(line(Point::new(end, y - 5.0), Point::new(end, y + 5.0), 1.5, false, Ink::Bar));
        }
        let rect = Rect { min: Point::new(lower, y - HALF), max: Point::new(upper.max(lower + 1.0), y + HALF) };
        shapes.push(Shape::Box { rect, corner: 2.0, fill: Ink::Bar, line: Ink::Bar });
        shapes.push(line(Point::new(middle, y - HALF), Point::new(middle, y + HALF), 2.0, false, Ink::Paper));
        for v in &b.beyond {
            shapes.push(Shape::Oval { centre: Point::new(below.x(*v), y), radii: Point::new(2.0, 2.0), fill: Ink::Bar, line: Ink::Bar, width: 0.0 });
        }
        let said = b.five.map(|v| number(v, digits));
        let name = if b.name.is_empty() { String::new() } else { format!("{}: ", b.name) };
        let says = format!("{name}median {}, half of all from {} to {}, mean {}", said[2], said[1], said[3], number(b.mean, digits));
        out.spots.push(Spot { at: Rect { min: Point::new(0.0, y - EACH / 2.0), max: Point::new(wide, y + EACH / 2.0) }, says });
    }
    out
}

/// More lines than this can't be told apart.
pub(crate) const LINES: usize = 4;

fn draw_profile(across: &str, up: &str, names: &[String], lines: &[Trace], wide: f32, digits: usize) -> Drawn {
    const INKS: [Ink; LINES] = [Ink::Bar, Ink::Second, Ink::Third, Ink::Label];
    let lines = &lines[..lines.len().min(LINES)];
    let (low, high) = around(lines.iter().flat_map(|l| &l.points).map(|p| p[1]), 0.1);
    let named: Vec<String> = lines.iter().filter(|l| !l.name.is_empty()).map(|l| l.name.clone()).collect();
    let (legend, lowest) = legend(&named, wide);
    let top = if named.is_empty() { 24.0 } else { lowest + 35.0 };
    let scale = Scale::new(low, high, top, 210.0);
    let bottom = scale.bottom;
    let apart = (wide - scale.margin) / names.len().max(1) as f32;
    let x = |at: f64| scale.margin + (at as f32 + 0.5) * apart;
    let mut out = Drawn { size: Point::new(wide, bottom + 44.0), ..Drawn::default() };
    let shapes = &mut out.picture.shapes;
    for ((at, name), ink) in legend.into_iter().zip(INKS) {
        shapes.push(line(at, at + Point::new(18.0, 0.0), 2.0, false, ink));
        shapes.push(text(at + Point::new(24.0, 0.0), true, Ink::Number, name));
    }
    shapes.push(text(Point::new(0.0, top - 14.0), true, Ink::Label, cut(up, SMALL, wide)));
    scale.draw(shapes, wide);
    // Long names are cut, and if there are many, only some of them are there.
    let every = (34.0 / apart.max(1.0)).ceil().max(1.0) as usize;
    for (i, name) in names.iter().enumerate().step_by(every) {
        let (at, full) = (x(i as f64), width(name, SMALL));
        let room = (apart * every as f32 - 6.0).min(2.0 * (wide - at));
        if full <= room || room >= 24.0 {
            shapes.push(text(Point::new(at, bottom + 12.0), false, Ink::Label, cut(name, SMALL, room)));
        }
    }
    shapes.push(text(Point::new((scale.margin + wide) / 2.0, bottom + 32.0), false, Ink::Label, cut(across, SMALL, wide - scale.margin)));
    for (l, ink) in lines.iter().zip(INKS) {
        let places: Vec<Point> = l.points.iter().map(|p| Point::new(x(p[0]), scale.y(p[1]))).collect();
        if places.len() > 1 {
            shapes.push(Shape::Line { points: places.clone(), width: 2.0, dashed: l.dashed, ink });
        }
        for (at, p) in places.iter().zip(&l.points) {
            shapes.push(Shape::Oval { centre: *at, radii: Point::new(4.0, 4.0), fill: ink, line: Ink::Paper, width: 1.5 });
            let name = names.get(p[0] as usize).map_or("", String::as_str);
            let of = if l.name.is_empty() { String::new() } else { format!("{}, ", l.name) };
            out.spots.push(Spot { at: Rect::around(*at, Point::new(18.0, 18.0)), says: format!("{of}{name}: {}", number(p[1], digits)) });
        }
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
    fn what_has_no_value_is_left_out() {
        let plot = |dots, lines| Chart::Plot { title: "P".into(), across: "A".into(), up: "B".into(), dots, lines };
        let line = |points| Trace::new("L", points);
        let gaps = plot(vec![[1.0, 2.0], [f64::NAN, 1.0]], vec![line(vec![[0.0, 1.0], [0.5, f64::NAN]]), line(vec![[f64::INFINITY, 0.0]])]);
        assert_eq!(gaps.whole(), Some(plot(vec![[1.0, 2.0]], vec![line(vec![[0.0, 1.0]])])));
        assert_eq!(plot(vec![[f64::NAN, 1.0]], Vec::new()).whole(), None);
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
                names: vec!["Switching costs −1 SD".into(), "Switching costs at the mean".into(), "Switching costs +1 SD".into()],
                lines: vec![[[-1.0, -0.5], [1.0, 0.5]]; 3],
            },
            Chart::Slopes { title: "T".into(), across: "SAT".into(), up: "LOY".into(), names: vec!["New at 0".into(), "New at 1".into()], lines: vec![[[-1.0, -0.5], [1.0, 0.5]]; 2] },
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
            Chart::Plot {
                title: "P".into(),
                across: "What a very long name of a variable stands for, which doesn't fit".into(),
                up: "LOY".into(),
                dots: vec![[1.0, 2.0], [1.0, 2.0], [7.0, 5.0], [f64::NAN, 1.0]],
                lines: vec![Trace::new("CE-FDH", vec![[1.0, 2.0], [7.0, 2.0], [7.0, 5.0]]), Trace::dashed("CR-FDH", vec![[1.0, 2.5], [7.0, 5.5]])],
            },
            Chart::Plot { title: "P".into(), across: "A".into(), up: "B".into(), dots: Vec::new(), lines: vec![Trace::new("", vec![[0.0, 0.0], [1.0, 1.0]])] },
            Chart::Plot { title: "P".into(), across: "A".into(), up: "B".into(), dots: vec![[3.0, 3.0]], lines: Vec::new() },
            Chart::Spread { title: "S".into(), across: "Income".into(), range: [12000.0, 250_000.0], counts: vec![3, 9, 0, 1], normal: Some([60_000.0, 20_000.0]) },
            Chart::Spread { title: "S".into(), across: "Income".into(), range: [3.0, 3.0], counts: vec![3], normal: None },
            Chart::Intervals {
                title: "I".into(),
                across: "Mean".into(),
                points: vec![("Region: a very long name of a place that nobody knows about".into(), 2.0, [1.5, 2.5]), ("B".into(), 1.0, [f64::NAN; 2])],
                limit: Some(0.0),
            },
            Chart::Boxes {
                title: "B".into(),
                across: "Income".into(),
                boxes: vec![
                    Boxed { name: "North".into(), five: [1.0, 2.0, 3.0, 4.0, 7.0], mean: 3.2, beyond: vec![11.0, 12.5] },
                    Boxed { name: "A place with a very long name that nobody knows about at all".into(), five: [2.0; 5], mean: 2.0, beyond: Vec::new() },
                ],
            },
            Chart::Boxes { title: "B".into(), across: "Income".into(), boxes: vec![Boxed { five: [1.0, 2.0, 3.0, 4.0, 7.0], mean: 3.2, ..Boxed::default() }] },
            Chart::Profile {
                title: "P".into(),
                across: "Region".into(),
                up: "Mean of LOY".into(),
                names: (0..40).map(|i| format!("A long name {i}")).collect(),
                lines: vec![Trace::new("New customers", (0..40).map(|i| [f64::from(i), f64::from(i % 7)]).collect()), Trace::new("Returning", vec![[3.0, 2.0]])],
            },
            Chart::Profile { title: "P".into(), across: "Time".into(), up: "Mean".into(), names: vec!["Before".into(), "After".into()], lines: vec![Trace::new("", vec![[0.0, 1.0], [1.0, 1.0]])] },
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
