//! Where everything in a model is on the canvas. Lengths are in points, as on
//! a screen that isn't zoomed.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::picture::{LINE, Numbers, SMALL, STRONG, width, wrapped};
use crate::{Construct, Kind, Measurement, Model, Moderation, Side};

/// A place on the canvas, or a distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Point {
    /// To the right.
    pub x: f32,
    /// Downwards.
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// On a whole number, as places are kept.
    pub fn rounded(self) -> Self {
        // Adding zero turns -0 into 0.
        Self::new(self.x.round() + 0.0, self.y.round() + 0.0)
    }

    pub fn between(self, other: Self, part: f32) -> Self {
        self + (other - self) * part
    }
}

impl std::ops::Add for Point {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f32> for Point {
    type Output = Self;
    fn mul(self, n: f32) -> Self {
        Self::new(self.x * n, self.y * n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: Point,
    pub max: Point,
}

impl Rect {
    /// Holds nothing yet.
    pub const NOTHING: Self = Self { min: Point::new(f32::INFINITY, f32::INFINITY), max: Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY) };

    pub fn around(centre: Point, size: Point) -> Self {
        Self { min: centre - size * 0.5, max: centre + size * 0.5 }
    }

    pub fn centre(self) -> Point {
        self.min.between(self.max, 0.5)
    }

    pub fn size(self) -> Point {
        self.max - self.min
    }

    pub fn is_empty(self) -> bool {
        self.min.x > self.max.x
    }

    pub fn with(self, p: Point) -> Self {
        Self { min: Point::new(self.min.x.min(p.x), self.min.y.min(p.y)), max: Point::new(self.max.x.max(p.x), self.max.y.max(p.y)) }
    }

    pub fn and(self, other: Self) -> Self {
        if other.is_empty() { self } else { self.with(other.min).with(other.max) }
    }

    pub fn grown(self, by: f32) -> Self {
        Self { min: self.min - Point::new(by, by), max: self.max + Point::new(by, by) }
    }

    pub fn has(self, p: Point) -> bool {
        (self.min.x..=self.max.x).contains(&p.x) && (self.min.y..=self.max.y).contains(&p.y)
    }

    /// Whether a line goes through it.
    pub fn crossed(self, line: [Point; 2]) -> bool {
        let d = line[1] - line[0];
        let (mut first, mut last) = (0.0_f32, 1.0_f32);
        for (start, d, min, max) in [(line[0].x, d.x, self.min.x, self.max.x), (line[0].y, d.y, self.min.y, self.max.y)] {
            if d == 0.0 {
                if start < min || start > max {
                    return false;
                }
                continue;
            }
            let (a, b) = ((min - start) / d, (max - start) / d);
            (first, last) = (first.max(a.min(b)), last.min(a.max(b)));
        }
        first <= last
    }

    pub fn meets(self, other: Self) -> bool {
        self.min.x <= other.max.x && other.min.x <= self.max.x && self.min.y <= other.max.y && other.min.y <= self.max.y
    }
}

/// How high an indicator is.
const BOX: f32 = 22.0;
/// How wide one is, at least and at most.
const BOXES: std::ops::RangeInclusive<f32> = 48.0..=170.0;
/// Between two indicators.
const GAP: f32 = 6.0;
/// Between a construct and its indicators: room for an arrow with a number.
const AWAY: f32 = 46.0;

/// How far indicators are from their construct.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    beside: f32,
    above: f32,
}

impl Room {
    const USUAL: Self = Self { beside: AWAY, above: AWAY };

    /// Room for numbers this wide on the lines between them. Above and below a
    /// construct, those stand in two lines, next to each other near the
    /// indicators, where the arrows are far enough apart.
    fn holding(wide: f32) -> Self {
        Self { beside: AWAY.max(wide + 22.0), above: 106.0 }
    }
}

/// A construct's name takes several lines if it is longer than this.
const NAME: f32 = 116.0;
/// How far from the middle to the edge of the little circle of a product.
pub const NODE: f32 = 9.0;
/// The same of the circle that stands for an error.
pub const ERROR: f32 = 7.0;
/// Between such a circle and what it is the error of: room for an arrow.
const APART: f32 = 15.0;

/// Where a construct is, and how large.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub centre: Point,
    /// From the middle of the ellipse to its right end and its lower end.
    pub radii: Point,
    /// Its name, in lines.
    pub name: Vec<String>,
    /// Its indicators. None if they aren't drawn.
    pub boxes: Vec<Rect>,
    /// The line to each of them, from the ellipse to the box.
    pub arms: Vec<[Point; 2]>,
    /// The middle of the circle that stands for the error of each of them.
    /// None if the model has no errors.
    pub errors: Vec<Point>,
    /// The same for what paths leave unexplained of the construct.
    pub rest: Option<Point>,
}

impl Place {
    /// `errors` are drawn in covariance-based models.
    pub fn of(c: &Construct, errors: bool) -> Self {
        Self::with_room(c, errors, Room::USUAL)
    }

    fn with_room(c: &Construct, errors: bool, room: Room) -> Self {
        let name = wrapped(&c.name, STRONG, NAME);
        let wide = name.iter().map(|line| width(line, STRONG)).fold(0.0, f32::max);
        let radii = Point::new((wide * 0.5 + 18.0).max(44.0), (name.len() as f32 * LINE * 0.5 + 18.0).max(28.0)).rounded();
        let n = if c.folded { 0 } else { c.indicators.len() };
        let longest = c.indicators.iter().map(|i| width(&i.name, SMALL)).fold(0.0, f32::max);
        let size = Point::new((longest + 16.0).clamp(*BOXES.start(), *BOXES.end()).round(), BOX);
        let middle = (n.max(1) - 1) as f32 * 0.5;
        let row = |i: usize| match c.side {
            Side::Left => Point::new(-(radii.x + room.beside + size.x * 0.5), (i as f32 - middle) * (BOX + GAP)),
            Side::Right => Point::new(radii.x + room.beside + size.x * 0.5, (i as f32 - middle) * (BOX + GAP)),
            Side::Top => Point::new((i as f32 - middle) * (size.x + GAP), -(radii.y + room.above + BOX * 0.5)),
            Side::Bottom => Point::new((i as f32 - middle) * (size.x + GAP), radii.y + room.above + BOX * 0.5),
        };
        let mut place = Self { centre: c.at, radii, name, boxes: Vec::with_capacity(n), arms: Vec::with_capacity(n), errors: Vec::new(), rest: None };
        for (i, one) in c.indicators.iter().take(n).enumerate() {
            let mut at = one.at.unwrap_or_else(|| row(i));
            let half = size * 0.5;
            // In a row, all lines end on the side that faces the construct.
            let beside = match one.at {
                None => matches!(c.side, Side::Left | Side::Right),
                Some(_) => (at.x.abs() - radii.x) / half.x > (at.y.abs() - radii.y) / half.y,
            };
            if one.at.is_some() {
                let more = if beside { Point::new((room.beside - AWAY) * at.x.signum(), 0.0) } else { Point::new(0.0, (room.above - AWAY) * at.y.signum()) };
                at = at + more;
            }
            let near = c.at + if beside { Point::new(at.x - half.x * at.x.signum(), at.y) } else { Point::new(at.x, at.y - half.y * at.y.signum()) };
            place.boxes.push(Rect::around(c.at + at, size));
            place.arms.push([place.edge(near), near]);
            if errors && c.measurement == Measurement::Reflective {
                let far = APART + ERROR;
                let out = if beside { Point::new((half.x + far) * at.x.signum(), 0.0) } else { Point::new(0.0, (half.y + far) * at.y.signum()) };
                place.errors.push(c.at + at + out);
            }
        }
        place
    }

    /// The ellipse's box.
    pub fn oval(&self) -> Rect {
        Rect { min: self.centre - self.radii, max: self.centre + self.radii }
    }

    /// Its indicators, their errors and its own one.
    fn small(&self) -> impl Iterator<Item = Rect> {
        self.boxes.iter().copied().chain(self.errors.iter().chain(&self.rest).map(|e| circle(*e)))
    }

    /// Adds the circle for what paths leave unexplained. It is above, unless
    /// the indicators are there.
    pub(crate) fn with_rest(mut self, c: &Construct) -> Self {
        let away = self.radii.y + APART + ERROR;
        self.rest = Some(self.centre + Point::new(0.0, if c.side == Side::Top && !c.folded { away } else { -away }));
        self
    }

    /// The construct with its indicators.
    pub fn whole(&self) -> Rect {
        let all = self.boxes.iter().fold(self.oval(), |all, b| all.and(*b));
        self.errors.iter().chain(&self.rest).fold(all, |all, e| all.and(circle(*e)))
    }

    /// Where a line to an indicator's error begins, and which way is out there.
    fn end(&self, i: usize) -> Option<(Point, Point)> {
        let (rect, arm) = (self.boxes.get(i)?, self.arms.get(i)?);
        let d = rect.centre() - arm[1];
        let out = d * (1.0 / d.length().max(0.01));
        Some((self.errors.get(i).map_or(rect.centre() + d, |e| *e + out * ERROR), out))
    }

    /// Where a line from the middle to this point leaves the ellipse.
    pub fn edge(&self, towards: Point) -> Point {
        let d = towards - self.centre;
        let far = (d.x / self.radii.x).hypot(d.y / self.radii.y);
        if far > 0.0 { self.centre + d * (1.0 / far) } else { self.centre }
    }

    /// A line as it would be if the ellipse, and a little room around it,
    /// were a circle of size 1 in the middle of the canvas.
    pub(crate) fn scaled(&self, line: &[Point; 2]) -> [Point; 2] {
        line.map(|p| Point::new((p.x - self.centre.x) / (self.radii.x + 10.0), (p.y - self.centre.y) / (self.radii.y + 10.0)))
    }

    /// Whether this point is on the ellipse, or this near to it.
    pub fn has(&self, p: Point, near: f32) -> bool {
        let d = p - self.centre;
        (d.x / (self.radii.x + near)).hypot(d.y / (self.radii.y + near)) <= 1.0
    }
}

/// The box of an error's circle.
pub(crate) fn circle(at: Point) -> Rect {
    Rect::around(at, Point::new(ERROR * 2.0, ERROR * 2.0))
}

/// Where everything in a model is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// In the order of the constructs.
    pub constructs: Vec<Place>,
    /// The lines of the paths, from ellipse to ellipse.
    pub paths: Vec<Vec<Point>>,
    /// For each moderation, the middle of its little circle, and the line
    /// from the moderator to it. A quadratic effect has none.
    pub moderations: Vec<(Point, Vec<Point>)>,
    pub covariances: Vec<Vec<Point>>,
    /// From error to error. Nothing for indicators that aren't drawn.
    pub error_covariances: Vec<Vec<Point>>,
    pub notes: Vec<Rect>,
}

/// The size that a note's letters and its edge need.
pub(crate) const NOTE: f32 = 220.0;
pub(crate) const EDGE: f32 = 8.0;

impl Model {
    pub fn places(&self) -> Places {
        self.places_in(Room::USUAL)
    }

    /// The same with everything farther apart, so that wide numbers have room
    /// on the lines to the indicators.
    pub(crate) fn places_with(&self, numbers: &Numbers) -> Places {
        let wide = numbers.arms.iter().flatten().map(|n| width(n, SMALL)).fold(0.0, f32::max);
        if !numbers.spread || wide <= AWAY {
            return self.places();
        }
        let room = Room::holding(wide);
        let mut m = self.clone();
        // Indicators between two constructs need more room between these.
        let drawn = |c: &&Construct| !c.folded && !c.indicators.is_empty();
        let others = |c: &Construct, side: Side, there: fn(f32) -> bool| c.side == side && self.constructs.iter().any(|o| there(o.at.x - c.at.x));
        let between = self.constructs.iter().filter(drawn).any(|c| others(c, Side::Left, |d| d < -1.0) || others(c, Side::Right, |d| d > 1.0));
        let stacked = self.constructs.iter().filter(drawn).any(|c| matches!(c.side, Side::Top | Side::Bottom));
        let by = Point::new(if between { 1.25 } else { 1.0 }, if stacked { 1.35 } else { 1.0 });
        let all = m.constructs.iter_mut().map(|c| &mut c.at).chain(m.paths.iter_mut().flat_map(|p| &mut p.bends)).chain(m.notes.iter_mut().map(|n| &mut n.at));
        all.for_each(|at| *at = Point::new(at.x * by.x, at.y * by.y));
        m.places_in(room)
    }

    fn places_in(&self, room: Room) -> Places {
        let errors = self.kind == Kind::CbSem;
        let of = |c: &Construct| {
            let place = Place::with_room(c, errors, room);
            if errors && self.is_explained(&c.name) { place.with_rest(c) } else { place }
        };
        let constructs: Vec<Place> = self.constructs.iter().map(of).collect();
        let place = |name: &str| self.constructs.iter().position(|c| c.name == name).map(|at| &constructs[at]);
        let paths: Vec<Vec<Point>> = self
            .paths
            .iter()
            .map(|p| {
                let (Some(from), Some(to)) = (place(&p.from), place(&p.to)) else { return Vec::new() };
                let start = from.edge(p.bends.first().copied().unwrap_or(to.centre));
                let end = to.edge(p.bends.last().copied().unwrap_or(from.centre));
                [start].into_iter().chain(p.bends.iter().copied()).chain([end]).collect()
            })
            .collect();
        let mut moderations: Vec<(Point, Vec<Point>)> = vec![Default::default(); self.moderations.len()];
        // Products of more constructs sit on the lines of those with fewer.
        let mut order: Vec<usize> = (0..self.moderations.len()).collect();
        order.sort_by_key(|&i| self.moderations[i].moderators.len());
        for i in order {
            let m = &self.moderations[i];
            let line = match self.below(m) {
                Some(under) => moderations[under].1.clone(),
                None => self.paths.iter().position(|p| p.from == m.from && p.to == m.to).map(|at| paths[at].clone()).unwrap_or_default(),
            };
            // Several on one line share it evenly.
            let beside: Vec<usize> = (0..self.moderations.len()).filter(|&o| self.on_same_line(m, &self.moderations[o])).collect();
            let nth = beside.iter().position(|&o| o == i).unwrap_or(0);
            let node = along(&line, (nth + 1) as f32 / (beside.len() + 1) as f32);
            let from = m.moderators.last().filter(|_| !m.is_square()).and_then(|name| place(name));
            let arm = from.map(|p| {
                let start = p.edge(node);
                let d = node - start;
                let long = d.length().max(0.01);
                vec![start, start + d * ((long - NODE).max(0.0) / long)]
            });
            moderations[i] = (node, arm.unwrap_or_default());
        }
        let small: Vec<Rect> = if self.covariances.is_empty() { Vec::new() } else { constructs.iter().flat_map(Place::small).collect() };
        let covariances = self
            .covariances
            .iter()
            .map(|c| match (place(&c.a), place(&c.b)) {
                (Some(a), Some(b)) => arc(a, b, &constructs, &small),
                _ => Vec::new(),
            })
            .collect();
        let end = |variable: &str| {
            let of = |(c, place): (&Construct, &Place)| place.end(c.indicators.iter().position(|i| i.name == variable)?);
            self.constructs.iter().zip(&constructs).find_map(of)
        };
        let error_covariances = self.error_covariances.iter().map(|c| end(&c.a).zip(end(&c.b)).map(|(a, b)| bow(a, b)).unwrap_or_default()).collect();
        let notes = self
            .notes
            .iter()
            .map(|n| {
                let lines = wrapped(&n.text, SMALL, NOTE);
                let wide = lines.iter().map(|l| width(l, SMALL)).fold(24.0, f32::max);
                Rect { min: n.at, max: n.at + Point::new(wide + 2.0 * EDGE, lines.len() as f32 * LINE + 2.0 * EDGE).rounded() }
            })
            .collect();
        Places { constructs, paths, moderations, covariances, error_covariances, notes }
    }

    /// The product without the last moderator, on whose line this one sits.
    fn below(&self, m: &Moderation) -> Option<usize> {
        let (_, fewer) = m.moderators.split_last()?;
        if fewer.is_empty() { None } else { self.moderations.iter().position(|o| o.from == m.from && o.to == m.to && o.moderators == fewer) }
    }

    fn on_same_line(&self, a: &Moderation, b: &Moderation) -> bool {
        let last = |m: &Moderation| m.moderators.len().saturating_sub(1);
        a.from == b.from && a.to == b.to && last(a) == last(b) && a.moderators[..last(a)] == b.moderators[..last(b)]
    }
}

/// How far bows go to the side, in the order in which they are tried.
const BENDS: [f32; 8] = [1.0, -1.0, 1.7, -1.7, 0.4, -0.4, 2.5, -2.5];

/// A bow from one construct to another. It goes around the other constructs, and
/// around `small` things, if it can: behind one, it would seem to end there.
fn arc(a: &Place, b: &Place, constructs: &[Place], small: &[Rect]) -> Vec<Point> {
    let d = b.centre - a.centre;
    let long = d.length().max(0.01);
    // To the side, so that it isn't mistaken for a path.
    let aside = Point::new(d.y, -d.x) * ((long * 0.44 + 52.0) / long);
    let (mut best, mut fewest) = (Vec::new(), usize::MAX);
    for bend in BENDS {
        let top = a.centre.between(b.centre, 0.5) + aside * bend;
        let line = curve(a.edge(top), top, b.edge(top));
        let room = line.iter().fold(Rect::NOTHING, |all, p| all.with(*p));
        let other = |c: &&Place| !std::ptr::eq(*c, a) && !std::ptr::eq(*c, b) && room.meets(c.oval());
        let behind = constructs.iter().filter(other).filter(|c| line.iter().any(|p| c.has(*p, 8.0))).count();
        let through = small.iter().filter(|r| room.meets(**r) && line.windows(2).any(|w| r.crossed([w[0], w[1]]))).count();
        // Behind a construct is worse than through some indicators.
        let bad = behind * 5 + through;
        if bad < fewest {
            (best, fewest) = (line, bad);
        }
        if bad == 0 {
            break;
        }
    }
    best
}

/// From one error to another, around what is between them. Both with the way out.
fn bow((a, out): (Point, Point), (b, other): (Point, Point)) -> Vec<Point> {
    let d = b - a;
    let long = d.length().max(0.01);
    // It leaves straight out, not through the errors beside it.
    let far = (long * 0.4 + 14.0).min(150.0);
    let aside = if (out + other).length() > 0.5 { Point::default() } else { Point::new(d.y, -d.x) * (far / long) };
    let (first, last) = (a + out * far + aside, b + other * far + aside);
    let point = |t: f32| a.between(first, t).between(first.between(last, t), t).between(first.between(last, t).between(last.between(b, t), t), t);
    (0..=24).map(|i| point(i as f32 / 24.0)).collect()
}

fn curve(from: Point, top: Point, to: Point) -> Vec<Point> {
    let point = |t: f32| from.between(top, t).between(top.between(to, t), t);
    (0..=24).map(|i| point(i as f32 / 24.0)).collect()
}

/// The point after this part of a line.
pub fn along(line: &[Point], part: f32) -> Point {
    let whole: f32 = line.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let mut left = whole * part;
    for w in line.windows(2) {
        let long = (w[1] - w[0]).length();
        if long >= left && long > 0.0 {
            return w[0].between(w[1], left / long);
        }
        left -= long;
    }
    line.last().copied().unwrap_or_default()
}

/// How far a point is from a line.
pub fn distance(line: &[Point], p: Point) -> f32 {
    let to = |a: Point, b: Point| {
        let d = b - a;
        let long = d.x * d.x + d.y * d.y;
        let part = if long > 0.0 { (((p.x - a.x) * d.x + (p.y - a.y) * d.y) / long).clamp(0.0, 1.0) } else { 0.0 };
        (p - a.between(b, part)).length()
    };
    line.windows(2).map(|w| to(w[0], w[1])).fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Indicator, Path};

    fn construct(name: &str, x: f32, y: f32, n: usize, side: Side) -> Construct {
        Construct { name: name.into(), at: Point::new(x, y), side, indicators: (1..=n).map(|i| Indicator { name: format!("{name}{i}"), at: None }).collect(), ..Construct::default() }
    }

    #[test]
    fn indicators_stand_in_a_row_on_their_side() {
        for side in Side::ALL {
            let p = Place::of(&construct("SAT", 100.0, 50.0, 3, side), false);
            let (first, last) = (p.boxes[0].centre() - p.centre, p.boxes[2].centre() - p.centre);
            match side {
                Side::Left => assert!(first.x < -p.radii.x && first.x == last.x && first.y == -last.y),
                Side::Right => assert!(first.x > p.radii.x && first.x == last.x && first.y < last.y),
                Side::Top => assert!(first.y < -p.radii.y && first.y == last.y && first.x == -last.x),
                Side::Bottom => assert!(first.y > p.radii.y && first.y == last.y && first.x < last.x),
            }
            assert!(p.boxes.windows(2).all(|w| !w[0].meets(w[1])), "they don't touch");
            assert!(p.arms.iter().zip(&p.boxes).all(|(arm, b)| b.grown(0.01).has(arm[1]) && !b.has(arm[0])));
            assert!(p.boxes.iter().all(|b| p.whole().has(b.min) && p.whole().has(b.max) && !b.meets(p.oval())));
        }
        let mut c = construct("SAT", 0.0, 0.0, 3, Side::Left);
        c.indicators[1].at = Some(Point::new(-10.0, 200.0));
        let p = Place::of(&c, false);
        assert_eq!((p.boxes[1].centre(), p.arms[1][1]), (Point::new(-10.0, 200.0), Point::new(-10.0, 189.0)));
        c.folded = true;
        assert!(Place::of(&c, false).boxes.is_empty());
    }

    #[test]
    fn errors_stand_outside() {
        let mut m = Model { kind: Kind::CbSem, constructs: vec![construct("A", 0.0, 0.0, 3, Side::Left), construct("B", 300.0, 0.0, 2, Side::Top)], ..Model::default() };
        m.connect("A", "B").unwrap();
        m.covary_errors("A1", "A3").unwrap();
        m.covary_errors("A1", "B1").unwrap();
        let p = m.places();
        let [a, b] = &p.constructs[..] else { panic!() };
        assert!(a.errors.iter().zip(&a.boxes).all(|(e, b)| e.x < b.min.x - ERROR && e.y == b.centre().y) && a.rest.is_none());
        assert!(b.errors.iter().zip(&b.boxes).all(|(e, b)| e.y < b.min.y - ERROR && e.x == b.centre().x));
        assert!(b.rest.unwrap().y > b.radii.y, "its indicators are above");
        assert!(a.whole().has(a.errors[2]) && b.whole().has(b.rest.unwrap()));
        // The line goes around the error between the two.
        assert!(distance(&p.error_covariances[0], a.errors[1]) > ERROR, "{:?}", p.error_covariances[0]);
        assert!([a.errors[1], a.errors[2], b.errors[1]].iter().all(|e| distance(&p.error_covariances[1], *e) > ERROR), "{:?}", p.error_covariances[1]);
        m.constructs[0].measurement = Measurement::Formative;
        m.constructs[1].folded = true;
        let p = m.places();
        assert!(p.constructs[0].errors.is_empty() && p.error_covariances[1].is_empty() && !p.error_covariances[0].is_empty());
        m.kind = Kind::PlsSem;
        assert!(m.places().constructs.iter().all(|c| c.errors.is_empty() && c.rest.is_none()));
    }

    #[test]
    fn a_long_name_makes_a_larger_construct() {
        let (short, long) = (Place::of(&construct("A", 0.0, 0.0, 0, Side::Left), false), Place::of(&construct("Satisfaction with the service in the shop", 0.0, 0.0, 0, Side::Left), false));
        assert!(long.name.len() > 1 && long.radii.y > short.radii.y && long.radii.x > short.radii.x);
        assert!(long.radii.x < 90.0, "but not without end: {:?}", long.radii);
    }

    #[test]
    fn lines_end_at_the_edges() {
        let mut m = Model { constructs: vec![construct("A", 0.0, 0.0, 0, Side::Left), construct("B", 300.0, 0.0, 0, Side::Left), construct("M", 150.0, 200.0, 0, Side::Left)], ..Model::default() };
        m.paths = vec![Path { from: "A".into(), to: "B".into(), ..Path::default() }, Path { from: "A".into(), to: "M".into(), bends: vec![Point::new(0.0, 200.0)], ..Path::default() }];
        m.moderate("A", "B", &["M".into()]).unwrap();
        let p = m.places();
        let near = |a: Point, b: Point| assert!((a - b).length() < 0.01, "{a:?} {b:?}");
        near(p.paths[0][0], Point::new(44.0, 0.0));
        near(p.paths[0][1], Point::new(256.0, 0.0));
        near(p.paths[1][0], Point::new(0.0, 28.0));
        near(p.paths[1][2], Point::new(106.0, 200.0));
        let (node, arm) = &p.moderations[0];
        near(*node, Point::new(150.0, 0.0));
        near(arm[0], Point::new(150.0, 172.0));
        near(arm[1], Point::new(150.0, NODE));
        // Another one on the same path, and one on top of the first.
        m.moderate("A", "B", &["A".into()]).unwrap();
        let p = m.places();
        near(p.moderations[0].0, Point::new(114.667, 0.0));
        near(p.moderations[1].0, Point::new(185.333, 0.0));
        assert!(p.moderations[1].1.is_empty());
    }

    #[test]
    fn a_bow_goes_around_what_is_between() {
        let mut m = Model { constructs: vec![construct("A", 0.0, 0.0, 0, Side::Left), construct("B", 400.0, 0.0, 0, Side::Left)], ..Model::default() };
        m.covariances = vec![crate::Covariance { a: "A".into(), b: "B".into() }];
        let top = |m: &Model| along(&m.places().covariances[0], 0.5);
        let free = top(&m);
        assert!(free.y < -60.0, "{free:?}");
        // To the other side if something is in the way, and back if it leaves.
        m.constructs.push(construct("C", free.x, free.y, 0, Side::Left));
        assert!((top(&m).y + free.y).abs() < 0.01, "{:?}", top(&m));
        m.constructs[2].at.y = free.y - 200.0;
        assert_eq!(top(&m), free);
        // Around both, where there is something on either side.
        m.constructs[2].at.y = free.y;
        m.constructs.push(construct("D", free.x, -free.y, 0, Side::Left));
        let p = m.places();
        assert!(p.covariances[0].iter().all(|at| !p.constructs[2].has(*at, 0.0) && !p.constructs[3].has(*at, 0.0)));
    }

    #[test]
    fn points_and_distances_on_a_line() {
        let line = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0)];
        assert_eq!((along(&line, 0.25), along(&line, 0.75), along(&line, 1.0), along(&[], 0.5)), (Point::new(5.0, 0.0), Point::new(10.0, 5.0), Point::new(10.0, 10.0), Point::default()));
        assert_eq!((distance(&line, Point::new(5.0, 3.0)), distance(&line, Point::new(14.0, 13.0))), (3.0, 5.0));
        let one = Rect::around(Point::default(), Point::new(10.0, 4.0));
        let crossed = |a: (f32, f32), b: (f32, f32)| one.crossed([Point::new(a.0, a.1), Point::new(b.0, b.1)]);
        assert!(crossed((-20.0, 0.0), (20.0, 0.0)) && crossed((0.0, 0.0), (1.0, 1.0)) && crossed((-9.0, -5.0), (9.0, 5.0)));
        assert!(!crossed((-20.0, 3.0), (20.0, 3.0)) && !crossed((-20.0, 0.0), (-6.0, 0.0)) && !crossed((-6.0, 0.0), (-4.0, 9.0)));
        assert_eq!(distance(&[], Point::default()), f32::INFINITY);
        assert_eq!(Rect::NOTHING.and(Rect::around(Point::default(), Point::new(2.0, 2.0))).size(), Point::new(2.0, 2.0));
    }
}
