//! Necessary condition analysis (NCA): what an outcome can't do without.
//! A line is laid on top of the data, and the empty room above it says how
//! much a condition holds the outcome back (Dul 2016).

use mimamsa_data::{Data, Progress, Rows};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::Random;
use crate::linear::{five_percent, roles, some};
use crate::table::Table;

/// Between which values rows could be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Between the lowest and the highest answer that was given.
    #[default]
    Observed,
    /// Between the lowest and the highest possible answer, as they are set for each variable.
    Possible,
}

/// A necessary condition analysis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Necessity {
    /// The outcome: the variable that can't be high without the conditions.
    pub dependent: String,
    /// The conditions that may be necessary for it.
    #[serde(default)]
    pub independent: Vec<String>,
    /// Into how many steps the outcome is divided in the bottleneck tables. 10 gives steps of 10%.
    #[serde(default = "ten")]
    #[schemars(range(min = 2, max = 100))]
    pub steps: u32,
    /// Between which values of the variables empty room is measured.
    #[serde(default)]
    pub scope: Scope,
    /// How often the outcome is shuffled to see what chance can do, for the p values. 0 for none, 5,000 or more for final results.
    #[serde(default = "five_thousand")]
    #[schemars(range(min = 0, max = 100000))]
    pub permutations: u32,
    /// The same seed shuffles in the same way. Left out, a new one is chosen and noted in the results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// The significance level, such as 0.05.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

fn ten() -> u32 {
    10
}

fn five_thousand() -> u32 {
    5000
}

impl Default for Necessity {
    fn default() -> Self {
        Self { dependent: String::new(), independent: Vec::new(), steps: ten(), scope: Scope::Observed, permutations: five_thousand(), seed: None, level: 0.05 }
    }
}

impl Necessity {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        if self.dependent.is_empty() {
            return Err("Choose the outcome.".into());
        }
        if self.independent.is_empty() {
            return Err("Choose at least one condition.".into());
        }
        roles(&self.dependent, &[&self.independent])
    }
}

/// How much of a condition a level of the outcome needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Needed {
    /// The lowest value is enough.
    Nothing,
    AtLeast(f64),
    /// No row gets there, whatever the condition.
    Never,
}

/// A line on top of the data.
#[derive(Clone, Debug, Default)]
pub struct Ceiling {
    /// The empty room above it.
    pub zone: f64,
    /// Which part of all room that is.
    pub effect: f64,
    /// How often chance gives as much empty room.
    pub p: Option<f64>,
    /// How many of a hundred rows are on or below it.
    pub accuracy: f64,
    /// How many rows are above it.
    pub above: usize,
    /// Where it starts and how steep it is, if it is straight.
    pub straight: Option<[f64; 2]>,
    /// Its corners, or its ends.
    pub line: Vec<[f64; 2]>,
    /// The parts of the condition's and of the outcome's range in which one
    /// says nothing about the other.
    pub idle: [f64; 2],
    /// For each step of the outcome.
    pub needed: Vec<Needed>,
    /// How many rows have less of the condition than that.
    pub short: Vec<usize>,
}

/// What is left of an effect without the most extreme rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Without {
    /// Rows are left out if at most this part of all rows has as little of the
    /// condition and as much of the outcome.
    pub part: f64,
    pub left_out: usize,
    pub effect: f64,
    /// What the effect would be if nothing depended on anything.
    pub benchmark: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Condition {
    pub name: String,
    /// The lowest and highest value of the condition, and of the outcome.
    pub room: [[f64; 2]; 2],
    /// The steps along the rows (CE-FDH), and the straight line (CR-FDH).
    pub ceilings: [Ceiling; 2],
    pub sensitivity: Vec<Without>,
    /// Some of the rows, or all: the condition and the outcome.
    pub rows: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, Default)]
pub struct Necessities {
    pub rows: usize,
    pub left_out: usize,
    /// The steps of the outcome.
    pub levels: Vec<f64>,
    pub conditions: Vec<Condition>,
    pub seed: u64,
}

/// The rows in the order of a condition.
struct Order {
    places: Vec<u32>,
    /// Its different values, and where the rows with each of them end.
    values: Vec<f64>,
    ends: Vec<usize>,
}

/// A condition, an outcome, and how many rows have both.
type Peer = [f64; 3];

/// Lengths that are smaller than this part of the whole are nothing.
const NOTHING: f64 = 1e-9;

impl Order {
    fn new(x: &[f64]) -> Self {
        let mut places: Vec<u32> = (0..x.len() as u32).collect();
        places.par_sort_unstable_by(|a, b| x[*a as usize].total_cmp(&x[*b as usize]).then(a.cmp(b)));
        let (mut values, mut ends) = (Vec::new(), Vec::new());
        for (at, place) in places.iter().enumerate() {
            let value = x[*place as usize];
            if values.last() != Some(&value) {
                values.push(value);
                ends.push(at);
            }
            *ends.last_mut().expect("one was just added") = at + 1;
        }
        Self { places, values, ends }
    }

    /// The rows that no other one is above and to the left of. The third
    /// number says how many rows are at the same place.
    fn peers(&self, outcome: impl Fn(usize) -> f64, into: &mut Vec<Peer>) {
        into.clear();
        let (mut from, mut best) = (0, f64::NEG_INFINITY);
        for (value, end) in self.values.iter().zip(&self.ends) {
            let (mut most, mut rows) = (f64::NEG_INFINITY, 0.0);
            for y in (from..*end).map(&outcome) {
                if y > most {
                    (most, rows) = (y, 1.0);
                } else if y == most {
                    rows += 1.0;
                }
            }
            if most > best {
                best = most;
                into.push([*value, most, rows]);
            }
            from = *end;
        }
    }
}

/// The empty room above the steps.
fn above_steps(peers: &[Peer], [[left, right], [low, high]]: [[f64; 2]; 2]) -> f64 {
    let ends = peers.iter().skip(1).map(|p| p[0]).chain([right]);
    (peers[0][0] - left) * (high - low) + peers.iter().zip(ends).map(|(p, end)| (end - p[0]) * (high - p[1])).sum::<f64>()
}

/// The straight line through the peers: where it starts and how steep it is.
/// Each row counts, as in the R package NCA.
fn straight(peers: &[Peer]) -> Option<[f64; 2]> {
    if peers.len() < 2 {
        return None;
    }
    let n = peers.iter().map(|p| p[2]).sum::<f64>();
    let mean = |at: usize| peers.iter().map(|p| p[2] * p[at]).sum::<f64>() / n;
    let (x, y) = (mean(0), mean(1));
    let slope = peers.iter().map(|p| p[2] * (p[0] - x) * (p[1] - y)).sum::<f64>() / peers.iter().map(|p| p[2] * (p[0] - x).powi(2)).sum::<f64>();
    Some([y - slope * x, slope])
}

/// The ends of a line that goes up, as far as there is room.
fn ends([start, slope]: [f64; 2], [[left, right], [low, high]]: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    let at = |x: f64| start + slope * x;
    let from = if at(left) < low { [(low - start) / slope, low] } else { [left, at(left).min(high)] };
    let to = if at(right) > high { [(high - start) / slope, high] } else { [right, at(right).max(low)] };
    [from, to]
}

/// The empty room above such a line.
fn above_line(line: [f64; 2], room: [[f64; 2]; 2]) -> f64 {
    let [[left, _], [low, high]] = room;
    let [from, to] = ends(line, room);
    (from[0] - left) * (high - low) + (to[0] - from[0]) * (high - (from[1] + to[1]) / 2.0)
}

fn area([[left, right], [low, high]]: [[f64; 2]; 2]) -> f64 {
    (right - left) * (high - low)
}

/// Both effects that these peers give.
fn effects(peers: &[Peer], room: [[f64; 2]; 2]) -> [f64; 2] {
    [above_steps(peers, room) / area(room), straight(peers).map_or(0.0, |line| above_line(line, room) / area(room))]
}

fn range(values: &[f64]) -> [f64; 2] {
    let (low, high) =
        values.par_iter().fold(|| (f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v))).reduce(|| (f64::INFINITY, f64::NEG_INFINITY), |a, b| (a.0.min(b.0), a.1.max(b.1)));
    [low, high]
}

pub fn necessity(data: &Data, rows: &Rows, how: &Necessity, seed: u64, progress: &Progress) -> Result<Necessities, String> {
    how.complete()?;
    let names: Vec<String> = std::iter::once(&how.dependent).chain(&how.independent).cloned().collect();
    let table = Table::read(data, rows, &names, &[], progress)?;
    if table.rows() < 10 {
        return Err(format!("There are too few rows: {} with all answers. At least 10 are needed.", table.rows()));
    }
    let y = &table.numbers[0];
    let seen: Vec<[f64; 2]> = table.numbers.iter().map(|v| range(v)).collect();
    if let Some(at) = seen.iter().position(|[low, high]| low >= high) {
        return Err(format!("{} has the same value in all rows that can be used. Take it out.", names[at]));
    }
    let possible = |at: usize| -> Result<[f64; 2], String> {
        let variable = &data.variables[data.find(&names[at])?];
        let [low, high] = [variable.min.unwrap_or(seen[at][0]), variable.max.unwrap_or(seen[at][1])];
        if low > seen[at][0] || high < seen[at][1] {
            return Err(format!(
                "{} has answers outside of its possible range from {} to {}. Correct the range under Variables, or use the observed one.",
                names[at],
                mimamsa_data::short(low),
                mimamsa_data::short(high)
            ));
        }
        Ok([low, high])
    };
    let ranges = if how.scope == Scope::Possible { (0..names.len()).map(possible).collect::<Result<_, _>>()? } else { seen };
    let levels: Vec<f64> = (0..=how.steps).map(|i| ranges[0][0] + (ranges[0][1] - ranges[0][0]) * f64::from(i) / f64::from(how.steps)).collect();
    let orders: Vec<Order> = table.numbers[1..].iter().map(|x| Order::new(x)).collect();
    progress.check()?;
    let rooms: Vec<[[f64; 2]; 2]> = ranges[1..].iter().map(|x| [*x, ranges[0]]).collect();
    let mut peers = Vec::new();
    let mut conditions: Vec<Condition> = Vec::new();
    for ((order, room), name) in orders.iter().zip(&rooms).zip(&how.independent) {
        let x = &table.numbers[conditions.len() + 1];
        order.peers(|at| y[order.places[at] as usize], &mut peers);
        conditions.push(Condition {
            name: name.clone(),
            room: *room,
            ceilings: [steps(&peers, *room, &levels, x), line(&peers, *room, &levels, x, y)],
            sensitivity: sensitivity(order, x, y),
            rows: some(x.len(), 1500).into_iter().map(|place| [x[place], y[place]]).collect(),
        });
        progress.check()?;
    }
    if how.permutations > 0 {
        let found: Vec<[f64; 2]> = conditions.iter().map(|c| [c.ceilings[0].effect, c.ceilings[1].effect]).collect();
        let often = shuffled(&orders, &rooms, y, &found, how.permutations, seed, progress)?;
        for (condition, often) in conditions.iter_mut().zip(often) {
            for (ceiling, n) in condition.ceilings.iter_mut().zip(often) {
                ceiling.p = Some((f64::from(n) + 1.0) / (f64::from(how.permutations) + 1.0));
            }
        }
    }
    Ok(Necessities { rows: table.rows(), left_out: table.left_out, levels, conditions, seed })
}

/// How often shuffled outcomes have effects that are as large as these.
fn shuffled(orders: &[Order], rooms: &[[[f64; 2]; 2]], y: &[f64], found: &[[f64; 2]], times: u32, seed: u64, progress: &Progress) -> Result<Vec<[u32; 2]>, String> {
    progress.begin(u64::from(times));
    let one = |(mixed, peers): &mut (Vec<f64>, Vec<Peer>), number: u32| -> Result<Vec<[bool; 2]>, String> {
        progress.check()?;
        mixed.clear();
        mixed.extend_from_slice(y);
        Random::new(seed, u64::from(number)).shuffle(mixed);
        let as_large = orders.iter().zip(rooms).zip(found).map(|((order, room), found)| {
            order.peers(|at| mixed[at], peers);
            let effects = effects(peers, *room);
            std::array::from_fn(|i| effects[i] >= found[i] - 1e-12)
        });
        let as_large = as_large.collect();
        progress.add(1);
        Ok(as_large)
    };
    let all: Vec<Vec<[bool; 2]>> = (0..times).into_par_iter().map_init(Default::default, one).collect::<Result<_, _>>()?;
    Ok((0..orders.len()).map(|c| std::array::from_fn(|i| all.iter().filter(|one| one[c][i]).count() as u32)).collect())
}

/// Says how many rows have less of a condition than is needed.
fn short(needed: &[Needed], x: &[f64], room: [[f64; 2]; 2]) -> Vec<usize> {
    let off = (room[0][1] - room[0][0]) * NOTHING;
    let one = |n: &Needed| match n {
        Needed::Nothing => 0,
        Needed::AtLeast(v) => x.par_iter().filter(|x| **x < v - off).count(),
        Needed::Never => x.len(),
    };
    needed.iter().map(one).collect()
}

fn steps(peers: &[Peer], room: [[f64; 2]; 2], levels: &[f64], x: &[f64]) -> Ceiling {
    let [[left, right], [low, high]] = room;
    let (wide, tall) = (right - left, high - low);
    let need = |level: &f64| match peers.iter().find(|p| p[1] >= level - tall * NOTHING) {
        None => Needed::Never,
        Some(p) if p[0] <= left + wide * NOTHING => Needed::Nothing,
        Some(p) => Needed::AtLeast(p[0]),
    };
    let needed: Vec<Needed> = levels.iter().map(need).collect();
    let mut corners = vec![[peers[0][0], low]];
    for (i, p) in peers.iter().enumerate() {
        corners.push([p[0], p[1]]);
        corners.push([peers.get(i + 1).map_or(right, |n| n[0]), p[1]]);
    }
    let last = peers[peers.len() - 1];
    Ceiling {
        zone: above_steps(peers, room),
        effect: effects(peers, room)[0],
        p: None,
        accuracy: 100.0,
        above: 0,
        straight: None,
        line: corners,
        idle: if peers.len() > 1 { [(right - last[0]) / wide, (peers[0][1] - low) / tall] } else { [f64::NAN; 2] },
        short: short(&needed, x, room),
        needed,
    }
}

fn line(peers: &[Peer], room: [[f64; 2]; 2], levels: &[f64], x: &[f64], y: &[f64]) -> Ceiling {
    let Some([start, slope]) = straight(peers) else {
        // One row has the least of the condition and the most of the outcome.
        return Ceiling { accuracy: 100.0, idle: [f64::NAN; 2], needed: vec![Needed::Nothing; levels.len()], short: vec![0; levels.len()], ..Ceiling::default() };
    };
    let [[left, right], [low, high]] = room;
    let (wide, tall) = (right - left, high - low);
    let need = |level: &f64| match (level - start) / slope {
        x if x <= left + wide * NOTHING => Needed::Nothing,
        x if x > right + wide * NOTHING => Needed::Never,
        x => Needed::AtLeast(x),
    };
    let needed: Vec<Needed> = levels.iter().map(need).collect();
    let above = x.par_iter().zip(y).filter(|(x, y)| **y - (start + slope * **x) > 1e-7 * tall.max(1e-300)).count();
    let [from, to] = ends([start, slope], room);
    Ceiling {
        zone: above_line([start, slope], room),
        effect: effects(peers, room)[1],
        p: None,
        accuracy: 100.0 * (x.len() - above) as f64 / x.len() as f64,
        above,
        straight: Some([start, slope]),
        line: vec![from, to],
        idle: [(right - to[0]) / wide, (from[1] - low) / tall],
        short: short(&needed, x, room),
        needed,
    }
}

/// How the effect shrinks or grows without the most extreme rows (NCA-ESSE,
/// Becker, Richter, Ringle and Sarstedt 2026).
fn sensitivity(order: &Order, x: &[f64], y: &[f64]) -> Vec<Without> {
    let n = x.len();
    let mut different = y.to_vec();
    different.par_sort_unstable_by(f64::total_cmp);
    different.dedup();
    let rank: Vec<u32> = y.par_iter().map(|v| different.partition_point(|d| d < v) as u32).collect();
    // For each row, how many have at most as much of the condition and at
    // least as much of the outcome: a tree of sums finds it quickly.
    let mut tree = vec![0u32; different.len() + 1];
    let mut counts = vec![0u32; n];
    let (mut from, mut seen) = (0, 0u32);
    for end in &order.ends {
        for place in &order.places[from..*end] {
            let mut at = rank[*place as usize] as usize + 1;
            while at < tree.len() {
                tree[at] += 1;
                at += at & at.wrapping_neg();
            }
        }
        seen += (*end - from) as u32;
        for place in &order.places[from..*end] {
            let (mut at, mut lower) = (rank[*place as usize] as usize, 0);
            while at > 0 {
                lower += tree[at];
                at &= at - 1;
            }
            counts[*place as usize] = seen - lower;
        }
        from = *end;
    }
    let one = |step: u32| {
        let part = f64::from(step) * 0.005;
        let keeps = |place: u32| f64::from(counts[place as usize]) / n as f64 > part;
        let mut peers: Vec<Peer> = Vec::new();
        let (mut left, mut right, mut low, mut high, mut kept) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, 0);
        for place in order.places.iter().filter(|p| keeps(**p)) {
            let (a, b) = (x[*place as usize], y[*place as usize]);
            (left, right, low, high, kept) = (left.min(a), right.max(a), low.min(b), high.max(b), kept + 1);
            match peers.last_mut() {
                Some(last) if b <= last[1] => {}
                Some(last) if last[0] == a => last[1] = b,
                _ => peers.push([a, b, 1.0]),
            }
        }
        let room = [[left, right], [low, high]];
        let effect = if kept < 10 || !(area(room) > 0.0) { f64::NAN } else { effects(&peers, room)[0] };
        Without { part, left_out: n - kept, effect, benchmark: if step == 0 { 0.0 } else { part * (1.0 - part.ln()) } }
    };
    (0..=10).into_par_iter().map(one).collect()
}
