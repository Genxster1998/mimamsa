//! What a model looks like, as simple shapes. The window paints them, and
//! images are made from them.

use std::fmt::Write as _;

use crate::{Construct, Measurement, Model, Point, Rect, along};

/// What a colour is for. Which one it is depends on the theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ink {
    Paper,
    ConstructFill,
    ConstructLine,
    ConstructText,
    IndicatorFill,
    IndicatorLine,
    IndicatorText,
    /// Between a construct and its indicators.
    Arm,
    Path,
    /// Moderators and covariances.
    Beside,
    NoteFill,
    NoteText,
    /// Something is wrong with it.
    Wrong,
    /// Results, on a model and in charts.
    Number,
    /// What a chart's numbers are about.
    Label,
    Grid,
    Bar,
    /// The bars of a second and a third group beside those of the first.
    Second,
    Third,
    /// A line in a chart that says where something is.
    Mark,
    /// Three lines in a chart, from low to high.
    Low,
    Middle,
    High,
}

/// Results to write on a model, in the order of its parts. Nothing is written
/// where a text is empty or missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Numbers {
    /// Under the names of the constructs.
    pub constructs: Vec<String>,
    pub paths: Vec<String>,
    pub moderations: Vec<String>,
    /// For each construct, beside the lines to its indicators.
    pub arms: Vec<Vec<String>>,
    pub covariances: Vec<String>,
    pub error_covariances: Vec<String>,
    /// For each construct, beside the errors of its indicators.
    pub errors: Vec<Vec<String>>,
    /// Beside the constructs' own errors.
    pub rests: Vec<String>,
    /// Draws everything farther apart if that gives wide numbers room. Only
    /// for pictures that nobody presses on, as it isn't where `places` says.
    pub spread: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Line {
        points: Vec<Point>,
        width: f32,
        dashed: bool,
        ink: Ink,
    },
    /// The filled tip of an arrow, which points from the second place to the first.
    Tip {
        at: Point,
        from: Point,
        ink: Ink,
    },
    Oval {
        centre: Point,
        radii: Point,
        fill: Ink,
        line: Ink,
        width: f32,
    },
    Box {
        rect: Rect,
        corner: f32,
        fill: Ink,
        line: Ink,
    },
    /// One line of text. Its middle is at `at`, or its left end if it is `left`.
    Text {
        at: Point,
        size: f32,
        strong: bool,
        left: bool,
        ink: Ink,
        text: String,
    },
}

/// The sizes of letters: construct names, and all others.
pub(crate) const STRONG: f32 = 13.0;
pub const SMALL: f32 = 12.0;
/// From one line of text to the next.
pub(crate) const LINE: f32 = 16.0;
/// The same where a number on an arrow takes two lines.
const CLOSE: f32 = 13.0;
/// How long and how wide the tip of an arrow is.
pub const TIP: [f32; 2] = [9.0, 7.0];
/// How far the middle of a capital letter is above the line it stands on, for
/// letters of size 1.
const CAPITALS: f32 = 0.364;

/// Inter's widths of the characters from the space to the tilde, in
/// thousandths of the letters' size.
const WIDTHS: [u16; 95] = [
    281, 288, 466, 633, 642, 982, 644, 300, 365, 365, 501, 662, 288, 460, 288, 360, 631, 407, 610, 618, 646, 593, 620, 566, 619, 620, 288, 302, 662, 662, 662, 511, 966, 690, 654, 730, 722, 601, 590,
    746, 743, 269, 571, 672, 565, 903, 753, 765, 639, 765, 644, 642, 646, 744, 690, 985, 682, 679, 629, 365, 360, 365, 471, 456, 323, 562, 612, 571, 612, 583, 370, 613, 591, 242, 242, 549, 242, 876,
    591, 600, 612, 612, 376, 528, 327, 591, 562, 818, 546, 562, 552, 426, 333, 426, 662,
];

/// About how wide text is. Always the same, with or without a window.
pub fn width(text: &str, size: f32) -> f32 {
    let one = |c: char| match c as u32 {
        code @ 32..=126 => f32::from(WIDTHS[code as usize - 32]) / 1000.0,
        // Chinese, Japanese and Korean characters are as wide as high.
        0x1100..=0x11ff | 0x2e80..=0xd7ff | 0xf900..=0xfaff | 0xff00..=0xff60 | 0x1f300..=0x3ffff => 1.0,
        _ => 0.64,
    };
    // The bold letters are a little wider.
    text.chars().map(one).sum::<f32>() * size * if size == STRONG { 1.04 } else { 1.0 }
}

/// Text in lines that aren't wider than this, if its words allow that.
pub fn wrapped(text: &str, size: f32, most: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.lines() {
        let mut line = String::new();
        for word in part.split_whitespace() {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && width(&longer, size) > most {
                lines.push(std::mem::replace(&mut line, cut(word, size, most)));
            } else {
                line = if line.is_empty() { cut(word, size, most) } else { longer };
            }
        }
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Text that is no wider than this. What is too much is left out at its end.
pub fn cut(text: &str, size: f32, most: f32) -> String {
    if width(text, size) <= most {
        return text.into();
    }
    let mut short = String::new();
    for c in text.chars() {
        short.push(c);
        if width(&short, size) + size * 0.95 > most {
            break;
        }
    }
    short + "…"
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub shapes: Vec<Shape>,
}

impl Model {
    /// What it looks like. Says of which indicators something is wrong.
    pub fn picture(&self, wrong: &dyn Fn(&Construct, &str) -> bool) -> Picture {
        self.picture_with(wrong, &Numbers::default())
    }

    /// The same with results on it.
    pub fn picture_with(&self, wrong: &dyn Fn(&Construct, &str) -> bool, numbers: &Numbers) -> Picture {
        let places = self.places_with(numbers);
        let mut shapes = Vec::new();
        for (c, place) in self.constructs.iter().zip(&places.constructs) {
            for arm in &place.arms {
                let [start, end] = if c.measurement == Measurement::Reflective { *arm } else { [arm[1], arm[0]] };
                arrow(&mut shapes, vec![start, end], 1.0, false, Ink::Arm);
            }
            // Errors point to what they are of.
            let near = |e: &Point, rect: &Rect| {
                let d = rect.centre() - *e;
                let half = rect.size() * 0.5;
                if d.x.abs() > d.y.abs() { Point::new(d.x - half.x * d.x.signum(), 0.0) } else { Point::new(0.0, d.y - half.y * d.y.signum()) }
            };
            for (e, d) in place.errors.iter().zip(&place.boxes).map(|(e, rect)| (e, near(e, rect))).chain(place.rest.iter().map(|e| (e, near(e, &place.oval())))) {
                let start = *e + d * (crate::ERROR / d.length().max(0.01));
                arrow(&mut shapes, vec![start, *e + d], 1.0, false, Ink::Arm);
                shapes.push(Shape::Oval { centre: *e, radii: Point::new(crate::ERROR, crate::ERROR), fill: Ink::Paper, line: Ink::Arm, width: 1.0 });
            }
        }
        for line in places.covariances.iter().chain(&places.error_covariances).filter(|l| l.len() > 1) {
            arrow(&mut shapes, line.clone(), 1.25, true, Ink::Beside);
            shapes.push(Shape::Tip { at: line[0], from: line[1], ink: Ink::Beside });
        }
        for line in places.paths.iter().filter(|l| l.len() > 1) {
            arrow(&mut shapes, line.clone(), 1.5, false, Ink::Path);
        }
        for (_, line) in places.moderations.iter().filter(|(_, l)| l.len() > 1) {
            arrow(&mut shapes, line.clone(), 1.25, true, Ink::Beside);
        }
        for (m, (node, _)) in self.moderations.iter().zip(&places.moderations) {
            shapes.push(Shape::Oval { centre: *node, radii: Point::new(crate::NODE, crate::NODE), fill: Ink::Paper, line: Ink::Beside, width: 1.25 });
            shapes.push(Shape::Text { at: *node, size: SMALL, strong: true, left: false, ink: Ink::Beside, text: if m.is_square() { "x²" } else { "×" }.into() });
        }
        self.write_on_lines(&mut shapes, &places, numbers);
        for (at, (c, place)) in self.constructs.iter().zip(&places.constructs).enumerate() {
            shapes.push(Shape::Oval { centre: place.centre, radii: place.radii, fill: Ink::ConstructFill, line: Ink::ConstructLine, width: 1.5 });
            let number = numbers.constructs.get(at).filter(|n| !n.is_empty());
            let lines = place.name.len() + usize::from(number.is_some());
            let top = place.centre.y - (lines as f32 - 1.0) * LINE * 0.5;
            if let Some(number) = number {
                let at = Point::new(place.centre.x, top + place.name.len() as f32 * LINE);
                shapes.push(Shape::Text { at, size: SMALL, strong: false, left: false, ink: Ink::Number, text: number.clone() });
            }
            for (i, line) in place.name.iter().enumerate() {
                let at = Point::new(place.centre.x, top + i as f32 * LINE);
                shapes.push(Shape::Text { at, size: STRONG, strong: true, left: false, ink: Ink::ConstructText, text: line.clone() });
            }
            for (one, rect) in c.indicators.iter().zip(&place.boxes) {
                let wrong = wrong(c, &one.name);
                let (line, ink) = if wrong { (Ink::Wrong, Ink::Wrong) } else { (Ink::IndicatorLine, Ink::IndicatorText) };
                shapes.push(Shape::Box { rect: *rect, corner: 3.0, fill: Ink::IndicatorFill, line });
                shapes.push(Shape::Text { at: rect.centre(), size: SMALL, strong: false, left: false, ink, text: cut(&one.name, SMALL, rect.size().x - 10.0) });
            }
        }
        for (n, rect) in self.notes.iter().zip(&places.notes) {
            shapes.push(Shape::Box { rect: *rect, corner: 4.0, fill: Ink::NoteFill, line: Ink::NoteFill });
            for (i, line) in wrapped(&n.text, SMALL, crate::place::NOTE).into_iter().enumerate() {
                let at = rect.min + Point::new(crate::place::EDGE, crate::place::EDGE + (i as f32 + 0.5) * LINE);
                shapes.push(Shape::Text { at, size: SMALL, strong: false, left: true, ink: Ink::NoteText, text: line });
            }
        }
        Picture { shapes }
    }

    /// Writes results on the lines, where they don't cover each other.
    fn write_on_lines(&self, shapes: &mut Vec<Shape>, places: &crate::Places, numbers: &Numbers) {
        let mut taken: Vec<Rect> = places.constructs.iter().flat_map(|p| std::iter::once(p.oval()).chain(p.boxes.iter().copied())).collect();
        taken.extend(places.constructs.iter().flat_map(|p| p.errors.iter().chain(&p.rest)).map(|e| crate::place::circle(*e)));
        taken.extend(places.moderations.iter().map(|(node, _)| Rect::around(*node, Point::new(crate::NODE * 2.0 + 4.0, crate::NODE * 2.0 + 4.0))));
        let beside = self.beside_errors(places, numbers);
        taken.extend(beside.iter().map(|(at, text)| Rect::around(*at, Point::new(width(text, SMALL), CLOSE))));
        // The tips of the arrows are to be seen, too.
        let tip = |at: Point, from: Point| {
            let d = from - at;
            Rect::around(at + d * (TIP[0] * 0.5 / d.length().max(TIP[0])), Point::new(TIP[1], TIP[1]))
        };
        for (c, place) in self.constructs.iter().zip(&places.constructs) {
            let out = c.measurement == Measurement::Reflective;
            taken.extend(place.arms.iter().map(|[start, end]| if out { tip(*end, *start) } else { tip(*start, *end) }));
        }
        let lines = places.paths.iter().chain(places.moderations.iter().map(|(_, line)| line));
        taken.extend(lines.filter(|l| l.len() > 1).map(|l| tip(l[l.len() - 1], l[l.len() - 2])));
        let none = String::new();
        let arms = places.constructs.iter().enumerate().flat_map(|(c, place)| place.arms.iter().enumerate().map(move |(i, arm)| (c, i, arm)));
        // Above and below a construct, arrows are too close to each other for
        // a number with something beside it. There it stands in two lines.
        let narrow = |c: usize, i: usize, arm: &[Point; 2]| (places.constructs[c].boxes[i].centre().x - arm[1].x).abs() < 0.5;
        let arms = arms.map(|(c, i, arm)| (arm.to_vec(), numbers.arms.get(c).and_then(|a| a.get(i)), narrow(c, i, arm)));
        // Copulas have no place of their own, only their sign.
        let signed = |(i, p): (usize, &crate::Path)| match (numbers.paths.get(i).map_or("", String::as_str), p.copula) {
            (number, false) => number.to_string(),
            ("", true) => "GC".into(),
            (number, true) => format!("{number} GC"),
        };
        let signed: Vec<String> = self.paths.iter().enumerate().map(signed).collect();
        let paths = places.paths.iter().zip(&signed).map(|(line, text)| (line.clone(), Some(text), false));
        let others = places.moderations.iter().enumerate().map(|(i, (_, line))| (line.clone(), numbers.moderations.get(i), false));
        let bows = places.covariances.iter().zip(numbers.covariances.iter().map(Some).chain(std::iter::repeat(None)));
        let bows = bows.chain(places.error_covariances.iter().zip(numbers.error_covariances.iter().map(Some).chain(std::iter::repeat(None))));
        for (line, text, narrow) in arms.chain(paths).chain(others).chain(bows.map(|(line, text)| (line.clone(), text, false))) {
            let text = text.unwrap_or(&none);
            if text.is_empty() || line.len() < 2 {
                continue;
            }
            let rows: Vec<&str> = match text.find(" (") {
                Some(at) if narrow => vec![&text[..at], &text[at + 1..]],
                _ => vec![text],
            };
            let size = Point::new(rows.iter().map(|r| width(r, SMALL)).fold(0.0, f32::max) + 2.0, CLOSE * rows.len() as f32 + 1.0);
            // From the middle outwards. If a wide number finds no room on the
            // line, it stands above or below, as far off as a moderator's sign needs.
            // In two lines, from the indicator back to the construct.
            let double = rows.len() > 1;
            let parts = (0..=32).map(move |n| match (double, n % 2 == 0) {
                (true, _) => 0.82 - 0.02 * n as f32,
                (_, true) => 0.5 + 0.01 * n as f32,
                _ => 0.49 - 0.01 * n as f32,
            });
            let d = along(&line, 0.55) - along(&line, 0.45);
            let up = Point::new(d.y, -d.x) * (if d.x < 0.0 { -1.0 } else { 1.0 } / d.length().max(0.01));
            let off = up * (crate::NODE + 3.0 + (size.x * up.x.abs() + size.y * up.y.abs()) / 2.0);
            let sides = [Point::default(), off, off * -1.0];
            let mut spots = sides.into_iter().flat_map(|side| parts.clone().map(move |part| (part, side))).map(|(part, side)| Rect::around(along(&line, part) + side, size));
            let place = spots.find(|s| !taken.iter().any(|t| t.meets(*s))).unwrap_or_else(|| Rect::around(along(&line, 0.5), size));
            taken.push(place);
            shapes.push(Shape::Box { rect: place, corner: 2.0, fill: Ink::Paper, line: Ink::Paper });
            let first = place.centre().y - (rows.len() as f32 - 1.0) * CLOSE * 0.5;
            for (i, row) in rows.into_iter().enumerate() {
                let at = Point::new(place.centre().x, first + i as f32 * CLOSE);
                shapes.push(Shape::Text { at, size: SMALL, strong: false, left: false, ink: Ink::Number, text: row.into() });
            }
        }
        for (at, text) in beside {
            shapes.push(Shape::Text { at, size: SMALL, strong: false, left: false, ink: Ink::Number, text: text.clone() });
        }
    }

    /// The texts beside the circles of errors, and where their middles are.
    fn beside_errors<'a>(&self, places: &crate::Places, numbers: &'a Numbers) -> Vec<(Point, &'a String)> {
        let out = |from: Point, e: Point, text: &String| {
            let d = e - from;
            let half = Point::new(width(text, SMALL) * 0.5, LINE * 0.5 - 2.0);
            e + if d.x.abs() > d.y.abs() { Point::new((crate::ERROR + 4.0 + half.x) * d.x.signum(), 0.0) } else { Point::new(0.0, (crate::ERROR + 3.0 + half.y) * d.y.signum()) }
        };
        let mut all = Vec::new();
        for (at, place) in places.constructs.iter().enumerate() {
            for ((e, rect), text) in place.errors.iter().zip(&place.boxes).zip(numbers.errors.get(at).into_iter().flatten()) {
                all.push((out(rect.centre(), *e, text), text));
            }
            if let Some((e, text)) = place.rest.zip(numbers.rests.get(at)) {
                // Beside it, as paths often come from above.
                all.push((e + Point::new(crate::ERROR + 4.0 + width(text, SMALL) * 0.5, 0.0), text));
            }
        }
        all.retain(|(_, text)| !text.is_empty());
        all
    }

    /// The room everything takes.
    pub fn bounds(&self) -> Rect {
        bounds_of(&self.places())
    }

    /// The same with these numbers, which may stand farther out.
    pub fn bounds_with(&self, numbers: &Numbers) -> Rect {
        let places = self.places_with(numbers);
        self.beside_errors(&places, numbers).iter().fold(bounds_of(&places), |all, (at, text)| all.and(Rect::around(*at, Point::new(width(text, SMALL), LINE))))
    }
}

fn bounds_of(p: &crate::Places) -> Rect {
    let boxes = p.constructs.iter().map(crate::Place::whole).chain(p.notes.iter().copied());
    let lines = p.paths.iter().chain(&p.covariances).chain(&p.error_covariances).chain(p.moderations.iter().map(|(_, l)| l)).flatten();
    lines.fold(boxes.fold(Rect::NOTHING, Rect::and), |all, at| all.with(*at))
}

/// A line with a tip at its end.
fn arrow(shapes: &mut Vec<Shape>, mut points: Vec<Point>, width: f32, dashed: bool, ink: Ink) {
    let n = points.len();
    let (at, from) = (points[n - 1], points[n - 2]);
    // The line ends inside the tip, which would otherwise look blunt.
    let d = from - at;
    points[n - 1] = at + d * (TIP[0] * 0.6 / d.length().max(TIP[0]));
    shapes.push(Shape::Line { points, width, dashed, ink });
    shapes.push(Shape::Tip { at, from, ink });
}

/// The three corners of an arrow's tip.
pub fn tip(at: Point, from: Point) -> [Point; 3] {
    let d = from - at;
    let d = d * (1.0 / d.length().max(0.01));
    let (back, aside) = (at + d * TIP[0], Point::new(-d.y, d.x) * (TIP[1] * 0.5));
    [at, back + aside, back - aside]
}

/// The colours on white paper, for images and reports.
pub fn light(ink: Ink) -> [u8; 3] {
    match ink {
        Ink::Paper => [0xff, 0xff, 0xff],
        Ink::ConstructFill => [0xdf, 0xea, 0xfd],
        Ink::ConstructLine => [0x25, 0x63, 0xeb],
        Ink::ConstructText => [0x14, 0x1c, 0x2e],
        Ink::IndicatorFill => [0xff, 0xff, 0xff],
        Ink::IndicatorLine => [0x9a, 0xa0, 0xad],
        Ink::IndicatorText => [0x2a, 0x2e, 0x37],
        Ink::Arm => [0x8a, 0x90, 0x9d],
        Ink::Path => [0x2f, 0x34, 0x40],
        Ink::Beside => [0x7a, 0x3f, 0xb8],
        Ink::NoteFill => [0xfb, 0xf1, 0xcf],
        Ink::NoteText => [0x4a, 0x40, 0x20],
        Ink::Wrong => [0xc0, 0x2a, 0x2a],
        Ink::Number => [0x14, 0x17, 0x1f],
        Ink::Label => [0x5b, 0x61, 0x6e],
        Ink::Grid => [0xe3, 0xe5, 0xea],
        Ink::Bar => [0x2a, 0x78, 0xd6],
        // Chosen so that people who are colour-blind can tell them apart as well.
        Ink::Second => [0xe0, 0x6a, 0x2b],
        Ink::Third => [0x7e, 0x1b, 0x3c],
        Ink::Mark => [0x2a, 0x2e, 0x37],
        Ink::Low => [0x55, 0x98, 0xe7],
        Ink::Middle => [0x1f, 0x62, 0xb8],
        Ink::High => [0x0d, 0x2f, 0x5e],
    }
}

impl Picture {
    /// The picture as an SVG file, with this much around it.
    pub fn svg(&self, room: Rect, white: bool) -> String {
        let colour = |ink: Ink| {
            let [r, g, b] = light(ink);
            format!("#{r:02x}{g:02x}{b:02x}")
        };
        let size = room.size();
        let n = |v: f32| ((v * 100.0).round() / 100.0 + 0.0).to_string();
        let place = |p: &Point| format!("{},{}", n(p.x), n(p.y));
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{x} {y} {w} {h}\" font-family=\"Inter, 'Helvetica Neue', Arial, sans-serif\">\n",
            w = n(size.x),
            h = n(size.y),
            x = n(room.min.x),
            y = n(room.min.y)
        );
        if white {
            let _ = writeln!(out, "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>", n(room.min.x), n(room.min.y), n(size.x), n(size.y));
        }
        for shape in &self.shapes {
            // Writing into a text can't fail.
            let _ = match shape {
                Shape::Line { points, width, dashed, ink } => {
                    let dashes = if *dashed { " stroke-dasharray=\"5 4\"" } else { "" };
                    let points: Vec<String> = points.iter().map(place).collect();
                    writeln!(out, "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\"{dashes}/>", points.join(" "), colour(*ink), n(*width))
                }
                Shape::Tip { at, from, ink } => writeln!(out, "<polygon points=\"{}\" fill=\"{}\"/>", tip(*at, *from).iter().map(place).collect::<Vec<_>>().join(" "), colour(*ink)),
                Shape::Oval { centre, radii, fill, line, width } => writeln!(
                    out,
                    "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>",
                    n(centre.x),
                    n(centre.y),
                    n(radii.x),
                    n(radii.y),
                    colour(*fill),
                    colour(*line),
                    n(*width)
                ),
                Shape::Box { rect, corner, fill, line } => {
                    let size = rect.size();
                    writeln!(
                        out,
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\" stroke=\"{}\"/>",
                        n(rect.min.x),
                        n(rect.min.y),
                        n(size.x),
                        n(size.y),
                        n(*corner),
                        colour(*fill),
                        colour(*line)
                    )
                }
                Shape::Text { at, size, strong, left, ink, text } => {
                    let anchor = if *left { "" } else { " text-anchor=\"middle\"" };
                    let weight = if *strong { " font-weight=\"600\"" } else { "" };
                    writeln!(out, "<text x=\"{}\" y=\"{}\" font-size=\"{}\"{weight}{anchor} fill=\"{}\">{}</text>", n(at.x), n(at.y + size * CAPITALS), n(*size), colour(*ink), escaped(text))
                }
            };
        }
        out + "</svg>\n"
    }
}

fn escaped(text: &str) -> String {
    // Other control characters aren't allowed in such a file at all.
    text.chars().filter(|c| !c.is_control()).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, Note, tests::survey};

    #[test]
    fn text_goes_into_lines() {
        assert_eq!(wrapped("Satisfaction with the service", STRONG, 100.0), ["Satisfaction", "with the", "service"]);
        assert_eq!(wrapped("a\n\nb", SMALL, 100.0), ["a", "", "b"]);
        assert_eq!(wrapped("", SMALL, 100.0), [""]);
        let long = wrapped("Donaudampfschifffahrtsgesellschaft", SMALL, 80.0);
        assert!(long.len() == 1 && long[0].ends_with('…') && width(&long[0], SMALL) <= 82.0, "{long:?}");
        assert!(width("満足度", SMALL) > width("abc", SMALL));
    }

    #[test]
    fn an_image_holds_everything() {
        let mut m = survey();
        m.arrange();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        m.notes.push(Note { text: "Pilot <2026> & more".into(), at: Point::new(-400.0, -300.0) });
        let room = m.bounds().grown(16.0);
        let svg = m.picture(&|_, name| name == "LOY4").svg(room, true);
        assert!(svg.starts_with("<svg ") && svg.ends_with("</svg>\n"));
        // White, the indicators and the note.
        assert_eq!((svg.matches("<ellipse").count(), svg.matches("<rect").count()), (6 + 1, 1 + 20 + 1));
        // Each arrow has a tip: 20 indicators, 7 paths and the moderator.
        assert_eq!((svg.matches("<polygon").count(), svg.matches("stroke-dasharray").count()), (20 + 7 + 1, 1));
        assert!(svg.contains("Pilot &lt;2026&gt; &amp; more") && svg.contains(">QUAL</text>") && svg.contains(">×</text>"));
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
        let bad = light(Ink::Wrong);
        assert_eq!(svg.matches(&format!("#{:02x}{:02x}{:02x}", bad[0], bad[1], bad[2])).count(), 2, "its edge and its name");
    }

    #[test]
    fn results_are_written_where_there_is_room() {
        let mut m = survey();
        m.arrange();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        for (chance, kind) in [("", Kind::PlsSem), (" (0.000)", Kind::PlsSem), (" (0.000)", Kind::CbSem)] {
            m.set_kind(kind);
            m.arrange();
            let numbers = Numbers {
                constructs: vec![String::new(), String::new(), "0.242".into(), "0.439".into()],
                paths: (0..m.paths.len()).map(|i| format!("0.{i}00{chance}")).collect(),
                moderations: vec![format!("-0.157{chance}")],
                arms: m.constructs.iter().map(|c| vec![format!("0.900{chance}"); c.indicators.len()]).collect(),
                spread: true,
                ..Numbers::default()
            };
            let places = m.places_with(&numbers);
            let shapes = m.picture_with(&|_, _| false, &numbers).shapes;
            let written: Vec<&str> = shapes.iter().filter_map(|s| if let Shape::Text { ink: Ink::Number, text, .. } = s { Some(text.as_str()) } else { None }).collect();
            // Of the 20 indicators, 12 are above or below their construct.
            assert_eq!(written.len(), 20 + if chance.is_empty() { 0 } else { 12 } + 7 + 1 + 2);
            assert!(written.contains(&numbers.moderations[0].as_str()) && written.contains(&"0.439"));
            // What is written on lines covers neither the constructs, nor the
            // moderator's sign, nor each other.
            let boxes: Vec<Rect> = shapes.iter().filter_map(|s| if let Shape::Box { rect, fill: Ink::Paper, .. } = s { Some(*rect) } else { None }).collect();
            let sign = Rect::around(places.moderations[0].0, Point::new(crate::NODE * 2.0, crate::NODE * 2.0));
            for (i, a) in boxes.iter().enumerate() {
                assert!(!boxes[..i].iter().any(|b| b.meets(*a)) && !places.constructs.iter().any(|p| p.oval().meets(*a)) && !sign.meets(*a), "number {i}{chance}");
                assert!(!places.constructs.iter().flat_map(|p| &p.boxes).any(|b| b.meets(*a)), "number {i}{chance} is behind an indicator");
            }
            // Those of the indicators stand on their own arrows.
            let arms = places.constructs.iter().flat_map(|p| &p.arms);
            assert!(arms.zip(&boxes).all(|(arm, b)| b.grown(-4.0).crossed(*arm)), "{kind:?}{chance}");
        }
    }

    #[test]
    fn formative_arrows_point_the_other_way() {
        let mut m = survey();
        let tips = |m: &Model| m.picture(&|_, _| false).shapes.into_iter().filter_map(|s| if let Shape::Tip { at, ink: Ink::Arm, .. } = s { Some(at) } else { None }).collect::<Vec<_>>();
        let before = tips(&m);
        m.constructs[0].measurement = Measurement::Formative;
        let after = tips(&m);
        let place = &m.places().constructs[0];
        assert!((0..4).all(|i| before[i] == place.arms[i][1] && after[i] == place.arms[i][0]));
        assert_eq!(before[4..], after[4..]);
    }

    #[test]
    fn errors_are_drawn_for_covariance_based_models() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        m.arrange();
        m.covary_errors("QUAL1", "QUAL2").unwrap();
        let svg = |m: &Model| m.picture(&|_, _| false).svg(m.bounds().grown(16.0), true);
        // A circle for each of 20 indicators and each explained construct.
        let explained = m.constructs.iter().filter(|c| m.is_explained(&c.name)).count();
        assert_eq!(svg(&m).matches("<ellipse").count(), 6 + 20 + explained);
        let numbers = Numbers {
            error_covariances: vec!["0.12".into()],
            errors: m.constructs.iter().map(|c| vec!["0.345".into(); c.indicators.len()]).collect(),
            rests: vec!["0.678".into(); 6],
            ..Numbers::default()
        };
        let shapes = m.picture_with(&|_, _| false, &numbers).shapes;
        let written: Vec<Rect> =
            shapes.iter().filter_map(|s| if let Shape::Text { ink: Ink::Number, at, text, .. } = s { Some(Rect::around(*at, Point::new(width(text, SMALL), 10.0))) } else { None }).collect();
        assert_eq!(written.len(), 1 + 20 + explained);
        assert!((1..written.len()).all(|i| !written[..i].iter().any(|b| b.meets(written[i]))), "no number covers another");
        let (all, more) = (m.bounds(), m.bounds_with(&numbers));
        assert!(more.size().x > all.size().x, "numbers stand farther out than the circles");
        m.set_kind(Kind::PlsSem);
        assert_eq!(svg(&m).matches("<ellipse").count(), 6);
    }
}
