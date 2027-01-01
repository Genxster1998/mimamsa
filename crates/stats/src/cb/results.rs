//! An estimated covariance-based model: its numbers, how sure they are, and
//! all that follows from them.

use mimamsa_data::Progress;

use super::core::{Core, Ground, begin, fits, list};
use super::fit::{CbFits, Change, Mardia, mardia};
use super::layout::{Layout, Role, Spot};
use super::product::Off;
use super::solve::{Known, Sides, Solved, State, climb, dot};
use super::{CbSem, Start};
use crate::chance::normal;
use crate::matrix::Mat;
use crate::pls::{alpha, ave, htmt, rho_c};
use crate::sample::{Line, Sample};

/// A number, and how sure it is. Errors are 0 for what isn't estimated.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Estimated {
    pub value: f64,
    pub error: f64,
    /// As if everything had a standard deviation of 1.
    pub standard: f64,
    pub standard_error: f64,
}

impl Estimated {
    /// How many standard errors it is from zero. NaN if it isn't estimated.
    pub fn z(&self) -> f64 {
        if self.error > 0.0 { self.value / self.error } else { f64::NAN }
    }

    /// How likely it is this far from zero if it is zero.
    pub fn p(&self) -> f64 {
        2.0 * normal(-self.z().abs())
    }
}

/// What each construct (rows) does to each other one (columns).
#[derive(Clone, Debug, Default)]
pub struct Effects(pub Vec<Vec<Estimated>>);

#[derive(Clone, Debug, Default)]
pub struct CbEstimate {
    pub rounds: u32,
    /// In the order of `Layout::numbers`.
    pub numbers: Vec<Estimated>,
    /// Where the estimation began.
    pub began: Vec<f64>,
    pub total: Effects,
    pub indirect: Effects,
    /// Along each of `Layout::chains`.
    pub specific: Vec<Estimated>,
    /// For each of `Layout::moderated`: the effect of the product, and how
    /// strong the path is wherever `Layout::holds` holds the moderator.
    pub slopes: Vec<Vec<Estimated>>,
    /// The explained variance of each construct. NaN if no path leads to it.
    pub r2: Vec<f64>,
    /// The same of each variable.
    pub item_r2: Vec<f64>,
    /// How the constructs go together, as the model implies.
    pub covariances: Mat,
    pub correlations: Mat,
    pub means: Vec<f64>,
    /// Of each construct's indicators, as in `Layout::items`. For a formative
    /// one, these are weights.
    pub loadings: Vec<Vec<f64>>,
    pub alpha: Vec<f64>,
    /// From the covariances of the indicators and not from their correlations.
    pub raw_alpha: Vec<f64>,
    pub rho_c: Vec<f64>,
    pub ave: Vec<f64>,
    pub htmt: Mat,
    /// Of this model, and of one in which nothing goes together. For several
    /// groups, it is that of all of them.
    pub fit: CbFits,
    /// How many rows it is from, and what they add to chi².
    pub cases: usize,
    pub chi2: f64,
    /// Of the variables: in the answers, and as the model implies.
    pub observed: Mat,
    pub implied: Mat,
    pub observed_means: Vec<f64>,
    pub implied_means: Vec<f64>,
    /// How far the two are apart, in standard errors.
    pub residuals: Mat,
    /// What would make the model fit better.
    pub changes: Vec<Change>,
    pub mardia: Option<Mardia>,
    /// How much each variable (columns) counts in each construct's score.
    pub scoring: Mat,
    /// What is odd about the results.
    pub notes: Vec<String>,
}

/// A model that was estimated in several groups at once.
#[derive(Clone, Debug, Default)]
pub struct CbGroups {
    pub each: Vec<CbEstimate>,
    pub fit: CbFits,
    /// How each two groups differ.
    pub contrasts: Vec<Contrast>,
}

/// By how much the results of one group are larger than those of another.
#[derive(Clone, Debug, Default)]
pub struct Contrast {
    pub groups: [usize; 2],
    /// In the order of `Layout::numbers`.
    pub numbers: Vec<Estimated>,
    pub total: Effects,
    pub indirect: Effects,
    pub specific: Vec<Estimated>,
    pub slopes: Vec<Vec<Estimated>>,
}

/// Everything that is worked out from the numbers of a model.
pub(crate) struct Derived {
    /// For each number.
    pub standard: Vec<f64>,
    /// From each construct to each construct, row after row.
    pub total: Vec<f64>,
    pub indirect: Vec<f64>,
    pub specific: Vec<f64>,
    pub slopes: Vec<f64>,
    pub total_standard: Vec<f64>,
    pub indirect_standard: Vec<f64>,
    pub specific_standard: Vec<f64>,
    pub slopes_standard: Vec<f64>,
}

impl Derived {
    fn all(&self) -> Vec<f64> {
        let raw = [&self.total, &self.indirect, &self.specific, &self.slopes];
        let even = [&self.total_standard, &self.indirect_standard, &self.specific_standard, &self.slopes_standard];
        std::iter::once(&self.standard).chain(raw).chain(even).flatten().copied().collect()
    }
}

impl Layout {
    /// `off` is from `Layout::off`.
    pub(crate) fn derive(&self, state: &State, off: &[Off]) -> Derived {
        let k = self.constructs;
        let size: Vec<f64> = (0..k).map(|c| state.between[(c, c)].sqrt()).collect();
        let pairs = || (0..k).flat_map(|from| (0..k).map(move |to| (from, to)));
        let total = |(from, to): (usize, usize)| state.through[(to, from)] - f64::from(u8::from(from == to));
        let indirect = |(from, to): (usize, usize)| total((from, to)) - state.beta[(to, from)];
        let even = |(from, to): (usize, usize)| size[from] / size[to];
        let along = |way: &Vec<usize>| way.windows(2).map(|s| state.beta[(s[1], s[0])]).product::<f64>();
        let [slopes, slopes_standard] = self.slopes(state, off);
        Derived {
            slopes,
            slopes_standard,
            standard: self.numbers.iter().enumerate().map(|(i, n)| if self.value(&state.free, i) == 0.0 { 0.0 } else { self.value(&state.free, i) * self.scale(n.spot, state) }).collect(),
            total: pairs().map(total).collect(),
            indirect: pairs().map(indirect).collect(),
            specific: self.chains.iter().map(along).collect(),
            total_standard: pairs().map(|p| total(p) * even(p)).collect(),
            indirect_standard: pairs().map(|p| indirect(p) * even(p)).collect(),
            specific_standard: self.chains.iter().map(|w| along(w) * even((w[0], w[w.len() - 1]))).collect(),
        }
    }

    /// Standardized loadings or weights of each construct's indicators.
    pub(crate) fn loadings(&self, standard: &[f64]) -> Vec<Vec<f64>> {
        let of = |c: usize, v: usize| {
            let spot = match self.lifted[v] {
                Some(l) if self.reflective[c] => Spot::Beta(l, c),
                Some(l) => Spot::Beta(c, l),
                None => Spot::Lambda(v, c),
            };
            self.numbers.iter().position(|n| n.spot == spot).map_or(f64::NAN, |at| standard[at])
        };
        (0..self.constructs).map(|c| self.items[c].iter().map(|v| of(c, *v)).collect()).collect()
    }

    pub(crate) fn r2(&self, state: &State) -> Vec<f64> {
        (0..self.constructs).map(|c| if self.is_explained(c) { 1.0 - state.psi[(c, c)] / state.between[(c, c)] } else { f64::NAN }).collect()
    }

    fn all_r2(&self, state: &State) -> Vec<f64> {
        let error = |v: usize| self.lifted[v].map_or(state.theta[(v, v)], |l| state.psi[(l, l)]);
        (0..self.variables.len()).map(|v| 1.0 - error(v) / state.implied[(v, v)]).collect()
    }
}

/// The values of everything in `Derived`, and how each changes with the
/// numbers that are estimated.
struct Steep {
    flat: Vec<f64>,
    slopes: Mat,
}

impl Steep {
    fn new(layout: &Layout, known: &Known, state: &State, certain: &Mat, off: &[Off]) -> Self {
        let flat = layout.derive(state, off).all();
        let mut slopes = Mat::zeros(flat.len(), layout.free);
        let mut own: Vec<usize> = layout.numbers.iter().filter_map(|n| if let Role::Free(at) = n.role { Some(at) } else { None }).collect();
        own.sort_unstable();
        own.dedup();
        for at in own {
            // Small, as standardized values change fast where a variance is close to zero.
            let step = 1e-5 * (certain[(at, at)].sqrt()).min(1.0 + state.free[at].abs());
            let moved = |by: f64| {
                let mut free = state.free.clone();
                free[at] += by * step;
                layout.state(&free, known).map(|s| layout.derive(&s, off).all())
            };
            if let [Some(far), Some(up), Some(down), Some(back)] = [2.0, 1.0, -1.0, -2.0].map(moved) {
                for i in 0..flat.len() {
                    slopes[(i, at)] = (8.0 * (up[i] - down[i]) - (far[i] - back[i])) / (12.0 * step);
                }
            }
        }
        Self { flat, slopes }
    }
}

/// How sure something is that changes with the numbers like this.
fn error(slopes: &[f64], value: f64, core: &Core) -> f64 {
    let error = ((0..slopes.len()).map(|i| slopes[i] * dot(core.certain.row(i), slopes)).sum::<f64>().max(0.0) / core.rows).sqrt();
    // What is the same whatever the numbers are, such as the loading of an only indicator.
    if error < 1e-9 * (1.0 + value.abs()) { 0.0 } else { error }
}

/// What `Derived` has besides the standardized numbers.
struct Ordered {
    standard: Vec<(f64, f64)>,
    total: Effects,
    indirect: Effects,
    specific: Vec<Estimated>,
    slopes: Vec<Vec<Estimated>>,
}

/// Puts a list like `Derived` in order.
fn in_order(layout: &Layout, all: &[(f64, f64)]) -> Ordered {
    let (k, chains) = (layout.constructs, layout.chains.len());
    let squares = k * k;
    let first = layout.numbers.len();
    let second = first + (all.len() - first) / 2;
    let at = |skip: usize| Estimated { value: all[first + skip].0, error: all[first + skip].1, standard: all[second + skip].0, standard_error: all[second + skip].1 };
    let mut next = 2 * squares + chains;
    let slopes = layout.moderated.iter().map(|m| {
        let own = next..next + 1 + layout.holds[m.moderator].len();
        next = own.end;
        own.map(at).collect()
    });
    let table = |skip: usize| Effects((0..k).map(|a| (0..k).map(|b| at(skip + a * k + b)).collect()).collect());
    Ordered { standard: all[..first].to_vec(), total: table(0), indirect: table(squares), specific: (0..chains).map(|i| at(2 * squares + i)).collect(), slopes: slopes.collect() }
}

fn can_estimate(layout: &Layout, samples: &[Sample]) -> Result<(), String> {
    if layout.means && samples.iter().any(|s| !s.has_means()) {
        return Err("The means of the indicators aren't in this matrix. Estimate the model without means.".into());
    }
    Ok(())
}

/// Estimates a model from a sample.
pub fn estimate_cb(layout: &Layout, sample: &Sample, how: &CbSem, progress: &Progress) -> Result<CbEstimate, String> {
    let one = std::slice::from_ref(layout);
    let mut all = estimate_cb_groups(one, std::slice::from_ref(sample), how, progress)?;
    Ok(all.each.remove(0))
}

/// Estimates a model in several groups of rows at once. The groups may share
/// some of their numbers, as `Layout::alike` has it.
pub fn estimate_cb_groups(layouts: &[Layout], samples: &[Sample], how: &CbSem, progress: &Progress) -> Result<CbGroups, String> {
    can_estimate(&layouts[0], samples)?;
    estimate_on(&Ground::new(layouts, samples, how.estimator, progress)?, layouts, samples, how, progress)
}

/// The same where it is already known how the answers vary.
pub(crate) fn estimate_on(ground: &Ground, layouts: &[Layout], samples: &[Sample], how: &CbSem, progress: &Progress) -> Result<CbGroups, String> {
    let sides = Sides { layouts, knowns: &ground.knowns };
    let core = Core::new(&sides, &ground.varies, how, progress)?;
    let fit = fits(&sides, &ground.varies, &core, how, progress)?;
    let centres = layouts[0].centres(&samples.iter().zip(&ground.knowns).map(|(s, k)| (s.cases as f64, k.means.as_slice())).collect::<Vec<_>>());
    let mut steep = Vec::new();
    let mut each = Vec::new();
    for (group, sample) in samples.iter().enumerate() {
        progress.check()?;
        let off = layouts[group].off(centres.as_ref(), &ground.knowns[group].means);
        let own = Steep::new(&layouts[group], &ground.knowns[group], &core.at.states[group], &core.certain, &off);
        each.push(details(&sides, &core, group, sample, how, &own, fit, progress)?);
        steep.push(own);
    }
    let pairs = (0..samples.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
    let contrasts = pairs.map(|(a, b)| contrast(layouts, [a, b], [&steep[a], &steep[b]], [&each[a], &each[b]], &core)).collect();
    Ok(CbGroups { each, fit, contrasts })
}

fn contrast(layouts: &[Layout], groups: [usize; 2], steep: [&Steep; 2], each: [&CbEstimate; 2], core: &Core) -> Contrast {
    let layout = &layouts[groups[0]];
    let all: Vec<(f64, f64)> = (0..steep[0].flat.len())
        .map(|i| {
            let value = steep[0].flat[i] - steep[1].flat[i];
            let slopes: Vec<f64> = steep[0].slopes.row(i).iter().zip(steep[1].slopes.row(i)).map(|(a, b)| a - b).collect();
            (value, error(&slopes, steep[0].flat[i], core))
        })
        .collect();
    let Ordered { standard, total, indirect, specific, slopes } = in_order(layout, &all);
    let place = |group: usize, i: usize| if let Role::Free(at) = layouts[group].numbers[i].role { Some(at) } else { None };
    let numbers = (0..layout.numbers.len()).map(|i| {
        let value = each[0].numbers[i].value - each[1].numbers[i].value;
        let c = |a: Option<usize>, b: Option<usize>| a.zip(b).map_or(0.0, |(a, b)| core.certain[(a, b)]);
        let (a, b) = (place(groups[0], i), place(groups[1], i));
        // What is the same in both groups can't differ.
        let error = if a == b { 0.0 } else { ((c(a, a) + c(b, b) - 2.0 * c(a, b)).max(0.0) / core.rows).sqrt() };
        Estimated { value, error, standard: standard[i].0, standard_error: standard[i].1 }
    });
    Contrast { groups, numbers: numbers.collect(), total, indirect, specific, slopes }
}

/// All that there is to say about one of the groups.
#[allow(clippy::too_many_arguments)]
fn details(sides: &Sides, core: &Core, group: usize, sample: &Sample, how: &CbSem, steep: &Steep, fit: CbFits, progress: &Progress) -> Result<CbEstimate, String> {
    let (layout, known, state) = (&sides.layouts[group], &sides.knowns[group], &core.at.states[group]);
    let all: Vec<(f64, f64)> = steep.flat.iter().enumerate().map(|(i, v)| (*v, error(steep.slopes.row(i), *v, core))).collect();
    let Ordered { standard, total, indirect, specific, slopes } = in_order(layout, &all);
    let numbers: Vec<Estimated> = (0..layout.numbers.len())
        .map(|i| {
            let error = if let Role::Free(at) = layout.numbers[i].role { (core.certain[(at, at)] / core.rows).sqrt() } else { 0.0 };
            Estimated { value: layout.value(&state.free, i), error, standard: standard[i].0, standard_error: standard[i].1 }
        })
        .collect();
    let k = layout.constructs;
    let pick = |m: &Mat| m.pick(&(0..k).collect::<Vec<_>>(), &(0..k).collect::<Vec<_>>());
    let covariances = pick(&state.between);
    let root: Vec<f64> = (0..k).map(|c| covariances[(c, c)].sqrt()).collect();
    let loadings = layout.loadings(&standard.iter().map(|s| s.0).collect::<Vec<_>>());
    let measured = |c: usize| layout.reflective[c] && !layout.items[c].is_empty();
    let over = |of: &dyn Fn(usize) -> f64| (0..k).map(|c| if measured(c) { of(c) } else { f64::NAN }).collect::<Vec<_>>();
    let raw = |c: usize| {
        let block = known.covariances.pick(&layout.items[c], &layout.items[c]);
        let (n, own, all) = (block.rows as f64, (0..block.rows).map(|i| block[(i, i)]).sum::<f64>(), (0..block.rows).map(|i| block.row(i).iter().sum::<f64>()).sum::<f64>());
        if block.rows < 2 { 1.0 } else { n / (n - 1.0) * (1.0 - own / all) }
    };
    let scoring = Mat::from_fn(k, layout.variables.len(), |c, v| state.with[(v, c)]).times(&state.inverse());
    let mut out = CbEstimate {
        rounds: core.rounds,
        began: (0..layout.numbers.len()).map(|i| layout.value(&core.began, i)).collect(),
        total,
        indirect,
        specific,
        slopes,
        r2: layout.r2(state),
        item_r2: layout.all_r2(state),
        correlations: Mat::from_fn(k, k, |a, b| if a == b { 1.0 } else { covariances[(a, b)] / (root[a] * root[b]) }),
        covariances,
        means: state.centres[..k].to_vec(),
        alpha: over(&|c| alpha(&sample.correlations.pick(&layout.items[c], &layout.items[c]))),
        raw_alpha: over(&raw),
        rho_c: over(&|c| rho_c(&loadings[c])),
        ave: over(&|c| ave(&loadings[c])),
        loadings,
        htmt: htmt(&layout.items, &layout.reflective, &sample.correlations),
        fit,
        cases: sample.cases,
        chi2: known.counts * state.off,
        residuals: layout.residuals(sides, core, group),
        changes: layout.changes(sides, core, group, how.changes_from),
        mardia: mardia(sample, progress)?,
        scoring,
        observed: known.covariances.clone(),
        observed_means: known.means.clone(),
        implied_means: state.implied_means.clone(),
        notes: Vec::new(),
        implied: state.implied.clone(),
        numbers,
    };
    out.notes = notes(sides, group, sample, &out);
    Ok(out)
}

/// What a person should know before they trust these results.
fn notes(sides: &Sides, group: usize, sample: &Sample, e: &CbEstimate) -> Vec<String> {
    let layout = &sides.layouts[group];
    let mut all = Vec::new();
    let below = |variance: bool| {
        let of = |(n, v): (&super::Number, &Estimated)| match n.spot {
            Spot::Psi(a, b) | Spot::Theta(a, b) if a == b && v.value < 0.0 && variance == matches!(n.of, mimamsa_model::Param::Variance { .. }) => Some(match &n.of {
                mimamsa_model::Param::Variance { construct } => construct.clone(),
                mimamsa_model::Param::ErrorVariance { indicator } => indicator.clone(),
                _ => n.name.clone(),
            }),
            _ => None,
        };
        layout.numbers.iter().zip(&e.numbers).filter_map(of).collect::<Vec<_>>()
    };
    for (names, what) in [(below(false), "error variance"), (below(true), "variance")] {
        if !names.is_empty() {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            all.push(format!("The {what} of {} came out negative, which can't be. The model may not suit the data, or there are too few rows.", list(&names)));
        }
    }
    let k = layout.constructs;
    if let Some((a, b)) = (0..k).flat_map(|a| (0..a).map(move |b| (b, a))).find(|(a, b)| e.correlations[(*a, *b)].abs() > 1.0) {
        all.push(format!("The correlation of {} and {} is beyond 1, which can't be. They may be the same construct.", layout.names[a], layout.names[b]));
    }
    if !sample.has_rows() && sample.deviations.iter().all(|d| *d == 1.0) {
        all.push("This is a correlation matrix. Standardized results and the fit are right, but standard errors and unstandardized results are for standardized indicators.".into());
    }
    if group == 0 && sides.cases() < 5.0 * layout.free as f64 {
        all.push(format!("There are only {:.1} rows for each number that was estimated. With fewer than 5, results can be far off.", sides.cases() / layout.free as f64));
    }
    all
}

/// The constructs' scores in the rows that are used (the regression method),
/// one list for each construct.
pub fn factor_scores(layout: &Layout, sample: &Sample, estimate: &CbEstimate) -> Result<Vec<Vec<f64>>, String> {
    if !sample.has_rows() {
        return Err("Scores need rows of answers. This data is a matrix.".into());
    }
    let line = |c: usize| {
        let parts = (0..layout.variables.len()).map(|v| (v, estimate.scoring[(c, v)] * sample.deviations[v])).collect();
        let off: f64 = (0..layout.variables.len()).map(|v| estimate.scoring[(c, v)] * (estimate.observed_means[v] - estimate.implied_means[v])).sum();
        Line { parts, shift: estimate.means[c] + off }
    };
    Ok(sample.scores(&(0..layout.constructs).map(line).collect::<Vec<_>>()))
}

/// Begins where another sample ended.
pub(crate) fn solve_from(sides: &Sides, how: &CbSem, from: &[f64]) -> Option<Solved> {
    let rounds = how.iterations.min(200);
    let stop = how.stop.min(5);
    climb(sides, from, rounds, stop).ok().or_else(|| climb(sides, &begin(sides, Start::Data, true), rounds, stop).ok())
}
