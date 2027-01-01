//! Puts constructs in line, or finds a good place for all of them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::place::{self, Place, Point, Rect, along};
use crate::{Model, Side};

/// How constructs are put in line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    /// Their left edges in one line.
    Left,
    /// Their middles in one line from top to bottom.
    Center,
    /// Their right edges in one line.
    Right,
    /// Their upper edges in one line.
    Top,
    /// Their middles in one line from left to right.
    Middle,
    /// Their lower edges in one line.
    Bottom,
    /// As far apart from each other, from left to right.
    SpreadAcross,
    /// As far apart from each other, from top to bottom.
    SpreadDown,
}

/// From the constructs of one column to those of the next, at least: room for
/// a path and a number on it.
const COLUMNS: f32 = 130.0;
/// Between what two columns hold with their indicators, at least.
const BETWEEN: f32 = 30.0;
/// How much farther apart columns are moved to lead a path around something.
const WIDER: f32 = 60.0;
/// From one construct with its indicators to the one below.
const ROWS: f32 = 40.0;
/// How much more that is with errors, which have numbers beside them.
const ERRORS: f32 = 20.0;
/// How far a column is moved out of the way of a path.
const SHIFT: f32 = 110.0;

impl Model {
    /// Puts these constructs in line, or all of them if none are named.
    pub fn align(&mut self, names: &[String], how: Align) -> Result<(), String> {
        let some: Vec<usize> = if names.is_empty() { (0..self.constructs.len()).collect() } else { names.iter().map(|n| self.find(n)).collect::<Result<_, _>>()? };
        let spread = matches!(how, Align::SpreadAcross | Align::SpreadDown);
        let least = if spread { 3 } else { 2 };
        if some.len() < least {
            return Err(format!("This takes at least {least} constructs."));
        }
        let ovals: Vec<Rect> = some.iter().map(|&i| Place::of(&self.constructs[i], false).oval()).collect();
        let all = ovals.iter().fold(Rect::NOTHING, |all, r| all.and(*r));
        let mean = |of: fn(Point) -> f32| ovals.iter().map(|r| of(r.centre())).sum::<f32>() / ovals.len() as f32;
        let (x, y) = (mean(|p| p.x), mean(|p| p.y));
        for (&i, oval) in some.iter().zip(&ovals) {
            let half = oval.size() * 0.5;
            let at = &mut self.constructs[i].at;
            match how {
                Align::Left => at.x = all.min.x + half.x,
                Align::Center => at.x = x,
                Align::Right => at.x = all.max.x - half.x,
                Align::Top => at.y = all.min.y + half.y,
                Align::Middle => at.y = y,
                Align::Bottom => at.y = all.max.y - half.y,
                Align::SpreadAcross | Align::SpreadDown => {}
            }
        }
        if spread {
            let across = how == Align::SpreadAcross;
            let of = |m: &Self, i: usize| if across { m.constructs[i].at.x } else { m.constructs[i].at.y };
            let mut order = some.clone();
            order.sort_by(|&a, &b| of(self, a).total_cmp(&of(self, b)));
            let (first, last) = (of(self, order[0]), of(self, order[order.len() - 1]));
            let step = (last - first) / (order.len() - 1) as f32;
            for (n, &i) in order.iter().enumerate() {
                let at = &mut self.constructs[i].at;
                *(if across { &mut at.x } else { &mut at.y }) = first + step * n as f32;
            }
        }
        some.iter().for_each(|&i| self.constructs[i].at = self.constructs[i].at.rounded());
        Ok(())
    }

    /// Finds a good place for every construct: causes on the left, what they
    /// lead to on the right, and as few lines as possible across each other.
    pub fn arrange(&mut self) {
        if self.constructs.is_empty() {
            return;
        }
        self.paths.iter_mut().for_each(|p| p.bends.clear());
        self.constructs.iter_mut().flat_map(|c| &mut c.indicators).for_each(|i| i.at = None);
        let first = Plan::new(self);
        // Small changes alone get stuck, so it starts from several places. The
        // chance in them is always the same, and so is what comes out.
        let starts = 400 / (self.constructs.len() * self.constructs.len()).max(1);
        let mut chance = 1;
        let plans = (0..=starts.min(40)).map(|n| {
            let mut plan = first.clone();
            if n > 0 {
                plan.shuffle(&mut chance);
            }
            (plan.improve(self), plan)
        });
        let Some((_, plan)) = plans.min_by(|a, b| a.0.total_cmp(&b.0)) else { return };
        let (places, _) = plan.places(self);
        for (c, (at, side)) in self.constructs.iter_mut().zip(places) {
            (c.at, c.side) = (at.rounded(), side);
        }
    }
}

/// Which constructs are in which column, and in what order.
#[derive(Clone)]
struct Plan {
    columns: Vec<Vec<usize>>,
    /// How many steps each column is moved down.
    shifts: Vec<i32>,
    /// How many steps each column is moved away from the one before.
    gaps: Vec<i32>,
    /// How many steps further its constructs are from each other.
    rows: Vec<i32>,
    /// Whether a construct between the first and the last column has its
    /// indicators below it.
    below: Vec<bool>,
    /// Lines between constructs, by their numbers.
    paths: Vec<(usize, usize)>,
    /// Each moderator with the path that it is for.
    moderators: Vec<(usize, usize, usize)>,
    /// Whether what paths leave unexplained of a construct is drawn.
    rests: Vec<bool>,
}

impl Plan {
    fn new(m: &Model) -> Self {
        let at = |name: &str| m.constructs.iter().position(|c| c.name == name);
        let paths: Vec<(usize, usize)> = m.paths.iter().filter_map(|p| Some((at(&p.from)?, at(&p.to)?))).collect();
        let moderators = m.moderations.iter().filter(|a| a.moderators.len() == 1 && !a.is_square()).filter_map(|a| Some((at(&a.moderators[0])?, at(&a.from)?, at(&a.to)?))).collect();
        let ranks = ranks(m.constructs.len(), &paths);
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); ranks.iter().max().map_or(0, |r| r + 1)];
        for (i, rank) in ranks.iter().enumerate() {
            columns[*rank].push(i);
        }
        columns.retain(|c| !c.is_empty());
        let mut below = vec![false; m.constructs.len()];
        columns.iter().flat_map(|c| &c[c.len().div_ceil(2)..]).for_each(|i| below[*i] = true);
        let rests = m.constructs.iter().map(|c| m.kind == crate::Kind::CbSem && m.is_explained(&c.name)).collect();
        Self { shifts: vec![0; columns.len()], gaps: vec![0; columns.len()], rows: vec![0; columns.len()], columns, below, paths, moderators, rests }
    }

    /// The place and the side of every construct, and the room it takes with
    /// its indicators.
    fn places(&self, m: &Model) -> (Vec<(Point, Side)>, Vec<Place>) {
        let last = self.columns.len() - 1;
        let errors = m.kind == crate::Kind::CbSem;
        let rows = ROWS + if errors { ERRORS } else { 0.0 };
        let mut places = vec![(Point::default(), Side::Left); m.constructs.len()];
        let mut found: Vec<Option<Place>> = vec![None; m.constructs.len()];
        let (mut left, mut last_oval, mut last_after) = (0.0, 0.0, 0.0);
        for (n, column) in self.columns.iter().enumerate() {
            let mut parts = Vec::new();
            for &i in column {
                let side = match n {
                    0 => Side::Left,
                    n if n == last => Side::Right,
                    _ if self.below[i] => Side::Bottom,
                    _ => Side::Top,
                };
                let mut c = m.constructs[i].clone();
                (c.at, c.side) = (Point::default(), side);
                let place = Place::of(&c, errors);
                parts.push((i, side, if self.rests[i] { place.with_rest(&c) } else { place }));
            }
            let most = |of: fn(&Place) -> f32| parts.iter().map(|(_, _, p)| of(p)).fold(0.0, f32::max);
            let (oval, before, after) = (most(|p| p.radii.x), most(|p| -p.whole().min.x), most(|p| p.whole().max.x));
            if n > 0 {
                left += (last_oval + COLUMNS + oval).max(last_after + BETWEEN + before) + self.gaps[n] as f32 * WIDER;
            }
            (last_oval, last_after) = (oval, after);
            let mut top = 0.0;
            let mut heights = Vec::new();
            for (_, _, p) in &parts {
                let whole = p.whole();
                heights.push(top - whole.min.y);
                top += whole.size().y + rows + self.rows[n] as f32 * SHIFT;
            }
            let middle = (heights[0] + heights[heights.len() - 1]) * 0.5 - self.shifts[n] as f32 * SHIFT;
            for ((i, side, mut place), y) in parts.iter().cloned().zip(heights) {
                let at = Point::new(left, y - middle);
                places[i] = (at, side);
                place.centre = at;
                place.boxes.iter_mut().for_each(|b| *b = Rect { min: b.min + at, max: b.max + at });
                place.arms.iter_mut().flatten().chain(&mut place.errors).chain(&mut place.rest).for_each(|p| *p = *p + at);
                found[i] = Some(place);
            }
        }
        (places, found.into_iter().flatten().collect())
    }

    /// How bad this looks.
    fn cost(&self, m: &Model) -> f32 {
        let (_, places) = self.places(m);
        let line = |a: usize, b: usize| [places[a].edge(places[b].centre), places[b].edge(places[a].centre)];
        let mut lines: Vec<([Point; 2], [usize; 3])> = self.paths.iter().map(|&(a, b)| (line(a, b), [a, b, b])).collect();
        lines.extend(self.moderators.iter().map(|&(by, a, b)| {
            let node = along(&line(a, b), 0.5);
            ([places[by].edge(node), node], [by, a, b])
        }));
        // Rather the columns in between than the first and the last.
        let last = self.shifts.len() - 1;
        let mut cost = self.shifts.iter().enumerate().map(|(n, s)| s.abs() as f32 * if n == 0 || n == last { 4.0 } else { 3.0 }).sum::<f32>();
        cost += self.gaps.iter().chain(&self.rows).sum::<i32>() as f32 * 4.0;
        for (i, (one, ends)) in lines.iter().enumerate() {
            cost += (one[1] - one[0]).length() * 0.01;
            for (n, place) in places.iter().enumerate() {
                // Through another construct, its indicators, or its arrows.
                let through = !ends.contains(&n) && place::distance(&place.scaled(one), Point::default()) < 1.0;
                let boxes = place.boxes.iter().filter(|b| b.grown(3.0).crossed(*one)).count();
                let arms = place.arms.iter().filter(|arm| !ends.contains(&n) && cross(*one, **arm)).count();
                let errors = place.errors.iter().chain(&place.rest).filter(|e| !ends.contains(&n) && place::circle(**e).grown(10.0).crossed(*one)).count();
                cost += if through { 100.0 } else { 0.0 } + boxes as f32 * 60.0 + errors as f32 * 30.0 + arms as f32 * 12.0;
            }
            for (other, theirs) in &lines[..i] {
                let related = ends.iter().any(|e| theirs.contains(e));
                cost += if !related && cross(*one, *other) { 14.0 } else { 0.0 };
            }
        }
        cost
    }

    /// Another order to start from.
    fn shuffle(&mut self, chance: &mut u32) {
        let mut next = |below: usize| {
            *chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (*chance >> 16) as usize % below
        };
        for column in &mut self.columns {
            (1..column.len()).rev().for_each(|i| column.swap(i, next(i + 1)));
        }
        self.below.iter_mut().for_each(|b| *b = next(2) == 0);
        self.shifts.iter_mut().for_each(|s| *s = next(3) as i32 - 1);
    }

    /// Tries small changes as long as one of them looks better, and says how
    /// bad it still is.
    fn improve(&mut self, m: &Model) -> f32 {
        let mut best = self.cost(m);
        for _ in 0..40 {
            let before = best;
            for n in 0..self.columns.len() {
                for a in 0..self.columns[n].len() {
                    for b in a + 1..self.columns[n].len() {
                        self.columns[n].swap(a, b);
                        let cost = self.cost(m);
                        if cost < best - 0.01 {
                            best = cost;
                        } else {
                            self.columns[n].swap(a, b);
                        }
                    }
                }
                for k in 0..self.columns[n].len() {
                    let i = self.columns[n][k];
                    self.below[i] = !self.below[i];
                    let cost = self.cost(m);
                    if cost < best - 0.01 {
                        best = cost;
                    } else {
                        self.below[i] = !self.below[i];
                    }
                }
                for gap in 0..=6 {
                    let old = std::mem::replace(&mut self.gaps[n], gap);
                    let cost = self.cost(m);
                    if cost < best - 0.01 {
                        best = cost;
                    } else {
                        self.gaps[n] = old;
                    }
                }
                for row in 0..=if self.columns[n].len() > 1 { 3 } else { 0 } {
                    let old = std::mem::replace(&mut self.rows[n], row);
                    let cost = self.cost(m);
                    if cost < best - 0.01 {
                        best = cost;
                    } else {
                        self.rows[n] = old;
                    }
                }
                for shift in [-2, -1, 0, 1, 2] {
                    let old = std::mem::replace(&mut self.shifts[n], shift);
                    let cost = self.cost(m);
                    if cost < best - 0.01 {
                        best = cost;
                    } else {
                        self.shifts[n] = old;
                    }
                }
            }
            if best >= before {
                break;
            }
        }
        best
    }
}

/// The column of each construct: as far to the right as the longest way to it,
/// and causes of their own next to what they lead to.
fn ranks(n: usize, paths: &[(usize, usize)]) -> Vec<usize> {
    // Paths that lead back don't count.
    fn go(at: usize, paths: &[(usize, usize)], state: &mut [u8], back: &mut Vec<(usize, usize)>, order: &mut Vec<usize>) {
        state[at] = 1;
        for &(from, to) in paths.iter().filter(|p| p.0 == at) {
            match state[to] {
                0 => go(to, paths, state, back, order),
                1 => back.push((from, to)),
                _ => {}
            }
        }
        state[at] = 2;
        order.push(at);
    }
    let (mut state, mut back, mut order) = (vec![0; n], Vec::new(), Vec::new());
    for i in 0..n {
        if state[i] == 0 {
            go(i, paths, &mut state, &mut back, &mut order);
        }
    }
    let paths: Vec<(usize, usize)> = paths.iter().copied().filter(|p| !back.contains(p)).collect();
    let mut ranks = vec![0; n];
    for &at in order.iter().rev() {
        for &(_, to) in paths.iter().filter(|p| p.0 == at) {
            ranks[to] = ranks[to].max(ranks[at] + 1);
        }
    }
    for i in 0..n {
        let nearest = paths.iter().filter(|p| p.0 == i).map(|p| ranks[p.1]).min();
        if let Some(nearest) = nearest
            && !paths.iter().any(|p| p.1 == i)
        {
            ranks[i] = nearest - 1;
        }
    }
    ranks
}

fn cross(a: [Point; 2], b: [Point; 2]) -> bool {
    let side = |p: Point, q: Point, r: Point| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x) > 0.0;
    side(a[0], a[1], b[0]) != side(a[0], a[1], b[1]) && side(b[0], b[1], a[0]) != side(b[0], b[1], a[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use crate::tests::survey;

    /// What covers what, and which paths lead through something else.
    fn mess(m: &Model) -> Vec<String> {
        let p = m.places();
        let mut wrong = Vec::new();
        for (i, a) in p.constructs.iter().enumerate() {
            for (j, b) in p.constructs.iter().enumerate().skip(i + 1) {
                if a.whole().meets(b.whole()) {
                    wrong.push(format!("{} covers {}", m.constructs[i].name, m.constructs[j].name));
                }
            }
            for (path, line) in m.paths.iter().zip(&p.paths) {
                if path.from != m.constructs[i].name && path.to != m.constructs[i].name && place::distance(line, a.centre) < a.radii.y {
                    wrong.push(format!("{} → {} goes through {}", path.from, path.to, m.constructs[i].name));
                }
            }
        }
        // Long rows are sometimes in the way, whatever one does.
        let short = m.constructs.iter().all(|c| c.indicators.len() < 6);
        for (line, path) in p.paths.iter().zip(&m.paths).filter(|_| short) {
            let hit = p.constructs.iter().flat_map(|c| &c.boxes).filter(|b| b.crossed([line[0], line[1]])).count();
            if hit > 0 {
                wrong.push(format!("{} → {} goes through {hit} indicators", path.from, path.to));
            }
        }
        wrong
    }

    fn of(paths: &[(&str, &str)], n: usize) -> Model {
        let mut m = Model::new(Kind::PlsSem);
        for (from, to) in paths {
            for name in [from, to] {
                if m.construct(name).is_none() {
                    m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None).unwrap();
                }
            }
            m.connect(from, to).unwrap();
        }
        m
    }

    #[test]
    fn causes_are_on_the_left() {
        let mut m = survey();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        m.arrange();
        assert_eq!(mess(&m), Vec::<String>::new());
        let x = |name: &str| m.construct(name).unwrap().at.x;
        assert!(m.paths.iter().all(|p| x(&p.from) < x(&p.to)));
        assert_eq!((x("PRICE"), x("SWITCH")), (x("TRUST"), x("SAT")), "next to what they lead to");
        assert_eq!((m.construct("QUAL").unwrap().side, m.construct("LOY").unwrap().side), (Side::Left, Side::Right));
        let again = m.clone();
        m.arrange();
        assert_eq!(m, again, "always the same");
    }

    #[test]
    fn other_models_are_tidy_too() {
        let mediation = [("X", "M"), ("M", "Y"), ("X", "Y")];
        let chain = [("A", "B"), ("B", "C"), ("C", "D"), ("A", "D"), ("A", "C")];
        let reputation = [
            ("QUAL", "COMP"),
            ("QUAL", "LIKE"),
            ("PERF", "COMP"),
            ("PERF", "LIKE"),
            ("CSOR", "COMP"),
            ("CSOR", "LIKE"),
            ("ATTR", "COMP"),
            ("ATTR", "LIKE"),
            ("COMP", "CUSA"),
            ("LIKE", "CUSA"),
            ("COMP", "CUSL"),
            ("LIKE", "CUSL"),
            ("CUSA", "CUSL"),
        ];
        for paths in [&mediation[..], &chain, &reputation] {
            for n in [1, 3, 5, 8] {
                let mut m = of(paths, n);
                m.arrange();
                assert_eq!(mess(&m), Vec::<String>::new(), "{paths:?} with {n} indicators");
            }
        }
        // In circles, without paths, and empty.
        let mut circle = of(&[("A", "B"), ("B", "C"), ("C", "A")], 2);
        circle.arrange();
        assert_eq!(mess(&circle).iter().filter(|w| w.contains("covers")).count(), 0);
        let mut alone = survey();
        alone.paths.clear();
        alone.arrange();
        assert_eq!(mess(&alone), Vec::<String>::new());
        assert!(alone.constructs.iter().all(|c| c.at.x == 0.0));
        Model::default().arrange();
    }

    #[test]
    fn a_large_model_is_arranged_quickly() {
        let names: Vec<String> = (0..40).map(|i| format!("C{i}")).collect();
        let paths: Vec<(&str, &str)> = (0..40).flat_map(|i| [i + 1, i + 7].into_iter().filter(|j| *j < 40).map(move |j| (i, j))).map(|(i, j)| (names[i].as_str(), names[j].as_str())).collect();
        let mut m = of(&paths, 4);
        let start = std::time::Instant::now();
        m.arrange();
        assert!(start.elapsed().as_secs_f32() < 5.0, "{:?}", start.elapsed());
        assert_eq!(mess(&m).iter().filter(|w| w.contains("covers")).count(), 0);
    }

    #[test]
    fn constructs_are_put_in_line() {
        let mut m = survey();
        for (i, c) in m.constructs.iter_mut().enumerate() {
            c.at = Point::new(i as f32 * i as f32 * 10.0, 100.0 - i as f32 * 7.0);
        }
        m.constructs[1].name = "A much longer name for the prices".into();
        let some: Vec<String> = m.constructs[..3].iter().map(|c| c.name.clone()).collect();
        let edges = |m: &Model, of: fn(Rect) -> f32| m.places().constructs[..3].iter().map(|p| of(p.oval())).collect::<Vec<_>>();
        let same = |v: Vec<f32>| v.iter().all(|x| (x - v[0]).abs() <= 1.0);
        for (how, of) in [
            (Align::Left, (|r| r.min.x) as fn(Rect) -> f32),
            (Align::Center, |r| r.centre().x),
            (Align::Right, |r| r.max.x),
            (Align::Top, |r| r.min.y),
            (Align::Middle, |r| r.centre().y),
            (Align::Bottom, |r| r.max.y),
        ] {
            let mut m = m.clone();
            m.align(&some, how).unwrap();
            assert!(same(edges(&m, of)), "{how:?}");
            assert_eq!(m.constructs[3].at, Point::new(90.0, 79.0), "others stay");
        }
        m.align(&[], Align::SpreadAcross).unwrap();
        assert_eq!(m.constructs.iter().map(|c| c.at.x).collect::<Vec<_>>(), [0.0, 50.0, 100.0, 150.0, 200.0, 250.0]);
        assert!(m.align(&some[..1], Align::Left).is_err() && m.align(&some[..2], Align::SpreadDown).is_err());
    }
}
