//! How well a covariance-based model fits, and what would make it fit better.

use mimamsa_data::Progress;
use mimamsa_model::Param;
use rayon::prelude::*;

use super::layout::{Layout, Role, Spot};
use super::solve::{Known, Slopes, State, Turn, dot};
use crate::chance::{chi2_above, chi2_far, normal};
use crate::matrix::{Cholesky, Mat};
use crate::sample::Sample;

/// How well one model fits. NaN stands where there is nothing to say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CbFit {
    /// How many numbers were estimated.
    pub parameters: f64,
    pub freedom: f64,
    pub chi2: f64,
    /// How likely data fits this badly if the model is right.
    pub p: f64,
    pub rmsea: f64,
    /// Its interval of 90%.
    pub rmsea_range: [f64; 2],
    /// How likely it fits this badly if the RMSEA is really 0.05.
    pub close: f64,
    pub gfi: f64,
    pub agfi: f64,
    pub pgfi: f64,
    pub srmr: f64,
    pub nfi: f64,
    pub tli: f64,
    pub cfi: f64,
    pub log_likelihood: f64,
    pub aic: f64,
    pub bic: f64,
    /// For the sample size that is smaller than it looks (Sclove).
    pub abic: f64,
}

/// What a model implies.
pub(crate) struct Implied<'a> {
    pub covariances: &'a Mat,
    pub means: Option<&'a [f64]>,
    pub parameters: f64,
    pub moments: f64,
}

/// The chi² and degrees of freedom of a model in which nothing goes together.
pub(crate) fn nothing(known: &Known) -> [f64; 2] {
    let p = known.covariances.rows;
    let apart: f64 = (0..p).map(|i| known.covariances[(i, i)].ln()).sum();
    [known.cases * (apart - known.log_determinant()), (p * (p - 1) / 2) as f64]
}

pub(crate) fn judge(known: &Known, implied: &Implied, null: [f64; 2]) -> Option<CbFit> {
    let (s, n) = (&known.covariances, known.cases);
    let p = s.rows;
    let solver = Cholesky::new(implied.covariances)?;
    let turned = solver.inverse();
    let gap: Vec<f64> = implied.means.map_or(vec![0.0; p], |m| known.means.iter().zip(m).map(|(a, b)| a - b).collect());
    let trace: f64 = (0..p).map(|i| dot(turned.row(i), s.row(i))).sum::<f64>() + dot(&solver.solve(&gap), &gap);
    let chi2 = (n * (solver.log_determinant() + trace - known.log_determinant() - p as f64)).max(0.0);
    let freedom = implied.moments - implied.parameters;
    let over = (chi2 - freedom).max(0.0);

    // How much of the covariances is reproduced (Jöreskog and Sörbom).
    let seen = turned.times(s);
    let left = Mat::from_fn(p, p, |i, j| seen[(i, j)] - f64::from(u8::from(i == j)));
    let square = |m: &Mat| (0..p).flat_map(|i| (0..p).map(move |j| (i, j))).map(|(i, j)| m[(i, j)] * m[(j, i)]).sum::<f64>();
    let gfi = 1.0 - square(&left) / square(&seen);
    let pairs = (p * (p + 1) / 2) as f64;

    let mut squares: f64 = (0..p).flat_map(|i| (0..=i).map(move |j| (i, j))).map(|(i, j)| (s[(i, j)] - implied.covariances[(i, j)]).powi(2) / (s[(i, i)] * s[(j, j)])).sum();
    squares += gap.iter().enumerate().map(|(i, g)| g * g / s[(i, i)]).sum::<f64>();
    let srmr = (squares / (pairs + if implied.means.is_some() { p as f64 } else { 0.0 })).sqrt();

    let log_likelihood = -0.5 * n * (p as f64 * (2.0 * std::f64::consts::PI).ln() + solver.log_determinant() + trace);
    let far = |below: f64| {
        // How far from a perfect fit there would be this chance of fitting better than this.
        if freedom < 1.0 || chi2_far(chi2, freedom, 0.0) < below {
            return 0.0;
        }
        let (mut low, mut high) = (0.0, chi2.max(1.0));
        while chi2_far(chi2, freedom, high) > below && high < 1e9 {
            high *= 2.0;
        }
        for _ in 0..100 {
            let middle = 0.5 * (low + high);
            if chi2_far(chi2, freedom, middle) > below { low = middle } else { high = middle }
        }
        (0.5 * (low + high) / (n * freedom)).sqrt()
    };
    let only = |value: f64| if freedom > 0.0 { value } else { f64::NAN };
    let ratio = null[0] / null[1];
    Some(CbFit {
        parameters: implied.parameters,
        freedom,
        chi2,
        p: only(chi2_above(chi2, freedom)),
        rmsea: if freedom > 0.0 { (over / (n * freedom)).sqrt() } else { 0.0 },
        rmsea_range: [only(far(0.95)), only(far(0.05))],
        close: only(1.0 - chi2_far(chi2, freedom, 0.0025 * n * freedom)),
        gfi,
        agfi: only(1.0 - pairs / freedom * (1.0 - gfi)),
        pgfi: freedom / pairs * gfi,
        srmr,
        nfi: 1.0 - chi2 / null[0],
        tli: if freedom > 0.0 { (ratio - chi2 / freedom) / (ratio - 1.0) } else { 1.0 },
        cfi: 1.0 - over / (null[0] - null[1]).max(over).max(f64::MIN_POSITIVE),
        log_likelihood,
        aic: 2.0 * implied.parameters - 2.0 * log_likelihood,
        bic: n.ln() * implied.parameters - 2.0 * log_likelihood,
        abic: ((n + 2.0) / 24.0).ln() * implied.parameters - 2.0 * log_likelihood,
    })
}

/// Why a number isn't estimated as the change proposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// It isn't in the model.
    Missing,
    /// A constraint gives it its value.
    Fixed,
    /// It has the same label as others.
    Equal,
}

/// A change to the model, and how much better it would fit.
#[derive(Clone, Debug)]
pub struct Change {
    pub of: Param,
    pub name: String,
    pub reason: Reason,
    /// By how much chi² would fall at least (modification index).
    pub index: f64,
    /// How likely it falls this much if the change isn't needed.
    pub p: f64,
    /// By how much the number would change from what it is now.
    pub change: f64,
    /// The same, standardized.
    pub standard: f64,
}

impl Layout {
    /// All changes that are thought of: where they stand, and why they don't already.
    fn possible(&self, state: &State) -> Vec<(Param, String, Reason, Spot, Turn)> {
        let mut all = Vec::new();
        let taken: std::collections::HashSet<(usize, usize, u8)> = self.numbers.iter().map(|n| key(n.spot)).collect();
        let mut add = |of: Param, spot: Spot, turn: Option<Turn>| {
            let name = of.text(false);
            all.push((of, name, Reason::Missing, spot, turn.unwrap_or_else(|| self.turn(spot, state))));
        };
        let variable = |v: usize| self.variables[v].clone();
        let construct = |c: usize| self.names[c].clone();
        let reflects = |v: usize| self.lifted[v].is_none() || (0..self.constructs).any(|c| self.reflective[c] && self.items[c].contains(&v));
        for v in (0..self.variables.len()).filter(|v| reflects(*v)) {
            for c in (0..self.constructs).filter(|c| self.reflective[*c] && !self.items[*c].contains(&v)) {
                let spot = self.lifted[v].map_or(Spot::Lambda(v, c), |l| Spot::Beta(l, c));
                add(Param::Loading { construct: construct(c), indicator: variable(v) }, spot, None);
            }
        }
        for a in 0..self.variables.len() {
            for b in 0..a {
                let of = Param::ErrorCovariance { a: variable(b), b: variable(a) };
                match (self.lifted[a], self.lifted[b]) {
                    (None, None) if !taken.contains(&key(Spot::Theta(a, b))) => add(of, Spot::Theta(a, b), None),
                    (Some(a), Some(b)) if !taken.contains(&key(Spot::Psi(a.max(b), a.min(b)))) => add(of, Spot::Psi(a.max(b), a.min(b)), None),
                    (Some(l), None) => add(of, Spot::Theta(a, b), Some(self.mixed(b, l))),
                    (None, Some(l)) => add(of, Spot::Theta(a, b), Some(self.mixed(a, l))),
                    _ => {}
                }
            }
        }
        for a in 0..self.constructs {
            for b in (0..a).filter(|b| self.reflective[a] && self.reflective[*b]) {
                if !taken.contains(&key(Spot::Psi(a, b))) {
                    add(Param::Covariance { a: construct(b), b: construct(a) }, Spot::Psi(a, b), None);
                }
            }
            // In a measurement model, paths say the same as covariances.
            for b in (0..self.constructs).filter(|b| *b != a && self.before.iter().any(|b| !b.is_empty())) {
                if !taken.contains(&key(Spot::Beta(a, b))) {
                    add(Param::Path { from: construct(b), to: construct(a) }, Spot::Beta(a, b), None);
                }
            }
        }
        for n in self.numbers.iter().filter(|n| n.given) {
            all.push((n.of.clone(), n.name.clone(), Reason::Fixed, n.spot, self.turn(n.spot, state)));
        }
        for free in 0..self.free {
            let same: Vec<_> = self.numbers.iter().filter(|n| n.role == Role::Free(free)).collect();
            // Of two that are equal, setting one free says all there is to say.
            for n in &same[usize::from(same.len() == 2).min(same.len())..] {
                if same.len() > 1 {
                    all.push((n.of.clone(), n.name.clone(), Reason::Equal, n.spot, self.turn(n.spot, state)));
                }
            }
        }
        all
    }

    /// Which changes would make the model fit better, the best first.
    pub(crate) fn changes(&self, known: &Known, state: &State, slopes: &Slopes, certain: &Mat, from: f64) -> Vec<Change> {
        let turns = self.turns(state);
        let one = |(of, name, reason, spot, turn): (Param, String, Reason, Spot, Turn)| {
            let mut with = vec![0.0; self.free];
            turns.iter().for_each(|(at, t)| with[*at] += slopes.bend(&turn, t));
            let alone = slopes.bend(&turn, &turn);
            let left = alone - (0..self.free).map(|i| with[i] * dot(certain.row(i), &with)).sum::<f64>();
            // What the model can already do by other numbers changes nothing.
            if !(left > 1e-6 * alone) {
                return None;
            }
            let pull = slopes.pull(&turn);
            let index = known.cases * pull * pull / left;
            (index >= from).then(|| Change { of, name, reason, index, p: chi2_above(index, 1.0), change: pull / left, standard: pull / left * self.scale(spot, state) })
        };
        let mut all: Vec<Change> = self.possible(state).into_par_iter().filter_map(one).collect();
        all.sort_by(|a, b| b.index.total_cmp(&a.index));
        all
    }

    /// What a number at this place is multiplied with to standardize it.
    pub(crate) fn scale(&self, spot: Spot, state: &State) -> f64 {
        let latent = |l: usize| state.between[(l, l)].sqrt();
        let shown = |v: usize| state.implied[(v, v)].sqrt();
        match spot {
            Spot::Lambda(v, l) => latent(l) / shown(v),
            Spot::Beta(to, from) => latent(from) / latent(to),
            Spot::Psi(a, b) if a == b => 1.0 / state.between[(a, a)],
            Spot::Psi(a, b) => 1.0 / (state.psi[(a, a)] * state.psi[(b, b)]).sqrt(),
            Spot::Theta(a, b) if a == b => 1.0 / state.implied[(a, a)],
            Spot::Theta(a, b) => {
                let error = |v: usize| self.lifted[v].map_or(state.theta[(v, v)], |l| state.psi[(l, l)]);
                1.0 / (error(a) * error(b)).sqrt()
            }
            Spot::Nu(v) => 1.0 / shown(v),
            Spot::Alpha(l) => 1.0 / latent(l),
        }
    }

    /// How far each covariance is from what the model implies, in standard
    /// errors of that difference.
    pub(crate) fn residuals(&self, known: &Known, state: &State, certain: &Mat) -> Mat {
        let (s, p) = (&known.covariances, self.variables.len());
        let Slopes { z, wz, .. } = &state.slopes(known, self.means);
        let y = s.times(wz);
        let q = wz.turned().times(&y);
        let turns = self.turns(state);
        // How uncertain the numbers are, if the covariances vary as the answers say.
        let mut b = Mat::zeros(self.free, self.free);
        for (i, t) in &turns {
            for (j, o) in &turns {
                b[(*i, *j)] += t.both(o, &q);
            }
        }
        let cell = |(i, j): (usize, usize)| {
            let (mut g, mut c) = (vec![0.0; self.free], vec![0.0; self.free]);
            for (at, t) in &turns {
                g[*at] += t.at(z, i, j);
                c[*at] += t.at(&y, i, j);
            }
            let vg: Vec<f64> = (0..self.free).map(|a| dot(certain.row(a), &g)).collect();
            let usual = s[(i, i)] * s[(j, j)] + s[(i, j)].powi(2);
            let varies = usual - 2.0 * dot(&vg, &c) + (0..self.free).map(|a| vg[a] * dot(b.row(a), &vg)).sum::<f64>();
            // What is reproduced exactly has no error.
            if varies > 1e-7 * usual { (s[(i, j)] - state.implied[(i, j)]) / (varies / known.cases).sqrt() } else { f64::NAN }
        };
        let cells: Vec<(usize, usize)> = (0..p).flat_map(|i| (0..=i).map(move |j| (i, j))).collect();
        let values: Vec<f64> = cells.into_par_iter().map(cell).collect();
        Mat::from_fn(p, p, |i, j| values[i.max(j) * (i.max(j) + 1) / 2 + i.min(j)])
    }
}

/// The same place, whatever the order of its two parts was.
fn key(spot: Spot) -> (usize, usize, u8) {
    match spot {
        Spot::Lambda(a, b) => (a, b, 0),
        Spot::Beta(a, b) => (a, b, 1),
        Spot::Psi(a, b) => (a, b, 2),
        Spot::Theta(a, b) => (a, b, 3),
        Spot::Nu(a) => (a, 0, 4),
        Spot::Alpha(a) => (a, 0, 5),
    }
}

/// Whether the answers are normally distributed together (Mardia). Maximum
/// likelihood supposes that they are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mardia {
    /// NaN if it would take too long, as for everything that follows from it.
    pub skewness: f64,
    pub skewness_chi2: f64,
    pub skewness_freedom: f64,
    pub skewness_p: f64,
    pub kurtosis: f64,
    pub kurtosis_z: f64,
    pub kurtosis_p: f64,
}

/// Skewness goes through each row this many times at most, for all rows together.
const MOST: f64 = 3e10;

pub(crate) fn mardia(sample: &Sample, progress: &Progress) -> Result<Option<Mardia>, String> {
    let (n, p) = (sample.cases as f64, sample.means.len());
    let over = (n - 1.0) / n;
    let Some(solver) = Cholesky::new(&Mat::from_fn(p, p, |i, j| sample.correlations[(i, j)] * over)) else { return Ok(None) };
    let triples = (p * (p + 1) * (p + 2) / 6) as f64;
    let full = triples * n <= MOST;
    let Some((cubes, fourth)) = sample.shape(&solver, full, progress)? else { return Ok(None) };
    let size = p as f64;
    let skewness = if full { cubes / (n * n) } else { f64::NAN };
    let kurtosis = fourth / n;
    let z = (kurtosis - size * (size + 2.0)) / (8.0 * size * (size + 2.0) / n).sqrt();
    Ok(Some(Mardia {
        skewness,
        skewness_chi2: n * skewness / 6.0,
        skewness_freedom: triples,
        skewness_p: chi2_above(n * skewness / 6.0, triples),
        kurtosis,
        kurtosis_z: z,
        kurtosis_p: 2.0 * normal(-z.abs()),
    }))
}
