//! Finds the numbers under which the answers are most likely.
//!
//! Every number changes the implied covariances by `u v' + v u'`, where `u`
//! and `v` are columns of one matrix `Z`. So the slopes and the information
//! (how sharply the likelihood bends) only need two small products with `Z`,
//! whatever the model looks like.

use super::layout::{Layout, Role, Spot};
use crate::matrix::{Cholesky, Mat, eigen, inverse};

/// What a model is estimated from.
pub(crate) struct Known {
    pub cases: f64,
    /// Over all rows, in the units of the answers.
    pub covariances: Mat,
    pub means: Vec<f64>,
    log_determinant: f64,
}

impl Known {
    /// `None` if some variables are made up of others.
    pub fn new(cases: f64, covariances: Mat, means: Vec<f64>) -> Option<Self> {
        let log_determinant = Cholesky::new(&covariances)?.log_determinant();
        Some(Self { cases, covariances, means, log_determinant })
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
    mean: usize,
    shift: f64,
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
    solver: Cholesky,
    /// How far off the covariances and means are (the discrepancy).
    pub off: f64,
}

/// What is needed to say how the fit would change with any number.
pub(crate) struct Slopes {
    pub z: Mat,
    /// `Σ⁻¹ Z`
    pub wz: Mat,
    /// `Z' Σ⁻¹ Z`
    k: Mat,
    /// `Z' Σ⁻¹ (Σ - T) Σ⁻¹ Z`, where `T` is what the answers say.
    r: Mat,
    /// `Z' Σ⁻¹` times how far off the means are.
    d: Vec<f64>,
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
        let turned = solver.inverse();
        let trace: f64 = (0..p).map(|i| dot(turned.row(i), known.covariances.row(i))).sum();
        let gap: Vec<f64> = known.means.iter().zip(&implied_means).map(|(a, b)| a - b).collect();
        let far = if self.means { dot(&solver.solve(&gap), &gap) } else { 0.0 };
        let off = solver.log_determinant() + trace + far - known.log_determinant - p as f64;
        off.is_finite().then(|| State { free: free.to_vec(), beta, psi, theta, through, between, centres, shows, with, implied, implied_means, solver, off })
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

    pub fn slopes(&self, known: &Known, means: bool) -> Slopes {
        let (p, m) = (self.implied.rows, self.between.rows);
        let z = Mat::from_fn(p, p + 2 * m, |i, j| {
            if j < p {
                if i == j { 1.0 } else { 0.0 }
            } else if j < p + m {
                self.shows[(i, j - p)]
            } else {
                self.with[(i, j - p - m)]
            }
        });
        let turned = self.inverse();
        let wz = turned.times(&z);
        let flat = z.turned();
        let k = flat.times(&wz);
        let gap: Vec<f64> = known.means.iter().zip(&self.implied_means).map(|(a, b)| a - b).collect();
        let said = if means { Mat::from_fn(p, p, |i, j| known.covariances[(i, j)] + gap[i] * gap[j]) } else { known.covariances.clone() };
        let seen = wz.turned().times(&said.times(&wz));
        let r = Mat::from_fn(k.rows, k.columns, |i, j| k[(i, j)] - seen[(i, j)]);
        let d = if means { (0..k.rows).map(|j| (0..p).map(|i| wz[(i, j)] * gap[i]).sum()).collect() } else { vec![0.0; k.rows] };
        Slopes { z, wz, k, r, d }
    }
}

impl Slopes {
    /// How sharply the likelihood of one row bends with two numbers together.
    #[inline]
    pub fn bend(&self, a: &Turn, b: &Turn) -> f64 {
        a.both(b, &self.k)
    }

    /// How the log-likelihood of one row grows with a number.
    #[inline]
    pub fn pull(&self, a: &Turn) -> f64 {
        a.shift * self.d[a.mean] - a.much * self.r[(a.u, a.v)]
    }

    /// For all numbers that are estimated: the slopes and the information.
    pub fn all(&self, turns: &[(usize, Turn)], free: usize) -> (Vec<f64>, Mat) {
        let (mut pulls, mut bends) = (vec![0.0; free], Mat::zeros(free, free));
        for (n, (i, a)) in turns.iter().enumerate() {
            pulls[*i] += self.pull(a);
            for (j, b) in &turns[..n] {
                let bend = self.bend(a, b);
                bends[(*i.max(j), *i.min(j))] += if i == j { 2.0 * bend } else { bend };
            }
            bends[(*i, *i)] += self.bend(a, a);
        }
        for i in 0..free {
            for j in 0..i {
                bends[(j, i)] = bends[(i, j)];
            }
        }
        (pulls, bends)
    }
}

pub(crate) struct Solved {
    pub state: State,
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
pub(crate) fn climb(layout: &Layout, known: &Known, start: &[f64], rounds: u32, stop: u32) -> Result<Solved, Trouble> {
    let limit = 10f64.powi(-(stop as i32));
    let mut at = layout.state(start, known).ok_or(Trouble::Start)?;
    let mut damping = 0.0f64;
    for round in 1..=rounds {
        let slopes = at.slopes(known, layout.means);
        let (pulls, bends) = slopes.all(&layout.turns(&at), layout.free);
        if layout.free == 0 {
            return Ok(Solved { state: at, rounds: round, bends });
        }
        let most = (0..layout.free).map(|i| bends[(i, i)]).fold(0.0, f64::max);
        loop {
            let damped = Mat::from_fn(layout.free, layout.free, |i, j| bends[(i, j)] + if i == j { damping * bends[(i, i)].max(1e-12 * most) } else { 0.0 });
            let step = Cholesky::new(&damped).map(|c| c.solve(&pulls));
            if let Some(step) = step {
                // The change in standard errors of a single row.
                let far = dot(&step, &pulls).max(0.0).sqrt();
                let gain = 2.0 * dot(&step, &pulls);
                let mut part = 1.0;
                let next = loop {
                    let free: Vec<f64> = at.free.iter().zip(&step).map(|(a, s)| a + part * s).collect();
                    if let Some(next) = layout.state(&free, known).filter(|n| n.off <= at.off - 1e-4 * part * gain + 1e-13 * (1.0 + at.off.abs() + known.log_determinant.abs())) {
                        break Some(next);
                    }
                    part *= 0.5;
                    if part < 1e-3 {
                        break None;
                    }
                };
                if let Some(next) = next {
                    at = next;
                    damping = if part == 1.0 { damping * 0.1 } else { damping };
                    if damping < 1e-8 {
                        damping = 0.0;
                    }
                    if far < limit && part == 1.0 && damping < 1e-3 {
                        let bends = at.slopes(known, layout.means).all(&layout.turns(&at), layout.free).1;
                        return Ok(Solved { state: at, rounds: round, bends });
                    }
                    break;
                }
                // So close that only rounding is left.
                if far < limit * 10.0 {
                    return Ok(Solved { state: at, rounds: round, bends });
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
pub(crate) fn unclear(layout: &Layout, bends: &Mat) -> Option<Vec<usize>> {
    let scale: Vec<f64> = (0..bends.rows).map(|i| bends[(i, i)].sqrt()).collect();
    if let Some(i) = scale.iter().position(|s| !(*s > 0.0)) {
        return Some(vec![i]);
    }
    let even = Mat::from_fn(bends.rows, bends.rows, |i, j| bends[(i, j)] / (scale[i] * scale[j]));
    let (values, vectors) = eigen(&even)?;
    if layout.free == 0 || values[0] > 1e-9 {
        return None;
    }
    let most = (0..bends.rows).map(|i| vectors[(i, 0)].abs()).fold(0.0, f64::max);
    let mut all: Vec<usize> = (0..bends.rows).filter(|i| vectors[(*i, 0)].abs() > 0.3 * most).collect();
    all.sort_by(|a, b| vectors[(*b, 0)].abs().total_cmp(&vectors[(*a, 0)].abs()));
    Some(all)
}
