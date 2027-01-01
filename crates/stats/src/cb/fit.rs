//! How well a covariance-based model fits, and what would make it fit better.

use mimamsa_data::Progress;
use mimamsa_model::Param;
use rayon::prelude::*;

use super::Estimator;
use super::core::Core;
use super::layout::{Layout, Role, Spot};
use super::solve::{Sides, State, Turn, dot};
use super::weigh::{Even, at, changed, gaps};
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

/// How chi² is made smaller or larger to allow for answers that aren't
/// normally distributed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scaling {
    /// What chi² is divided by.
    pub factor: f64,
    /// What is then added to it. 0 if that isn't part of the method.
    pub shift: f64,
    /// The degrees of freedom that it is compared with.
    pub freedom: f64,
    /// By how much chi² is too large on average, whatever the method is. What
    /// difference tests need.
    pub correction: f64,
}

impl Scaling {
    /// From the traces of `U Γ` and of its square.
    pub(crate) fn new(estimator: Estimator, freedom: f64, one: f64, two: f64) -> Self {
        let correction = one / freedom;
        match estimator {
            Estimator::Mlmv => {
                let much = (freedom / two).sqrt();
                Self { factor: 1.0 / much, shift: freedom - much * one, freedom, correction }
            }
            Estimator::Mlmvs => Self { factor: two / one, shift: 0.0, freedom: one * one / two, correction },
            _ => Self { factor: correction, shift: 0.0, freedom, correction },
        }
    }

    pub(crate) fn apply(&self, chi2: f64) -> f64 {
        chi2 / self.factor + self.shift
    }
}

/// How well a model fits once chi² is scaled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scaled {
    /// Of the model and of one in which nothing goes together, by the scaled
    /// chi². What doesn't depend on it is NaN.
    pub fit: [CbFit; 2],
    pub scaling: [Scaling; 2],
    /// RMSEA, CFI and TLI as they would be in the whole population
    /// (Brosseau-Liard and Savalei). MLMVS has none.
    pub robust: Option<CbFit>,
}

/// How well a model fits, as it stands and scaled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CbFits {
    /// Of the model, and of one in which nothing goes together.
    pub plain: [CbFit; 2],
    pub scaled: Option<Scaled>,
}

impl std::ops::Index<usize> for CbFits {
    type Output = CbFit;

    fn index(&self, which: usize) -> &CbFit {
        &self.plain[which]
    }
}

/// A difference in chi² between two models, one of which is a special case of
/// the other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Difference {
    pub chi2: f64,
    pub freedom: f64,
    /// How likely the special case fits this much worse if it is right.
    pub p: f64,
    /// What the difference was divided by, if chi² is scaled.
    pub factor: Option<f64>,
}

impl CbFits {
    /// The fit that results are judged by.
    pub fn best(&self) -> &CbFit {
        self.scaled.as_ref().map_or(&self.plain[0], |s| &s.fit[0])
    }

    /// How much worse a special case of this model fits. `None` if it has no
    /// more degrees of freedom. The chi² of scaled tests isn't a number if
    /// they can't say (Satorra and Bentler 2001).
    pub fn against(&self, special: &Self) -> Option<Difference> {
        let (a, b) = (&self.plain[0], &special.plain[0]);
        let freedom = b.freedom - a.freedom;
        if !(freedom > 0.0) {
            return None;
        }
        let mut drop = Difference { chi2: b.chi2 - a.chi2, freedom, p: f64::NAN, factor: None };
        if let Some(special) = special.scaled {
            let own = self.scaled.map_or(1.0, |s| s.scaling[0].correction);
            let factor = (b.freedom * special.scaling[0].correction - a.freedom * own) / freedom;
            drop.chi2 = if factor > 0.0 { drop.chi2 / factor } else { f64::NAN };
            drop.factor = Some(factor);
        }
        if drop.chi2.is_finite() {
            drop.chi2 = drop.chi2.max(0.0);
            drop.p = chi2_above(drop.chi2, freedom);
        }
        Some(drop)
    }
}

/// What indices that compare models are worked out from.
struct Against {
    chi2: f64,
    freedom: f64,
    /// The same of a model in which nothing goes together.
    null: [f64; 2],
}

impl Against {
    fn cfi(&self) -> f64 {
        let over = (self.chi2 - self.freedom).max(0.0);
        1.0 - over / (self.null[0] - self.null[1]).max(over).max(f64::MIN_POSITIVE)
    }

    fn tli(&self) -> f64 {
        let ratio = self.null[0] / self.null[1];
        if self.freedom > 0.0 { (ratio - self.chi2 / self.freedom) / (ratio - 1.0) } else { 1.0 }
    }
}

/// The RMSEA, its interval and how likely the fit is close.
struct Closeness {
    /// The chi² that the interval is from.
    chi2: f64,
    freedom: f64,
    /// Rows, and groups.
    size: [f64; 2],
    /// What distances were divided by.
    factor: f64,
}

impl Closeness {
    /// How far from a perfect fit there would be this chance of fitting better than this.
    fn far(&self, below: f64) -> f64 {
        let (chi2, freedom) = (self.chi2, self.freedom);
        if !(freedom >= 1.0) || chi2_far(chi2, freedom, 0.0) < below {
            return if freedom > 0.0 { 0.0 } else { f64::NAN };
        }
        let (mut low, mut high) = (0.0, chi2.max(1.0));
        while chi2_far(chi2, freedom, high) > below && high < 1e9 {
            high *= 2.0;
        }
        for _ in 0..100 {
            let middle = 0.5 * (low + high);
            if chi2_far(chi2, freedom, middle) > below { low = middle } else { high = middle }
        }
        (self.factor * 0.5 * (low + high) / (self.size[0] * freedom) * self.size[1]).sqrt()
    }

    fn close(&self) -> f64 {
        if self.freedom > 0.0 { 1.0 - chi2_far(self.chi2, self.freedom, 0.0025 * self.size[0] * self.freedom / self.factor / self.size[1]) } else { f64::NAN }
    }
}

fn rmsea(chi2: f64, freedom: f64, correction: f64, size: [f64; 2]) -> f64 {
    if freedom > 0.0 { ((chi2 / freedom - correction).max(0.0) / size[0] * size[1]).sqrt() } else { 0.0 }
}

/// The rows as the RMSEA counts them, and the groups.
pub(crate) fn size(sides: &Sides) -> [f64; 2] {
    [sides.counts(), sides.layouts.len() as f64]
}

/// How well a model fits by its plain chi².
pub(crate) fn judge(sides: &Sides, core: &Core, null: [f64; 2], estimator: Estimator) -> CbFit {
    let (chi2, freedom, n) = (core.chi2, core.freedom, sides.cases());
    let size = size(sides);
    let parameters = sides.free() as f64;
    let (mut gfi, mut srmr, mut log_likelihood, mut pairs) = (0.0, 0.0, 0.0, 0.0);
    for ((layout, known), state) in sides.each().zip(&core.at.states) {
        let (s, p, share) = (&known.covariances, layout.variables.len(), known.cases / n);
        // How much of the covariances is reproduced (Jöreskog and Sörbom).
        let part = |state: Option<&State>, of: &State| {
            let mut all = gaps(known, state, layout.means);
            all[..if layout.means { p } else { 0 }].fill(0.0);
            if let Some(even) = Even::of(known, Some(of)) {
                even.turn(p, layout.means, &mut all);
            }
            dot(&all, &all)
        };
        gfi += share * (1.0 - part(Some(state), state) / part(None, state));
        let own = (p * (p + 1) / 2) as f64;
        pairs += own;
        let gap: Vec<f64> = known.means.iter().zip(&state.implied_means).map(|(a, b)| a - b).collect();
        let mut squares: f64 = (0..p).flat_map(|i| (0..=i).map(move |j| (i, j))).map(|(i, j)| (s[(i, j)] - state.implied[(i, j)]).powi(2) / (s[(i, i)] * s[(j, j)])).sum();
        if layout.means {
            squares += gap.iter().enumerate().map(|(i, g)| g * g / s[(i, i)]).sum::<f64>();
        }
        srmr += share * (squares / (own + if layout.means { p as f64 } else { 0.0 })).sqrt();
        let left = state.off + known.log_determinant() + p as f64;
        log_likelihood -= 0.5 * known.cases * (p as f64 * (2.0 * std::f64::consts::PI).ln() + left);
    }
    if !estimator.is_likelihood() {
        log_likelihood = f64::NAN;
    }
    let only = |value: f64| if freedom > 0.0 { value } else { f64::NAN };
    // Unweighted, the squares don't add up to a chi² that is known.
    let known = !matches!(estimator, Estimator::Uls | Estimator::Dwls);
    let (against, close) = (Against { chi2, freedom, null }, Closeness { chi2, freedom, size, factor: 1.0 });
    let sure = |value: f64| if known { only(value) } else { f64::NAN };
    CbFit {
        parameters,
        freedom,
        chi2,
        p: sure(chi2_above(chi2, freedom)),
        rmsea: rmsea(chi2, freedom, 1.0, size),
        rmsea_range: [sure(close.far(0.95)), sure(close.far(0.05))],
        close: sure(close.close()),
        gfi,
        agfi: only(1.0 - pairs / freedom * (1.0 - gfi)),
        pgfi: freedom / pairs * gfi,
        srmr,
        nfi: 1.0 - chi2 / null[0],
        tli: against.tli(),
        cfi: against.cfi(),
        log_likelihood,
        aic: 2.0 * parameters - 2.0 * log_likelihood,
        bic: n.ln() * parameters - 2.0 * log_likelihood,
        abic: ((n + 2.0) / 24.0).ln() * parameters - 2.0 * log_likelihood,
    }
}

/// The chi² of a model and of one in which nothing goes together, with how
/// each is scaled.
pub(crate) struct Both {
    chi2: [f64; 2],
    freedom: [f64; 2],
    parameters: [f64; 2],
    scaling: [Scaling; 2],
}

pub(crate) fn compared(model: &Core, null: &Core, scaling: [Scaling; 2]) -> Both {
    Both { chi2: [model.chi2, null.chi2], freedom: [model.freedom, null.freedom], parameters: [model.free.len() as f64, null.free.len() as f64], scaling }
}

const NOTHING: CbFit = CbFit {
    parameters: f64::NAN,
    freedom: f64::NAN,
    chi2: f64::NAN,
    p: f64::NAN,
    rmsea: f64::NAN,
    rmsea_range: [f64::NAN; 2],
    close: f64::NAN,
    gfi: f64::NAN,
    agfi: f64::NAN,
    pgfi: f64::NAN,
    srmr: f64::NAN,
    nfi: f64::NAN,
    tli: f64::NAN,
    cfi: f64::NAN,
    log_likelihood: f64::NAN,
    aic: f64::NAN,
    bic: f64::NAN,
    abic: f64::NAN,
};

/// How well the model fits by its scaled chi², or how the other one does.
pub(crate) fn scaled(all: &Both, size: [f64; 2], other: bool) -> CbFit {
    let at = usize::from(other);
    let chi2 = [0, 1].map(|i| all.scaling[i].apply(all.chi2[i]));
    let (own, freedom) = (chi2[at], all.scaling[at].freedom);
    let against = Against { chi2: own, freedom, null: [chi2[1], all.scaling[1].freedom] };
    // What is only scaled can as well be compared with a chi² of more or
    // fewer degrees of freedom.
    let close = if all.scaling[at].shift == 0.0 {
        Closeness { chi2: all.chi2[at], freedom: all.scaling[at].correction * all.freedom[at], size, factor: 1.0 }
    } else {
        Closeness { chi2: own, freedom, size, factor: 1.0 }
    };
    CbFit {
        parameters: all.parameters[at],
        freedom,
        chi2: own,
        p: chi2_above(own, freedom),
        rmsea: rmsea(own, freedom, 1.0, size),
        rmsea_range: [close.far(0.95), close.far(0.05)],
        close: close.close(),
        nfi: 1.0 - own / chi2[1],
        tli: against.tli(),
        cfi: against.cfi(),
        ..NOTHING
    }
}

/// RMSEA, CFI and TLI as they would be in the whole population.
pub(crate) fn robust(all: &Both, size: [f64; 2], estimator: Estimator) -> Option<CbFit> {
    if estimator == Estimator::Mlmvs {
        return None;
    }
    let (chi2, freedom) = (all.chi2, all.freedom);
    let c = all.scaling.map(|s| s.correction);
    // lavaan leaves them alone if one of them is 1.
    let used = if c.iter().any(|c| (c - 1.0).abs() < 1e-9) { [1.0; 2] } else { c };
    let over = (chi2[0] - used[0] * freedom[0]).max(0.0);
    let most = (chi2[1] - used[1] * freedom[1]).max(over).max(f64::MIN_POSITIVE);
    let tli = 1.0 - (chi2[0] - used[0] * freedom[0]) * freedom[1] / ((chi2[1] - used[1] * freedom[1]) * freedom[0]);
    let close = Closeness { chi2: all.scaling[0].apply(chi2[0]), freedom: freedom[0], size, factor: all.scaling[0].factor };
    Some(CbFit { rmsea: rmsea(chi2[0], freedom[0], c[0], size), rmsea_range: [close.far(0.95), close.far(0.05)], close: close.close(), tli, cfi: 1.0 - over / most, ..NOTHING })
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
    fn possible(&self, sides: &Sides, group: usize, state: &State) -> Vec<(Param, String, Reason, Spot, Turn)> {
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
            let same: Vec<(usize, &super::Number)> = sides.layouts.iter().enumerate().flat_map(|(g, l)| l.numbers.iter().map(move |n| (g, n))).filter(|(_, n)| n.role == Role::Free(free)).collect();
            // Of two that are equal, setting one free says all there is to say.
            for (_, n) in same[usize::from(same.len() == 2)..].iter().filter(|(g, _)| same.len() > 1 && *g == group) {
                all.push((n.of.clone(), n.name.clone(), Reason::Equal, n.spot, self.turn(n.spot, state)));
            }
        }
        all
    }

    /// Which changes to one group's model would make all fit better, the best first.
    pub(crate) fn changes(&self, sides: &Sides, core: &Core, group: usize, from: f64) -> Vec<Change> {
        let (known, state) = (&sides.knowns[group], &core.at.states[group]);
        let share = known.cases / sides.cases();
        let (turns, slopes) = (self.turns(state), state.slopes(known, self.means));
        let laid = slopes.laid(&turns, self.free);
        let one = |(of, name, reason, spot, turn): (Param, String, Reason, Spot, Turn)| {
            let (with, alone) = slopes.bends(&turn, &turns, &laid, self.free);
            let way: Vec<f64> = (0..self.free).map(|i| dot(core.bread.row(i), &with)).collect();
            let left = alone - share * dot(&way, &with);
            // What the model can already do by other numbers changes nothing.
            if !(left > 1e-6 * alone) {
                return None;
            }
            let pull = slopes.pull(&turn);
            let varies = match &core.meat {
                None => left,
                // How much the slope varies if nothing is supposed about the answers.
                Some(meat) => {
                    let even = Even::of(known, Some(state))?;
                    let mut own = vec![0.0; self.moments()];
                    changed(&turn, &slopes.z, self.means, &mut own);
                    even.turn(self.variables.len(), self.means, &mut own);
                    let around = &meat.around[group];
                    let whole: f64 = (0..self.free).map(|i| way[i] * dot(meat.slopes.row(i), &way)).sum();
                    around.itself(&own) - 2.0 * share * dot(&way, &around.with(&own)) + share * whole
                }
            };
            let index = known.counts * pull * pull / varies;
            (index >= from && index.is_finite()).then(|| Change { of, name, reason, index, p: chi2_above(index, 1.0), change: pull / left, standard: pull / left * self.scale(spot, state) })
        };
        let mut all: Vec<Change> = self.possible(sides, group, state).into_par_iter().filter_map(one).collect();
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

    /// How far each covariance of a group is from what the model implies, in
    /// standard errors of that difference.
    pub(crate) fn residuals(&self, sides: &Sides, core: &Core, group: usize) -> Mat {
        let (known, state) = (&sides.knowns[group], &core.at.states[group]);
        let (s, p, all) = (&known.covariances, self.variables.len(), sides.cases());
        let share = known.cases / all;
        let (turns, z) = (self.turns(state), state.columns());
        // How uncertain the numbers are, if the covariances vary as the answers
        // say, or as they do if answers are normally distributed.
        let usual: Option<(Mat, Mat)> = core.meat.is_none().then(|| {
            let mut slopes = Mat::zeros(self.free, self.free);
            let mut own = Mat::zeros(0, 0);
            for (g, ((layout, known), state)) in sides.each().zip(&core.at.states).enumerate() {
                let of = state.slopes(known, layout.means);
                let Some(wz) = of.wz() else { continue };
                let y = known.covariances.times(wz);
                let q = wz.turned().times(&y);
                let turns = layout.turns(state);
                for (i, t) in &turns {
                    for (j, o) in &turns {
                        slopes[(*i, *j)] += known.cases / all * t.both(o, &q);
                    }
                }
                if g == group {
                    own = y;
                }
            }
            (slopes, own)
        });
        let slopes = match (&usual, &core.meat) {
            (Some((slopes, _)), _) => slopes,
            (_, Some(meat)) => &meat.slopes,
            _ => &core.bread,
        };
        let cell = |(i, j): (usize, usize)| {
            let mut g = vec![0.0; self.free];
            turns.iter().for_each(|(at, t)| g[*at] += t.at(&z, i, j));
            let (c, alone) = match (&usual, &core.meat) {
                (Some((_, y)), _) => {
                    let mut c = vec![0.0; self.free];
                    turns.iter().for_each(|(at, t)| c[*at] += t.at(y, i, j));
                    (c, s[(i, i)] * s[(j, j)] + s[(i, j)].powi(2))
                }
                (_, Some(meat)) => meat.around[group].cell(if self.means { p } else { 0 } + at(i, j)),
                _ => return f64::NAN,
            };
            let vg: Vec<f64> = (0..self.free).map(|a| dot(core.bread.row(a), &g)).collect();
            let varies = alone - 2.0 * share * dot(&vg, &c) + share * (0..self.free).map(|a| vg[a] * dot(slopes.row(a), &vg)).sum::<f64>();
            // What is reproduced exactly has no error.
            if varies > 1e-7 * alone { (s[(i, j)] - state.implied[(i, j)]) / (varies / known.cases).sqrt() } else { f64::NAN }
        };
        let cells: Vec<(usize, usize)> = (0..p).flat_map(|i| (0..=i).map(move |j| (i, j))).collect();
        let values: Vec<f64> = cells.into_par_iter().map(cell).collect();
        Mat::from_fn(p, p, |i, j| values[at(i, j)])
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
