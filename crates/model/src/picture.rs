//! What a model looks like, as simple shapes. The window paints them, and
//! images are made from them.

use std::fmt::Write as _;

use crate::{Construct, Measurement, Model, Point, Rect};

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
pub(crate) const SMALL: f32 = 12.0;
/// From one line of text to the next.
pub(crate) const LINE: f32 = 16.0;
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
pub(crate) fn width(text: &str, size: f32) -> f32 {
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
fn cut(text: &str, size: f32, most: f32) -> String {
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
        let places = self.places();
        let mut shapes = Vec::new();
        for (c, place) in self.constructs.iter().zip(&places.constructs) {
            for arm in &place.arms {
                let [start, end] = if c.measurement == Measurement::Reflective { *arm } else { [arm[1], arm[0]] };
                arrow(&mut shapes, vec![start, end], 1.0, false, Ink::Arm);
            }
        }
        for line in places.covariances.iter().filter(|l| l.len() > 1) {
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
        for (c, place) in self.constructs.iter().zip(&places.constructs) {
            shapes.push(Shape::Oval { centre: place.centre, radii: place.radii, fill: Ink::ConstructFill, line: Ink::ConstructLine, width: 1.5 });
            let top = place.centre.y - (place.name.len() as f32 - 1.0) * LINE * 0.5;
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

    /// The room everything takes.
    pub fn bounds(&self) -> Rect {
        let p = self.places();
        let boxes = p.constructs.iter().map(crate::Place::whole).chain(p.notes.iter().copied());
        let lines = p.paths.iter().chain(&p.covariances).chain(p.moderations.iter().map(|(_, l)| l)).flatten();
        lines.fold(boxes.fold(Rect::NOTHING, Rect::and), |all, at| all.with(*at))
    }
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
    use crate::{Note, tests::survey};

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
}
