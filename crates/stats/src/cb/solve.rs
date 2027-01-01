//! Finds the numbers under which a model comes closest to the answers.
//!
//! Every number changes the implied covariances by `u v' + v u'`, where `u`
//! and `v` are columns of one matrix `Z`. So for maximum likelihood, the slopes
//! and the information (how sharply the likelihood bends) only need two small
//! products with `Z`, whatever the model looks like. Least squares that weigh
//! each covariance differently go through all covariances instead.

use super::layout::{Layout, Role, Spot};
use super::weigh::{Even, Weigh, changed, gaps};
use crate::matrix::{Cholesky, Mat, eigen, inverse};

/// What a model is estimated from, for one group of rows.
pub(crate) struct Known {
    /// How many rows there are.
    pub cases: f64,
    /// How much they count against those of other groups: one less for least squares.
    pub counts: f64,
    /// In the units of the answers, over all rows or one less.
    pub covariances: Mat,
    pub means: Vec<f64>,
    log_determinant: f64,
    pub weigh: Weigh,
    /// What rounding can't tell from nothing is a part of this.
    size: f64,
    /// How far a step leads, if this is one standard error of a single row.
    grain: f64,
}

impl Known {
    /// For maximum likelihood. `None` if some variables are made up of others.
    pub fn new(cases: f64, covariances: Mat, means: Vec<f64>) -> Option<Self> {
        let log_determinant = Cholesky::new(&covariances)?.log_determinant();
        Some(Self { cases, counts: cases, covariances, means, log_determinant, weigh: Weigh::Implied, size: 1.0 + log_determinant.abs(), grain: 1.0 })
    }

    /// For least squares, where covariances are over one row less.
    pub fn weighed(mut self, weigh: Weigh, means: bool) -> Self {
        self.counts = self.cases - 1.0;
        self.weigh = weigh;
        let mut all = gaps(&self, None, means);
        if let Some(even) = Even::of(&self, None) {
            even.turn(self.covariances.rows, means, &mut all);
        }
        self.size = dot(&all, &all);
        if matches!(self.weigh, Weigh::Each(..)) {
            self.grain = (self.size / all.len() as f64).sqrt();
        }
        self
    }

    pub fn log_determinant(&self) -> f64 {
        self.log_determinant
    }
}

/// How one number changes what is implied.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Turn {
    /// The columns of `Z` that change the covariances, and by how much.
    u: usize,
    v: usize,
    much: f64,
    /// The one that changes the means, and by how much.
    pub mean: usize,
    pub shift: f64,
}

impl Turn {
    /// What two changes have in common, where `k` says how much the columns have.
    #[inline]
    pub fn both(&self, b: &Self, k: &Mat) -> f64 {
        let covariances = if self.much == 0.0 || b.much == 0.0 { 0.0 } else { self.much * b.much * (k[(self.u, b.u)] * k[(self.v, b.v)] + k[(self.u, b.v)] * k[(self.v, b.u)]) };
        if self.shift == 0.0 || b.shift == 0.0 { covariances } else { covariances + self.shift * b.shift * k[(self.mean, b.mean)] }
    }

    /// One entry of `u v' + v u'` for columns of this matrix.
    #[inline]
    pub fn at(&self, z: &Mat, i: usize, j: usize) -> f64 {
        if self.much == 0.0 { 0.0 } else { self.much * (z[(i, self.u)] * z[(j, self.v)] + z[(i, self.v)] * z[(j, self.u)]) }
    }
}

/// What a set of numbers implies.
pub(crate) struct State {
    pub free: Vec<f64>,
    pub beta: Mat,
    pub psi: Mat,
    pub theta: Mat,
    /// `(I - B)⁻¹`: what each latent variable does to each other one in all.
    pub through: Mat,
    /// Of the latent variables.
    pub between: Mat,
    pub centres: Vec<f64>,
    /// Each variable with what goes through each latent one, and with each latent one.
    pub shows: Mat,
    pub with: Mat,
    pub implied: Mat,
    pub implied_means: Vec<f64>,
    pub solver: Cholesky,
    /// How far off the covariances and means are (the discrepancy).
    pub off: f64,
}

/// What is needed to say how the fit would change with any number.
pub(crate) struct Slopes<'a> {
    pub z: Mat,
    means: bool,
    lens: Lens<'a>,
}

enum Lens<'a> {
    /// `V` is the inverse of the covariances that are implied, or of those in
    /// the answers.
    Pairs {
        /// `V Z`
        wz: Mat,
        /// `Z' V Z`
        k: Mat,
        /// `Z' V (Σ - T) V Z`, where `T` is what the answers say.
        r: Mat,
        /// `Z' V` times how far off the means are.
        d: Vec<f64>,
    },
    /// Each covariance has a weight of its own.
    Wide {
        even: Even<'a>,
        /// How far off everything is, weighed.
        gap: Vec<f64>,
    },
}

impl Layout {
    /// The numbers that are estimated, as the values of all.
    pub(crate) fn value(&self, free: &[f64], number: usize) -> f64 {
        match self.numbers[number].role {
            Role::Free(at) => free[at],
            Role::Fixed(value) => value,
        }
    }

    /// `None` if no answers could be like this.
    pub(crate) fn state(&self, free: &[f64], known: &Known) -> Option<State> {
        let (p, m) = (self.variables.len(), self.names.len());
        let (mut lambda, mut beta, mut psi, mut theta) = (Mat::zeros(p, m), Mat::zeros(m, m), Mat::zeros(m, m), Mat::zeros(p, p));
        let (mut nu, mut alpha) = (vec![0.0; p], vec![0.0; m]);
        for (v, l) in self.lifted.iter().enumerate() {
            if let Some(l) = l {
                lambda[(v, *l)] = 1.0;
            }
        }
        for (i, n) in self.numbers.iter().enumerate() {
            let value = self.value(free, i);
            match n.spot {
                Spot::Lambda(v, l) => lambda[(v, l)] = value,
                Spot::Beta(to, from) => beta[(to, from)] = value,
                Spot::Psi(a, b) => (psi[(a, b)], psi[(b, a)]) = (value, value),
                Spot::Theta(a, b) => (theta[(a, b)], theta[(b, a)]) = (value, value),
                Spot::Nu(v) => nu[v] = value,
                Spot::Alpha(l) => alpha[l] = value,
            }
        }
        let same = |i: usize, j: usize| if i == j { 1.0 } else { 0.0 };
        let through = inverse(&Mat::from_fn(m, m, |i, j| same(i, j) - beta[(i, j)]))?;
        let between = through.times(&psi).times(&through.turned());
        let shows = lambda.times(&through);
        let with = lambda.times(&between);
        let mut implied = with.times(&lambda.turned());
        for i in 0..p {
            for j in 0..=i {
                // Exactly the same on both sides.
                let value = 0.5 * (implied[(i, j)] + implied[(j, i)]) + theta[(i, j)];
                (implied[(i, j)], implied[(j, i)]) = (value, value);
            }
        }
        let centres: Vec<f64> = (0..m).map(|l| dot(through.row(l), &alpha)).collect();
        let implied_means: Vec<f64> = if self.means { (0..p).map(|v| nu[v] + dot(lambda.row(v), &centres)).collect() } else { known.means.clone() };
        let solver = Cholesky::new(&implied)?;
        let mut state = State { free: free.to_vec(), beta, psi, theta, through, between, centres, shows, with, implied, implied_means, solver, off: 0.0 };
        state.off = if matches!(known.weigh, Weigh::Implied) {
            let turned = state.solver.inverse();
            let trace: f64 = (0..p).map(|i| dot(turned.row(i), known.covariances.row(i))).sum();
            let gap: Vec<f64> = known.means.iter().zip(&state.implied_means).map(|(a, b)| a - b).collect();
            let far = if self.means { dot(&state.solver.solve(&gap), &gap) } else { 0.0 };
            state.solver.log_determinant() + trace + far - known.log_determinant - p as f64
        } else {
            let gap = state.gap(known, self.means);
            dot(&gap, &gap)
        };
        state.off.is_finite().then_some(state)
    }

    /// What changes with a number at this place.
    pub(crate) fn turn(&self, spot: Spot, state: &State) -> Turn {
        let (p, m) = (self.variables.len(), self.names.len());
        let half = |a: usize, b: usize| if a == b { 0.5 } else { 1.0 };
        let turn = match spot {
            Spot::Lambda(v, l) => Turn { u: v, v: p + m + l, much: 1.0, mean: v, shift: state.centres[l] },
            Spot::Beta(to, from) => Turn { u: p + to, v: p + m + from, much: 1.0, mean: p + to, shift: state.centres[from] },
            Spot::Psi(a, b) => Turn { u: p + a, v: p + b, much: half(a, b), mean: 0, shift: 0.0 },
            Spot::Theta(a, b) => Turn { u: a, v: b, much: half(a, b), mean: 0, shift: 0.0 },
            Spot::Nu(v) => Turn { u: 0, v: 0, much: 0.0, mean: v, shift: 1.0 },
            Spot::Alpha(l) => Turn { u: 0, v: 0, much: 0.0, mean: p + l, shift: 1.0 },
        };
        Turn { shift: if self.means { turn.shift } else { 0.0 }, ..turn }
    }

    /// The same for the error of a variable together with a latent one.
    pub(crate) fn mixed(&self, variable: usize, latent: usize) -> Turn {
        Turn { u: variable, v: self.variables.len() + latent, much: 1.0, mean: 0, shift: 0.0 }
    }

    /// Of each number that is estimated: its place and what it changes.
    pub(crate) fn turns(&self, state: &State) -> Vec<(usize, Turn)> {
        self.numbers.iter().filter_map(|n| if let Role::Free(at) = n.role { Some((at, self.turn(n.spot, state))) } else { None }).collect()
    }
}

pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

impl State {
    pub fn inverse(&self) -> Mat {
        self.solver.inverse()
    }

    /// How far off all covariances and means are, weighed.
    pub fn gap(&self, known: &Known, means: bool) -> Vec<f64> {
        let mut all = gaps(known, Some(self), means);
        if let Some(even) = Even::of(known, Some(self)) {
            even.turn(self.implied.rows, means, &mut all);
        }
        all
    }

    /// The columns that changes are made of.
    pub fn columns(&self) -> Mat {
        let (p, m) = (self.implied.rows, self.between.rows);
        Mat::from_fn(p, p + 2 * m, |i, j| {
            if j < p {
                if i == j { 1.0 } else { 0.0 }
            } else if j < p + m {
                self.shows[(i, j - p)]
            } else {
                self.with[(i, j - p - m)]
            }
        })
    }

    pub fn slopes<'a>(&'a self, known: &'a Known, means: bool) -> Slopes<'a> {
        let (p, z) = (self.implied.rows, self.columns());
        let turned = match &known.weigh {
            Weigh::Implied => self.inverse(),
            Weigh::Observed(_, inverse) => inverse.clone(),
            Weigh::Each(..) | Weigh::Whole(..) => {
                let even = Even::of(known, Some(self)).expect("these weigh each covariance");
                return Slopes { z, means, lens: Lens::Wide { even, gap: self.gap(known, means) } };
            }
        };
        let likely = matches!(known.weigh, Weigh::Implied);
        let wz = turned.times(&z);
        let k = z.turned().times(&wz);
        let gap: Vec<f64> = known.means.iter().zip(&self.implied_means).map(|(a, b)| a - b).collect();
        // In the likelihood, means that are off are like covariances that are.
        let said = Mat::from_fn(p, p, |i, j| known.covariances[(i, j)] - if likely { 0.0 } else { self.implied[(i, j)] } + if means && likely { gap[i] * gap[j] } else { 0.0 });
        let seen = wz.turned().times(&said.times(&wz));
        let r = Mat::from_fn(k.rows, k.columns, |i, j| if likely { k[(i, j)] - seen[(i, j)] } else { -seen[(i, j)] });
        let d = if means { (0..k.rows).map(|j| (0..p).map(|i| wz[(i, j)] * gap[i]).sum()).collect() } else { vec![0.0; k.rows] };
        Slopes { z, means, lens: Lens::Pairs { wz, k, r, d } }
    }
}

impl Slopes<'_> {
    /// `V Z`, if there is one `V` for all covariances.
    pub fn wz(&self) -> Option<&Mat> {
        if let Lens::Pairs { wz, .. } = &self.lens { Some(wz) } else { None }
    }

    /// How a number changes each covariance and mean, weighed.
    pub fn lay(&self, turn: &Turn) -> Vec<f64> {
        let p = self.z.rows;
        let mut out = vec![0.0; changes(p, self.means)];
        changed(turn, &self.z, self.means, &mut out);
        if let Lens::Wide { even, .. } = &self.lens {
            even.turn(p, self.means, &mut out);
        }
        out
    }

    /// How sharply the fit of one row bends with a number together with each
    /// one that is estimated, and with itself. `laid` is from `laid`.
    pub fn bends(&self, turn: &Turn, turns: &[(usize, Turn)], laid: &[Vec<f64>], free: usize) -> (Vec<f64>, f64) {
        match &self.lens {
            Lens::Pairs { k, .. } => {
                let mut with = vec![0.0; free];
                turns.iter().for_each(|(at, t)| with[*at] += turn.both(t, k));
                (with, turn.both(turn, k))
            }
            Lens::Wide { .. } => {
                let own = self.lay(turn);
                (laid.iter().map(|l| if l.is_empty() { 0.0 } else { dot(l, &own) }).collect(), dot(&own, &own))
            }
        }
    }

    /// What `bends` needs if each covariance has a weight of its own. Empty
    /// for numbers that change nothing here.
    pub fn laid(&self, turns: &[(usize, Turn)], free: usize) -> Vec<Vec<f64>> {
        let (p, mut out) = (self.z.rows, vec![Vec::new(); free]);
        if let Lens::Wide { even, .. } = &self.lens {
            for (at, turn) in turns {
                if out[*at].is_empty() {
                    out[*at] = vec![0.0; changes(p, self.means)];
                }
                changed(turn, &self.z, self.means, &mut out[*at]);
            }
            out.iter_mut().filter(|o| !o.is_empty()).for_each(|o| even.turn(p, self.means, o));
        }
        out
    }

    /// How much better the fit of one row gets with a number.
    pub fn pull(&self, turn: &Turn) -> f64 {
        match &self.lens {
            Lens::Pairs { r, d, .. } => turn.shift * d[turn.mean] - turn.much * r[(turn.u, turn.v)],
            Lens::Wide { gap, .. } => dot(&self.lay(turn), gap),
        }
    }

    /// For all numbers that are estimated: adds the slopes and the
    /// information, `much` of them.
    pub fn all(&self, turns: &[(usize, Turn)], much: f64, pulls: &mut [f64], bends: &mut Mat) {
        match &self.lens {
            Lens::Pairs { k, .. } => {
                for (n, (i, a)) in turns.iter().enumerate() {
                    pulls[*i] += much * self.pull(a);
                    for (j, b) in &turns[..n] {
                        let bend = much * a.both(b, k);
                        bends[(*i.max(j), *i.min(j))] += if i == j { 2.0 * bend } else { bend };
                    }
                    bends[(*i, *i)] += much * a.both(a, k);
                }
            }
            Lens::Wide { gap, .. } => {
                let laid = self.laid(turns, pulls.len());
                let some: Vec<usize> = (0..laid.len()).filter(|i| !laid[*i].is_empty()).collect();
                for (n, i) in some.iter().enumerate() {
                    pulls[*i] += much * dot(&laid[*i], gap);
                    some[..=n].iter().for_each(|j| bends[(*i, *j)] += much * dot(&laid[*i], &laid[*j]));
                }
            }
        }
    }
}

/// How many covariances there are, and means if they matter.
pub(crate) fn changes(p: usize, means: bool) -> usize {
    p * (p + 1) / 2 + if means { p } else { 0 }
}

/// A model for one or several groups of rows that share some of their numbers.
#[derive(Clone, Copy)]
pub(crate) struct Sides<'a> {
    pub layouts: &'a [Layout],
    pub knowns: &'a [Known],
}

/// What a set of numbers implies in each group.
pub(crate) struct Whole {
    pub states: Vec<State>,
    /// How far off all of them are, for one row.
    pub off: f64,
}

impl<'a> Sides<'a> {
    pub fn free(&self) -> usize {
        self.layouts[0].free
    }

    /// The rows of all groups, as least squares and likelihood count them.
    pub fn counts(&self) -> f64 {
        self.knowns.iter().map(|k| k.counts).sum()
    }

    pub fn cases(&self) -> f64 {
        self.knowns.iter().map(|k| k.cases).sum()
    }

    pub fn each(&self) -> impl Iterator<Item = (&'a Layout, &'a Known)> + use<'a> {
        self.layouts.iter().zip(self.knowns)
    }

    pub fn state(&self, free: &[f64]) -> Option<Whole> {
        let states = self.each().map(|(l, k)| l.state(free, k)).collect::<Option<Vec<_>>>()?;
        let counts = self.counts();
        let off = states.iter().zip(self.knowns).map(|(s, k)| k.counts / counts * s.off).sum();
        Some(Whole { states, off })
    }

    /// The slopes and the information of one row. For how sure results are,
    /// groups count as many rows as they have.
    pub fn slopes(&self, at: &Whole, sure: bool) -> (Vec<f64>, Mat) {
        let free = self.free();
        let (mut pulls, mut bends) = (vec![0.0; free], Mat::zeros(free, free));
        let (counts, cases) = (self.counts(), self.cases());
        for ((layout, known), state) in self.each().zip(&at.states) {
            let part = if sure { known.cases / cases } else { known.counts / counts };
            state.slopes(known, layout.means).all(&layout.turns(state), part, &mut pulls, &mut bends);
        }
        for i in 0..free {
            for j in 0..i {
                bends[(j, i)] = bends[(i, j)];
            }
        }
        (pulls, bends)
    }

    /// The first number that is estimated at this place.
    pub fn first(&self, free: usize) -> &'a str {
        self.layouts.iter().flat_map(|l| &l.numbers).find(|n| n.role == Role::Free(free)).map_or("", |n| n.name.as_str())
    }
}

pub(crate) struct Solved {
    pub free: Vec<f64>,
    pub at: Whole,
    pub rounds: u32,
    /// The information of one row.
    pub bends: Mat,
}

/// Why there is no solution.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Trouble {
    /// The start is impossible.
    Start,
    /// It ran out of rounds, or couldn't get any closer.
    Unsettled,
}

/// Goes uphill from a start until hardly anything changes any more (Fisher's
/// scoring, with smaller steps where it gets steep).
pub(crate) fn climb(sides: &Sides, start: &[f64], rounds: u32, stop: u32) -> Result<Solved, Trouble> {
    let count = sides.free();
    let grain = sides.knowns.iter().map(|k| k.grain).fold(f64::INFINITY, f64::min);
    let limit = 10f64.powi(-(stop as i32)) * grain;
    let size = sides.knowns.iter().map(|k| k.size).fold(0.0, f64::max);
    let mut free = start.to_vec();
    let mut at = sides.state(start).ok_or(Trouble::Start)?;
    let mut damping = 0.0f64;
    for round in 1..=rounds {
        let (pulls, bends) = sides.slopes(&at, false);
        if count == 0 {
            return Ok(Solved { free, at, rounds: round, bends });
        }
        let most = (0..count).map(|i| bends[(i, i)]).fold(0.0, f64::max);
        loop {
            let damped = Mat::from_fn(count, count, |i, j| bends[(i, j)] + if i == j { damping * bends[(i, i)].max(1e-12 * most) } else { 0.0 });
            let step = Cholesky::new(&damped).map(|c| c.solve(&pulls));
            if let Some(step) = step {
                // The change in standard errors of a single row.
                let far = dot(&step, &pulls).max(0.0).sqrt();
                let gain = 2.0 * dot(&step, &pulls);
                let mut part = 1.0;
                let next = loop {
                    let moved: Vec<f64> = free.iter().zip(&step).map(|(a, s)| a + part * s).collect();
                    if let Some(next) = sides.state(&moved).filter(|n| n.off <= at.off - 1e-4 * part * gain + 1e-13 * (at.off.abs() + size)) {
                        break Some((moved, next));
                    }
                    part *= 0.5;
                    if part < 1e-3 {
                        break None;
                    }
                };
                if let Some(next) = next {
                    (free, at) = next;
                    damping = if part == 1.0 { damping * 0.1 } else { damping };
                    if damping < 1e-8 {
                        damping = 0.0;
                    }
                    if far < limit && part == 1.0 && damping < 1e-3 {
                        let bends = sides.slopes(&at, true).1;
                        return Ok(Solved { free, at, rounds: round, bends });
                    }
                    break;
                }
                // So close that only rounding is left.
                if far < limit * 10.0 {
                    let bends = sides.slopes(&at, true).1;
                    return Ok(Solved { free, at, rounds: round, bends });
                }
            }
            damping = (damping * 10.0).max(1e-6);
            if damping > 1e8 {
                return Err(Trouble::Unsettled);
            }
        }
    }
    Err(Trouble::Unsettled)
}

/// The numbers that the answers can't tell apart, if there are any: changing
/// them together changes nothing that could be seen.
pub(crate) fn unclear(bends: &Mat) -> Option<Vec<usize>> {
    let scale: Vec<f64> = (0..bends.rows).map(|i| bends[(i, i)].sqrt()).collect();
    if let Some(i) = scale.iter().position(|s| !(*s > 0.0)) {
        return Some(vec![i]);
    }
    let even = Mat::from_fn(bends.rows, bends.rows, |i, j| bends[(i, j)] / (scale[i] * scale[j]));
    let (values, vectors) = eigen(&even)?;
    if bends.rows == 0 || values[0] > 1e-9 {
        return None;
    }
    let most = (0..bends.rows).map(|i| vectors[(i, 0)].abs()).fold(0.0, f64::max);
    let mut all: Vec<usize> = (0..bends.rows).filter(|i| vectors[(*i, 0)].abs() > 0.3 * most).collect();
    all.sort_by(|a, b| vectors[(*b, 0)].abs().total_cmp(&vectors[(*a, 0)].abs()));
    Some(all)
}
