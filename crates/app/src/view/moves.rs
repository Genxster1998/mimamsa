//! Finding, moving and lining up things on the canvas of a model. None of this
//! needs a window.

use egui::{Pos2, vec2};
use mimamsa_model::{Constraint, Covariance, ERROR, Ends, ErrorCovariance, Kind, Model, Moderation, One, Param, Parts, Place, Places, Point, Rect, along, distance};
use serde_json::{Value, json};

/// What the window shows of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub room: egui::Rect,
    /// What is in the middle of it.
    pub centre: Point,
    pub zoom: f32,
}

impl View {
    /// From the canvas to the screen.
    pub fn shown(&self, p: Point) -> Pos2 {
        let d = (p - self.centre) * self.zoom;
        self.room.center() + vec2(d.x, d.y)
    }

    pub fn shown_rect(&self, r: Rect) -> egui::Rect {
        egui::Rect::from_min_max(self.shown(r.min), self.shown(r.max))
    }

    /// From the screen to the canvas.
    pub fn at(&self, p: Pos2) -> Point {
        let d = p - self.room.center();
        self.centre + Point::new(d.x, d.y) * (1.0 / self.zoom)
    }

    /// Larger or smaller, while this place on the screen stays where it is.
    pub fn zoomed(self, zoom: f32, around: Pos2) -> Self {
        let kept = self.at(around);
        let new = Self { zoom, ..self };
        Self { centre: new.centre + kept - new.at(around), ..new }
    }

    /// Moved as far as the pointer went.
    pub fn panned(self, by: egui::Vec2) -> Self {
        Self { centre: self.centre - Point::new(by.x, by.y) * (1.0 / self.zoom), ..self }
    }

    /// All of this, but nothing larger than it usually is.
    pub fn of_all(room: egui::Rect, all: Rect) -> Self {
        if all.is_empty() {
            return Self { room, centre: Point::default(), zoom: 1.0 };
        }
        let size = all.grown(EDGE).size();
        let zoom = (room.width() / size.x).min(room.height() / size.y).clamp(*crate::board::ZOOM.start(), 1.0);
        Self { room, centre: all.centre(), zoom }
    }
}

/// The room left around a model when all of it is shown.
const EDGE: f32 = 36.0;

/// Something on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hit {
    Construct(String),
    Indicator(One),
    Path(Ends),
    /// A bend of a selected path, by its number.
    Bend(Ends, usize),
    Moderation(Moderation),
    Covariance(Covariance),
    ErrorCovariance(ErrorCovariance),
    Note(usize),
}

impl Hit {
    /// The construct it is, or belongs to.
    pub fn construct(&self) -> Option<&str> {
        match self {
            Self::Construct(name) => Some(name),
            Self::Indicator(one) => Some(&one.construct),
            _ => None,
        }
    }

    pub fn is_in(&self, parts: &Parts) -> bool {
        match self {
            Self::Construct(c) => parts.constructs.contains(c),
            Self::Indicator(i) => parts.indicators.contains(i),
            Self::Path(p) | Self::Bend(p, _) => parts.paths.contains(p),
            Self::Moderation(m) => parts.moderations.contains(m),
            Self::Covariance(c) => parts.covariances.contains(c),
            Self::ErrorCovariance(c) => parts.error_covariances.contains(c),
            Self::Note(n) => parts.notes.contains(n),
        }
    }

    /// Selects it too, or not any more if it was.
    pub fn flip(&self, parts: &mut Parts) {
        fn flip<T: PartialEq + Clone>(all: &mut Vec<T>, one: &T) {
            match all.iter().position(|o| o == one) {
                Some(at) => drop(all.remove(at)),
                None => all.push(one.clone()),
            }
        }
        match self {
            Self::Construct(c) => flip(&mut parts.constructs, c),
            Self::Indicator(i) => flip(&mut parts.indicators, i),
            Self::Path(p) | Self::Bend(p, _) => flip(&mut parts.paths, p),
            Self::Moderation(m) => flip(&mut parts.moderations, m),
            Self::Covariance(c) => flip(&mut parts.covariances, c),
            Self::ErrorCovariance(c) => flip(&mut parts.error_covariances, c),
            Self::Note(n) => flip(&mut parts.notes, n),
        }
    }

    pub fn alone(&self) -> Parts {
        let mut parts = Parts::default();
        self.flip(&mut parts);
        parts
    }
}

/// What is at this place. `near` is how far beside a line still counts.
pub(super) fn hit(m: &Model, places: &Places, picked: &Parts, at: Point, near: f32) -> Option<Hit> {
    for ends in &picked.paths {
        let bends = m.path(&ends.from, &ends.to).map(|p| p.bends.as_slice()).unwrap_or_default();
        if let Some(n) = bends.iter().position(|b| (*b - at).length() <= near * 1.4) {
            return Some(Hit::Bend(ends.clone(), n));
        }
    }
    if let Some(n) = places.notes.iter().rposition(|r| r.has(at)) {
        return Some(Hit::Note(n + 1));
    }
    for (c, place) in m.constructs.iter().zip(&places.constructs).rev() {
        // An error is a part of what it is the error of.
        let on = |e: &Point| (*e - at).length() <= ERROR + near * 0.5;
        if let Some(i) = place.boxes.iter().position(|b| b.has(at)).or_else(|| place.errors.iter().position(on)) {
            return Some(Hit::Indicator(One { construct: c.name.clone(), indicator: c.indicators[i].name.clone() }));
        }
        if place.has(at, 0.0) || place.rest.as_ref().is_some_and(on) {
            return Some(Hit::Construct(c.name.clone()));
        }
    }
    if let Some(n) = places.moderations.iter().position(|(node, _)| (*node - at).length() <= mimamsa_model::NODE + near * 0.5) {
        return Some(Hit::Moderation(m.moderations[n].clone()));
    }
    let nearest = |lines: &mut dyn Iterator<Item = &Vec<Point>>| lines.map(|l| distance(l, at)).enumerate().filter(|(_, d)| *d <= near).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n);
    if let Some(n) = nearest(&mut places.paths.iter()) {
        return Some(Hit::Path(Ends { from: m.paths[n].from.clone(), to: m.paths[n].to.clone() }));
    }
    if let Some(n) = nearest(&mut places.moderations.iter().map(|(_, l)| l)) {
        return Some(Hit::Moderation(m.moderations[n].clone()));
    }
    if let Some(n) = nearest(&mut places.covariances.iter()) {
        return Some(Hit::Covariance(m.covariances[n].clone()));
    }
    nearest(&mut places.error_covariances.iter()).map(|n| Hit::ErrorCovariance(m.error_covariances[n].clone()))
}

/// The numbers that CB-SEM estimates for these parts. None for constructs, as
/// they have several.
pub(super) fn numbers_of(parts: &Parts) -> Vec<Param> {
    let paths = parts.paths.iter().map(|p| Param::Path { from: p.from.clone(), to: p.to.clone() });
    let loadings = parts.indicators.iter().map(|i| Param::Loading { construct: i.construct.clone(), indicator: i.indicator.clone() });
    let covariances = parts.covariances.iter().map(|c| Param::Covariance { a: c.a.clone(), b: c.b.clone() });
    let errors = parts.error_covariances.iter().map(|c| Param::ErrorCovariance { a: c.a.clone(), b: c.b.clone() });
    paths.chain(loadings).chain(covariances).chain(errors).collect()
}

/// A label that no number of the model has yet.
pub(super) fn new_label(m: &Model) -> String {
    let taken = |l: &String| m.constraints.iter().any(|c| c.label.as_ref() == Some(l));
    ('a'..='z').map(String::from).chain((1..).map(|n| format!("a{n}"))).find(|l| !taken(l)).unwrap_or_default()
}

/// What `constrain_model` needs to estimate these parts as equal. Nothing if
/// they already are, or if there is only one.
pub(super) fn equal(m: &Model, parts: &Parts) -> Option<Value> {
    let all = numbers_of(parts);
    if m.kind != Kind::CbSem || all.len() < 2 || all.len() < parts.len() {
        return None;
    }
    let label = |of: &Param| m.constraint(of).and_then(|c| c.label.clone());
    let first = label(&all[0]);
    if first.is_some() && all.iter().all(|of| label(of) == first) {
        return None;
    }
    let shared = all.iter().find_map(label).unwrap_or_else(|| new_label(m));
    let start = |of: &Param| m.constraint(of).and_then(|c| c.start);
    let constraints: Vec<Constraint> = all.into_iter().map(|of| Constraint { start: start(&of), of, fixed: None, label: Some(shared.clone()) }).collect();
    Some(json!({ "constraints": constraints }))
}

/// The pairs among these indicators whose errors don't covary yet.
pub(super) fn apart(m: &Model, parts: &Parts) -> Vec<ErrorCovariance> {
    if m.kind != Kind::CbSem || parts.len() > parts.indicators.len() {
        return Vec::new();
    }
    let mut names: Vec<&String> = parts.indicators.iter().map(|i| &i.indicator).collect();
    names.sort();
    names.dedup();
    let pairs = names.iter().enumerate().flat_map(|(n, a)| names[n + 1..].iter().map(move |b| ErrorCovariance { a: (*a).clone(), b: (*b).clone() }));
    pairs.filter(|p| !m.error_covariances.iter().any(|c| c.is_of(&p.a, &p.b))).collect()
}

/// What a frame that is drawn around things selects.
pub(super) fn inside(m: &Model, places: &Places, frame: Rect) -> Parts {
    let constructs: Vec<String> = m.constructs.iter().zip(&places.constructs).filter(|(_, p)| p.oval().meets(frame)).map(|(c, _)| c.name.clone()).collect();
    let mut parts = Parts { constructs, ..Parts::default() };
    parts.notes = places.notes.iter().enumerate().filter(|(_, r)| r.meets(frame)).map(|(n, _)| n + 1).collect();
    if parts.constructs.is_empty() {
        for (c, place) in m.constructs.iter().zip(&places.constructs) {
            let error = |i: usize| place.errors.get(i).is_some_and(|e| Rect::around(*e, Point::new(ERROR, ERROR)).meets(frame));
            let some = c.indicators.iter().zip(&place.boxes).enumerate().filter(|(i, (_, b))| b.meets(frame) || error(*i));
            parts.indicators.extend(some.map(|(_, (i, _))| One { construct: c.name.clone(), indicator: i.name.clone() }));
        }
    }
    parts
}

/// The model with these parts moved. Constructs take their indicators along,
/// and the bends of the paths between them.
pub(super) fn moved(m: &Model, parts: &Parts, by: Point) -> Model {
    let mut new = m.clone();
    let goes = |name: &String| parts.constructs.contains(name);
    for c in new.constructs.iter_mut().filter(|c| goes(&c.name)) {
        c.at = (c.at + by).rounded();
    }
    for p in new.paths.iter_mut().filter(|p| goes(&p.from) && goes(&p.to)) {
        p.bends.iter_mut().for_each(|b| *b = (*b + by).rounded());
    }
    for one in parts.indicators.iter().filter(|o| !goes(&o.construct)) {
        let Ok(at) = m.find(&one.construct) else { continue };
        let c = &m.constructs[at];
        let Some(i) = c.indicators.iter().position(|i| i.name == one.indicator) else { continue };
        if let Some(place) = Place::of(c, m.kind == Kind::CbSem).boxes.get(i) {
            new.constructs[at].indicators[i].at = Some((place.centre() + by - c.at).rounded());
        }
    }
    for n in &parts.notes {
        if let Some(note) = n.checked_sub(1).and_then(|n| new.notes.get_mut(n)) {
            note.at = (note.at + by).rounded();
        }
    }
    new
}

/// What `place_in_model` needs to turn one into the other, unless nothing moved.
pub(super) fn placement(old: &Model, new: &Model) -> Option<Value> {
    let mut all = json!({});
    let mut add = |key: &str, some: Vec<Value>| {
        if !some.is_empty() {
            all[key] = json!(some);
        }
    };
    let pairs = || old.constructs.iter().zip(&new.constructs);
    add("constructs", pairs().filter(|(a, b)| a.at != b.at).map(|(_, c)| json!({ "construct": c.name, "x": c.at.x, "y": c.at.y })).collect());
    let mut some = Vec::new();
    for (a, b) in pairs() {
        for (_, i) in a.indicators.iter().zip(&b.indicators).filter(|(a, b)| a.at != b.at) {
            some.push(json!({ "construct": b.name, "indicator": i.name, "at": i.at.map(|at| at + b.at) }));
        }
    }
    add("indicators", some);
    add("paths", old.paths.iter().zip(&new.paths).filter(|(a, b)| a.bends != b.bends).map(|(_, p)| json!({ "from": p.from, "to": p.to, "bends": p.bends })).collect());
    add("notes", old.notes.iter().zip(&new.notes).enumerate().filter(|(_, (a, b))| a.at != b.at).map(|(n, (_, b))| json!({ "note": n + 1, "x": b.at.x, "y": b.at.y })).collect());
    all.as_object().is_some_and(|a| !a.is_empty()).then_some(all)
}

/// How far things are really moved, so that they line up with others, and the
/// lines that show with what.
pub(super) fn lined_up(m: &Model, places: &Places, parts: &Parts, by: Point, near: f32) -> (Point, Vec<[Point; 2]>) {
    let (mut mine, mut others) = (Vec::new(), Vec::new());
    for (c, place) in m.constructs.iter().zip(&places.constructs) {
        if parts.constructs.contains(&c.name) {
            mine.push(c.at)
        } else {
            others.push(c.at)
        }
        if parts.constructs.is_empty() && parts.indicators.iter().any(|o| o.construct == c.name) {
            // Indicators line up with those beside them.
            others.clear();
            let picked = |name: &str| parts.indicators.iter().any(|o| o.construct == c.name && o.indicator == name);
            for (i, b) in c.indicators.iter().zip(&place.boxes) {
                if picked(&i.name) { mine.push(b.centre()) } else { others.push(b.centre()) }
            }
            break;
        }
    }
    line_up(&mine, &others, by, near)
}

/// The same for single points.
pub(super) fn line_up(mine: &[Point], others: &[Point], by: Point, near: f32) -> (Point, Vec<[Point; 2]>) {
    let closest = |of: fn(Point) -> f32, by: f32| {
        let pairs = mine.iter().flat_map(|a| others.iter().map(move |b| (*a, *b)));
        pairs.map(|(a, b)| (of(b) - of(a) - by, a, b)).filter(|(d, _, _)| d.abs() <= near).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
    };
    let (x, y) = (closest(|p| p.x, by.x), closest(|p| p.y, by.y));
    let by = Point::new(by.x + x.map_or(0.0, |x| x.0), by.y + y.map_or(0.0, |y| y.0));
    (by, x.into_iter().chain(y).map(|(_, a, b)| [a + by, b]).collect())
}

/// Between which bends a new one goes, if a path is pulled here.
pub(super) fn segment(line: &[Point], at: Point) -> usize {
    let far = |w: &[Point]| distance(w, at);
    line.windows(2).enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map_or(0, |(n, _)| n)
}

/// The bends of a path between these places with one of them moved. It goes
/// away if it is pulled back onto the line between its neighbours.
pub(super) fn bent(ends: [Point; 2], bends: &[Point], at: usize, new: bool, to: Point, near: f32) -> (Vec<Point>, bool) {
    let mut bends = bends.to_vec();
    let to = to.rounded();
    if new {
        bends.insert(at.min(bends.len()), to);
    } else if let Some(bend) = bends.get_mut(at) {
        *bend = to;
    }
    let before = if at == 0 { ends[0] } else { bends.get(at - 1).copied().unwrap_or(ends[0]) };
    let after = bends.get(at + 1).copied().unwrap_or(ends[1]);
    let straight = distance(&[before, after], to) <= near;
    if straight && at < bends.len() {
        bends.remove(at);
    }
    (bends, straight)
}

/// Where a path's name is: on the line, but beside the moderators on it.
pub(super) fn middle(m: &Model, places: &Places, path: usize) -> Point {
    let p = &m.paths[path];
    let on = m.moderations.iter().filter(|a| a.from == p.from && a.to == p.to && a.moderators.len() == 1).count();
    along(&places.paths[path], if on == 0 { 0.5 } else { 0.5 / (on + 1) as f32 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mimamsa_model::Note;

    /// Three constructs in a row, with 200 between them.
    fn model() -> Model {
        let mut m = Model::new(Kind::CbSem);
        for (i, name) in ["A", "B", "C"].into_iter().enumerate() {
            m.add_construct(Some(name), &[format!("{name}1"), format!("{name}2")], Some(Point::new(i as f32 * 400.0, 0.0))).unwrap();
        }
        m.connect("A", "B").unwrap();
        m.connect("B", "C").unwrap();
        m.notes.push(Note { text: "Hello".into(), at: Point::new(0.0, 300.0) });
        m
    }

    fn at(m: &Model, x: f32, y: f32) -> Option<Hit> {
        hit(m, &m.places(), &Parts::default(), Point::new(x, y), 5.0)
    }

    fn some(names: &[&str]) -> Parts {
        Parts { constructs: names.iter().map(|n| n.to_string()).collect(), ..Parts::default() }
    }

    #[test]
    fn places_on_the_screen_and_the_canvas_agree() {
        let room = egui::Rect::from_min_size(egui::pos2(300.0, 60.0), vec2(800.0, 600.0));
        let view = View { room, centre: Point::new(50.0, -20.0), zoom: 1.5 };
        assert_eq!(view.shown(Point::new(50.0, -20.0)), room.center());
        let p = Point::new(123.0, 45.0);
        assert!((view.at(view.shown(p)) - p).length() < 1e-3);
        let around = egui::pos2(400.0, 100.0);
        let larger = view.zoomed(3.0, around);
        assert!((larger.at(around) - view.at(around)).length() < 1e-3 && larger.zoom == 3.0);
        let all = View::of_all(room, Rect { min: Point::new(-1000.0, 0.0), max: Point::new(1000.0, 100.0) });
        assert!(all.zoom < 0.4 && all.centre == Point::new(0.0, 50.0));
        assert_eq!(View::of_all(room, Rect::around(Point::default(), Point::new(10.0, 10.0))).zoom, 1.0);
        assert_eq!(View::of_all(room, Rect::NOTHING).centre, Point::default());
    }

    #[test]
    fn everything_can_be_hit() {
        let mut m = model();
        m.moderate("A", "B", &["C".into()]).unwrap();
        m.constructs[2].at = Point::new(200.0, 260.0);
        assert_eq!(at(&m, 0.0, 0.0), Some(Hit::Construct("A".into())));
        let boxed = m.places().constructs[0].boxes[1].centre();
        assert_eq!(at(&m, boxed.x, boxed.y), Some(Hit::Indicator(One { construct: "A".into(), indicator: "A2".into() })));
        let path = Hit::Path(Ends { from: "A".into(), to: "B".into() });
        assert_eq!(at(&m, 100.0, 3.0), Some(path.clone()));
        assert_eq!(at(&m, 200.0, 0.0), Some(Hit::Moderation(m.moderations[0].clone())));
        assert_eq!(at(&m, 10.0, 310.0), Some(Hit::Note(1)));
        assert_eq!(at(&m, -300.0, -300.0), None);
        // A path's name is not where its moderator is.
        let name = middle(&m, &m.places(), 0);
        assert_eq!(at(&m, name.x, name.y), Some(path.clone()));
        let mut parts = path.alone();
        assert!(path.is_in(&parts));
        path.flip(&mut parts);
        assert!(parts.is_empty());
    }

    #[test]
    fn errors_belong_to_what_they_are_of() {
        let mut m = model();
        m.covary_errors("A1", "B2").unwrap();
        let places = m.places();
        let (e, rest) = (places.constructs[0].errors[1], places.constructs[1].rest.unwrap());
        assert_eq!(at(&m, e.x, e.y), Some(Hit::Indicator(One { construct: "A".into(), indicator: "A2".into() })));
        assert_eq!(at(&m, rest.x, rest.y), Some(Hit::Construct("B".into())));
        assert!(places.constructs[0].rest.is_none(), "nothing leads to it");
        let middle = along(&places.error_covariances[0], 0.5);
        assert_eq!(at(&m, middle.x, middle.y), Some(Hit::ErrorCovariance(m.error_covariances[0].clone())));
    }

    #[test]
    fn numbers_become_equal() {
        let mut m = model();
        let one = |c: &str, i: &str| One { construct: c.into(), indicator: i.into() };
        let parts = Parts { indicators: vec![one("A", "A2"), one("B", "B2")], ..Parts::default() };
        assert_eq!(apart(&m, &parts), [ErrorCovariance { a: "A2".into(), b: "B2".into() }]);
        let asked = |m: &mut Model, parts: &Parts| {
            let all: Vec<Constraint> = serde_json::from_value(equal(m, parts)?["constraints"].clone()).unwrap();
            all.into_iter().for_each(|c| m.constrain(c).unwrap());
            Some(m.constraints.iter().map(|c| c.label.clone().unwrap()).collect::<String>())
        };
        assert_eq!(asked(&mut m, &parts).unwrap(), "aa");
        assert_eq!(asked(&mut m, &parts), None, "they are equal already");
        let paths = m.paths.iter().map(|p| Ends { from: p.from.clone(), to: p.to.clone() }).collect();
        assert_eq!(asked(&mut m, &Parts { paths, ..Parts::default() }).unwrap(), "aabb");
        assert_eq!(asked(&mut m, &Parts { indicators: vec![one("A", "A2"), one("C", "C2")], ..Parts::default() }).unwrap(), "aabba", "it joins those with a label");
        assert_eq!(equal(&m, &some(&["A", "B"])), None);
        m.covary_errors("B2", "A2").unwrap();
        assert!(apart(&m, &parts).is_empty());
    }

    #[test]
    fn a_frame_selects_what_it_touches() {
        let m = model();
        let places = m.places();
        let frame = |x: f32, w: f32| Rect { min: Point::new(x, -200.0), max: Point::new(x + w, 200.0) };
        assert_eq!(inside(&m, &places, frame(-20.0, 440.0)), some(&["A", "B"]));
        let boxes = places.constructs[0].whole();
        let left = inside(&m, &places, frame(boxes.min.x - 10.0, 20.0));
        assert_eq!((left.constructs.len(), left.indicators.len()), (0, 2));
    }

    #[test]
    fn moving_takes_along_what_belongs_to_it() {
        let mut m = model();
        m.paths[0].bends = vec![Point::new(200.0, 80.0)];
        let by = Point::new(10.4, -20.0);
        let both = moved(&m, &some(&["A", "B"]), by);
        assert_eq!((both.constructs[0].at, both.paths[0].bends[0], both.constructs[2].at), (Point::new(10.0, -20.0), Point::new(210.0, 60.0), m.constructs[2].at));
        assert_eq!(moved(&m, &some(&["A"]), by).paths[0].bends, m.paths[0].bends, "the other end stays");
        let told = placement(&m, &both).unwrap();
        assert_eq!((told["constructs"].as_array().unwrap().len(), told["paths"].as_array().unwrap().len(), told.get("notes")), (2, 1, None));
        assert_eq!(placement(&m, &moved(&m, &some(&["A"]), Point::default())), None);

        let one = One { construct: "A".into(), indicator: "A1".into() };
        let parts = Parts { indicators: vec![one], notes: vec![1], ..Parts::default() };
        let new = moved(&m, &parts, Point::new(0.0, -50.0));
        let (old, now) = (m.places(), new.places());
        assert!(((old.constructs[0].boxes[0].centre() - now.constructs[0].boxes[0].centre()) - Point::new(0.0, 50.0)).length() <= 1.0);
        assert_eq!(new.notes[0].at, Point::new(0.0, 250.0));
        let told = placement(&m, &new).unwrap();
        let place = now.constructs[0].boxes[0].centre();
        assert_eq!(told["indicators"][0]["at"]["y"], json!(place.y));
    }

    #[test]
    fn things_line_up_with_each_other() {
        let m = model();
        let places = m.places();
        let (by, lines) = lined_up(&m, &places, &some(&["A"]), Point::new(397.0, 100.0), 5.0);
        assert_eq!((by, lines.len()), (Point::new(400.0, 100.0), 1));
        let (by, lines) = lined_up(&m, &places, &some(&["A"]), Point::new(50.0, 100.0), 5.0);
        assert_eq!((by, lines.len()), (Point::new(50.0, 100.0), 0));
    }

    #[test]
    fn paths_bend_and_straighten() {
        let m = model();
        let line = &m.places().paths[0];
        let ends = [m.constructs[0].at, m.constructs[1].at];
        let (bends, gone) = bent(ends, &[], segment(line, Point::new(200.0, 0.0)), true, Point::new(200.0, 60.0), 5.0);
        assert_eq!((bends.as_slice(), gone), ([Point::new(200.0, 60.0)].as_slice(), false));
        let (bends, gone) = bent(ends, &bends, 0, false, Point::new(200.0, 3.0), 5.0);
        assert!(bends.is_empty() && gone);
        let long = [Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(100.0, 100.0)];
        assert_eq!((segment(&long, Point::new(50.0, 2.0)), segment(&long, Point::new(98.0, 60.0))), (0, 1));
    }
}
