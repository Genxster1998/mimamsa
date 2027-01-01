//! Partial least squares path models: the weights of the indicators, the
//! paths between the constructs, and how good both are.
//!
//! Everything but moderation is worked out from the correlations of the
//! indicators alone, so the number of rows hardly matters once those are known.

use mimamsa_data::Gaps;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::gsca::weigh;
use crate::hold::Hold;
use crate::matrix::{Cholesky, Mat, eigen};
use crate::plan::{Conditional, Indexed, Plan, Product, Weights};
use crate::sample::{Line, Moments, Sample};

/// How constructs that are connected shape each other's weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    /// By regressions along the paths and correlations against them. The usual choice.
    #[default]
    Path,
    /// By their correlations.
    Factor,
    /// Not at all: each construct is the first principal component of its indicators.
    Pca,
    /// By generalized structured component analysis (GSCA): weights that explain all indicators and constructs together as well as possible, instead of construct by construct as PLS-SEM does.
    Gsca,
}

impl Scheme {
    pub const ALL: [Self; 4] = [Self::Path, Self::Factor, Self::Pca, Self::Gsca];

    pub fn name(self) -> &'static str {
        match self {
            Self::Path => "Path",
            Self::Factor => "Factor",
            Self::Pca => "PCA",
            Self::Gsca => "GSCA",
        }
    }
}

/// What the constructs' scores are measured in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    /// In standard deviations from the mean.
    #[default]
    Standardized,
    /// In the units of the indicators.
    Unstandardized,
    /// In the units of the indicators, with a mean of 0.
    MeanCentered,
}

impl Units {
    pub const ALL: [Self; 3] = [Self::Standardized, Self::Unstandardized, Self::MeanCentered];

    pub fn name(self) -> &'static str {
        match self {
            Self::Standardized => "Standardized",
            Self::Unstandardized => "Unstandardized",
            Self::MeanCentered => "Mean-centered",
        }
    }
}

/// What an indicator weighs before the algorithm begins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StartingWeight {
    pub construct: String,
    pub indicator: String,
    pub weight: f64,
}

/// How a path model is estimated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Pls {
    /// How connected constructs shape each other's weights.
    pub scheme: Scheme,
    /// Corrects for measurement error in reflective constructs (consistent PLS), so that results are like those of CB-SEM.
    pub consistent: bool,
    /// For consistent PLS: works out the weights as if all constructs were connected, which can make them steadier.
    pub connect_all: bool,
    /// What paths and effects are measured in. Loadings, weights and quality criteria are always standardized.
    pub units: Units,
    /// The most rounds the algorithm may take. With 0, indicators keep the weights they start with, which are the same for all indicators of a construct unless `starting_weights` changes them (sum scores).
    pub iterations: u32,
    /// The algorithm stops once the weights change by less than 10 to the power of minus this.
    #[schemars(range(min = 1, max = 12))]
    pub stop: u32,
    /// What to do where answers are missing.
    pub missing: Gaps,
    /// A variable that says how much each row counts, such as a survey weight (weighted PLS). Left out, all count the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<String>,
    /// What indicators weigh before the algorithm begins, where that isn't 1. Results only differ in their signs: a construct points in the direction of the indicators that count at the start. To let one indicator of a construct decide, give it 1 (or -1 if it is worded the other way round) and all others of the construct 0.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub starting_weights: Vec<StartingWeight>,
}

impl Pls {
    /// What the indicators of a construct weigh at the start.
    pub(crate) fn begin(&self, plan: &Plan, construct: usize) -> Vec<f64> {
        let of = |item: &usize| {
            let set = |s: &&StartingWeight| s.construct == plan.names[construct] && s.indicator == plan.variables[*item];
            self.starting_weights.iter().rfind(set).filter(|_| plan.weights[construct] != Weights::Same).map_or(1.0, |s| s.weight)
        };
        plan.items[construct].iter().map(of).collect()
    }
}

impl Default for Pls {
    fn default() -> Self {
        Self { scheme: Scheme::Path, consistent: false, connect_all: false, units: Units::Standardized, iterations: 3000, stop: 7, missing: Gaps::Mean, weight: None, starting_weights: Vec::new() }
    }
}

/// An estimated model. Lists go by the constructs of the plan, and NaN stands
/// where there is nothing to say.
#[derive(Clone, Debug, Default)]
pub struct Estimate {
    /// How many rounds it took.
    pub iterations: u32,
    /// Whether the weights stopped changing in time.
    pub settled: bool,
    /// Of each construct's indicators, standardized.
    pub weights: Vec<Vec<f64>>,
    pub loadings: Vec<Vec<f64>>,
    /// Correlations of each variable (rows) with each construct (columns).
    pub cross: Mat,
    /// Path coefficients of the nodes in `Plan::before`.
    pub paths: Vec<Vec<f64>>,
    pub intercepts: Vec<f64>,
    /// From each node (rows) to each construct (columns).
    pub total: Mat,
    pub indirect: Mat,
    /// Along each of `Plan::chains`.
    pub specific: Vec<f64>,
    /// The score of each construct wherever `Plan::holds` holds it.
    pub held: Vec<Vec<f64>>,
    /// For each of `Plan::moderated`: the path while the moderator is there.
    pub slopes: Vec<Vec<f64>>,
    /// The effects of each of `Plan::conditional`, one for each mix.
    pub conditional: Vec<Vec<f64>>,
    /// For `Plan::indices`.
    pub indices: Vec<f64>,
    pub r2: Vec<f64>,
    pub r2_adjusted: Vec<f64>,
    /// How much each path adds to the explained variance.
    pub f2: Vec<Vec<f64>>,
    pub vif: Vec<Vec<f64>>,
    pub item_vif: Vec<Vec<f64>>,
    pub alpha: Vec<f64>,
    pub rho_a: Vec<f64>,
    pub rho_c: Vec<f64>,
    pub ave: Vec<f64>,
    pub htmt: Mat,
    /// How alike two constructs are in how they go together with all constructs.
    pub congruence: Mat,
    /// Between the constructs. Corrected for measurement error if the paths are.
    pub correlations: Mat,
    pub bic: Vec<f64>,
    /// Mean and standard deviation of each construct's score.
    pub means: Vec<f64>,
    pub deviations: Vec<f64>,
}

impl Estimate {
    /// The path from one node to a construct.
    pub fn path(&self, plan: &Plan, from: usize, to: usize) -> f64 {
        plan.before[to].iter().position(|b| *b == from).map_or(0.0, |at| self.paths[to][at])
    }

    /// The score that a construct would have on average where those before it
    /// have these scores.
    pub fn expected(&self, plan: &Plan, construct: usize, scores: &[f64]) -> f64 {
        // Copulas are 0 on average.
        let value = |node: usize| scores.get(node).copied().unwrap_or_else(|| plan.products.get(node - plan.constructs()).map_or(0.0, |p| p.factors.iter().map(|f| scores[*f]).product()));
        self.intercepts[construct] + plan.before[construct].iter().zip(&self.paths[construct]).map(|(b, p)| p * value(*b)).sum::<f64>()
    }
}

/// What is known about the answers that a model is estimated from.
pub(crate) struct Known<'a> {
    pub cases: f64,
    pub correlations: &'a Mat,
    /// Of the answers that `second` adds up, which are standardized by the
    /// whole sample and not by the one that was drawn from it.
    pub means: &'a [f64],
    pub deviations: &'a [f64],
    /// In the units of the indicators.
    pub own_means: &'a [f64],
    pub own_deviations: &'a [f64],
}

/// The weights and what follows from them right away.
pub(crate) struct Scored {
    pub iterations: u32,
    pub settled: bool,
    pub weights: Vec<Vec<f64>>,
    /// Correlations of each variable with each construct.
    pub cross: Mat,
    /// Correlations of the constructs' scores.
    pub between: Mat,
}

/// Solves a regression: coefficients, explained variance, and the diagonal of
/// the inverse. `v` are covariances.
pub(crate) fn regress(v: &Mat, on: &[usize], of: usize) -> Option<(Vec<f64>, f64, Vec<f64>)> {
    if on.is_empty() {
        return Some((Vec::new(), 0.0, Vec::new()));
    }
    let inverse = Cholesky::new(&v.pick(on, on))?.inverse();
    let with: Vec<f64> = on.iter().map(|o| v[(*o, of)]).collect();
    let b: Vec<f64> = (0..on.len()).map(|i| inverse.row(i).iter().zip(&with).map(|(a, b)| a * b).sum()).collect();
    let explained = b.iter().zip(&with).map(|(a, b)| a * b).sum::<f64>();
    Some((b, explained / v[(of, of)], (0..on.len()).map(|i| inverse[(i, i)]).collect()))
}

/// Gives a construct's score a variance of 1.
pub(crate) fn scaled(plan: &Plan, c: usize, block: &Mat, mut w: Vec<f64>) -> Result<Vec<f64>, String> {
    let variance: f64 = (0..w.len()).map(|i| w[i] * block.row(i).iter().zip(&w).map(|(a, b)| a * b).sum::<f64>()).sum();
    if !(variance > 1e-12) {
        return Err(format!("The indicators of {} cancel each other out. Check whether some of them are worded the other way round.", plan.names[c]));
    }
    w.iter_mut().for_each(|w| *w /= variance.sqrt());
    Ok(w)
}

/// Correlations of each variable with each construct, and of the constructs.
pub(crate) fn score_of(plan: &Plan, weights: &[Vec<f64>], r: &Mat) -> (Mat, Mat) {
    let count = plan.constructs();
    let cross = Mat::from_fn(r.rows, count, |v, c| plan.items[c].iter().zip(&weights[c]).map(|(i, w)| r[(v, *i)] * w).sum());
    let between = Mat::from_fn(count, count, |a, b| if a == b { 1.0 } else { plan.items[a].iter().zip(&weights[a]).map(|(i, w)| cross[(*i, b)] * w).sum() });
    (cross, between)
}

/// Finds the weights (stage 1).
pub(crate) fn score(plan: &Plan, how: &Pls, r: &Mat) -> Result<Scored, String> {
    if how.scheme == Scheme::Gsca && how.iterations > 0 {
        return weigh(plan, how, r);
    }
    let count = plan.constructs();
    let blocks: Vec<Mat> = plan.items.iter().map(|items| r.pick(items, items)).collect();
    let scaled = |c: usize, w: Vec<f64>| scaled(plan, c, &blocks[c], w);
    let score_of = |weights: &[Vec<f64>]| score_of(plan, weights, r);
    let solvers = (0..count).map(|c| match plan.weights[c] {
        Weights::B if how.iterations > 0 && how.scheme != Scheme::Pca => {
            Cholesky::new(&blocks[c]).map(Some).ok_or_else(|| format!("The indicators of {} are made up of each other, so their weights can't be told apart. Take one of them out.", plan.names[c]))
        }
        _ => Ok(None),
    });
    let solvers = solvers.collect::<Result<Vec<_>, String>>()?;
    let mut weights = (0..count).map(|c| scaled(c, how.begin(plan, c))).collect::<Result<Vec<_>, _>>()?;
    if how.scheme == Scheme::Pca && how.iterations > 0 {
        for c in (0..count).filter(|c| plan.weights[*c] != Weights::Same) {
            let (_, vectors) = eigen(&blocks[c]).ok_or("The principal components can't be found.")?;
            let first: Vec<f64> = (0..vectors.rows).map(|i| vectors[(i, vectors.columns - 1)]).collect();
            let turn = if first.iter().sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
            weights[c] = scaled(c, first.into_iter().map(|w| w * turn).collect())?;
        }
        let (cross, between) = score_of(&weights);
        return Ok(Scored { iterations: 1, settled: true, weights, cross, between });
    }
    let before: Vec<Vec<usize>> = (0..count).map(|c| plan.plain_before(c)).collect();
    let after: Vec<Vec<usize>> = (0..count).map(|c| (0..count).filter(|d| before[*d].contains(&c)).collect()).collect();
    let all = how.consistent && how.connect_all;
    let limit = 10f64.powi(-(how.stop.clamp(1, 12) as i32));
    let (mut cross, mut between) = score_of(&weights);
    for round in 1..=how.iterations {
        let mut new = Vec::with_capacity(count);
        for c in 0..count {
            if plan.weights[c] == Weights::Same {
                new.push(weights[c].clone());
                continue;
            }
            // How much each construct nearby counts.
            let mut near: Vec<(usize, f64)> = Vec::new();
            if all {
                near.extend((0..count).filter(|d| *d != c).map(|d| (d, between[(c, d)])));
            } else {
                if how.scheme == Scheme::Path {
                    let (b, ..) = regress(&between, &before[c], c).ok_or_else(|| same(plan, c))?;
                    near.extend(before[c].iter().copied().zip(b));
                } else {
                    near.extend(before[c].iter().map(|d| (*d, between[(c, *d)])));
                }
                near.extend(after[c].iter().map(|d| (*d, between[(c, *d)])));
            }
            if near.is_empty() {
                // Nothing is connected to it, so nothing shapes its weights.
                new.push(weights[c].clone());
                continue;
            }
            let with: Vec<f64> = plan.items[c].iter().map(|i| near.iter().map(|(d, e)| cross[(*i, *d)] * e).sum()).collect();
            new.push(scaled(c, solvers[c].as_ref().map_or_else(|| with.clone(), |s| s.solve(&with)))?);
        }
        let change: f64 = weights.iter().flatten().zip(new.iter().flatten()).map(|(a, b)| (a - b).abs()).sum();
        weights = new;
        (cross, between) = score_of(&weights);
        if change < limit {
            return Ok(Scored { iterations: round, settled: true, weights, cross, between });
        }
    }
    Ok(Scored { iterations: how.iterations, settled: how.iterations == 0, weights, cross, between })
}

pub(crate) fn same(plan: &Plan, construct: usize) -> String {
    format!("The constructs that lead to {} are made up of each other, so their paths can't be told apart. Take one of them out.", plan.names[construct])
}

/// The reliability that consistent PLS corrects with (Dijkstra and Henseler).
fn rho_a(block: &Mat, w: &[f64]) -> f64 {
    if w.len() < 2 {
        return 1.0;
    }
    let (mut above, mut below) = (0.0, 0.0);
    for i in 0..w.len() {
        for j in (0..w.len()).filter(|j| *j != i) {
            above += w[i] * block[(i, j)] * w[j];
            below += (w[i] * w[j]).powi(2);
        }
    }
    w.iter().map(|w| w * w).sum::<f64>().powi(2) * above / below
}

/// The constructs' scores as sums of answers that are standardized by the
/// whole sample, and the standard deviation of each score.
pub(crate) fn lines(plan: &Plan, units: Units, weights: &[Vec<f64>], known: &Known) -> (Vec<Line>, Vec<f64>) {
    let one = |items: &[usize], weights: &[f64]| {
        // Per unit of the standardized answers.
        let steps: Vec<f64> = items.iter().zip(weights).map(|(i, w)| w / known.deviations[*i]).collect();
        let centre: f64 = -items.iter().zip(&steps).map(|(i, s)| s * known.means[*i]).sum::<f64>();
        if units == Units::Standardized {
            return (Line { parts: items.iter().copied().zip(steps).collect(), shift: centre }, 1.0);
        }
        // Weights that add up to 1 keep the units of the indicators.
        let raw: Vec<f64> = items.iter().zip(&steps).map(|(i, s)| s / known.own_deviations[*i]).collect();
        let (sum, size) = (raw.iter().sum::<f64>(), raw.iter().map(|w| w.abs()).sum::<f64>());
        let sum = if sum.abs() < 0.05 * size { size } else { sum };
        let shift = if units == Units::MeanCentered { centre / sum } else { items.iter().zip(&raw).map(|(i, w)| w * known.own_means[*i]).sum::<f64>() / sum };
        (Line { parts: items.iter().copied().zip(steps.iter().map(|s| s / sum)).collect(), shift }, 1.0 / sum.abs())
    };
    plan.items.iter().zip(weights).map(|(items, weights)| one(items, weights)).unzip()
}

/// Estimates a model. `second` goes through the answers once more, which only
/// products of constructs and copulas need. Without `full`, the quality is left out.
pub(crate) fn solve(plan: &Plan, how: &Pls, known: &Known, second: &dyn Fn(&[Line]) -> Moments, full: bool) -> Result<Estimate, String> {
    let (count, nodes) = (plan.constructs(), plan.nodes());
    let r = known.correlations;
    let whole = how.scheme == Scheme::Gsca;
    if whole && how.consistent {
        return Err("Consistent PLS corrects the weights of PLS-SEM, not those of GSCA. Choose one of the two.".into());
    }
    let Scored { iterations, settled, weights, cross, between } = score(plan, how, r)?;
    let blocks: Vec<Mat> = plan.items.iter().map(|items| r.pick(items, items)).collect();
    let corrected = |c: usize| how.consistent && plan.reflective[c] && weights[c].len() > 1;
    let reliable: Vec<f64> = (0..count).map(|c| rho_a(&blocks[c], &weights[c])).collect();
    if let Some(c) = (0..count).find(|c| corrected(*c) && !(reliable[*c] > 0.0)) {
        return Err(format!("The indicators of {} hardly go together, so consistent PLS can't correct for their measurement error. Use standard PLS-SEM, or change its indicators.", plan.names[c]));
    }
    let quality: Vec<f64> = (0..count).map(|c| if corrected(c) { reliable[c].sqrt() } else { 1.0 }).collect();
    let loadings: Vec<Vec<f64>> = (0..count)
        .map(|c| {
            if corrected(c) {
                let size: f64 = weights[c].iter().map(|w| w * w).sum();
                weights[c].iter().map(|w| w * quality[c] / size).collect()
            } else {
                plan.items[c].iter().map(|i| cross[(*i, c)]).collect()
            }
        })
        .collect();

    // How all nodes go together, in the units that are wanted.
    let (lines, deviations) = lines(plan, how.units, &weights, known);
    let mut means: Vec<f64> = (0..count).map(|c| lines[c].shift + lines[c].parts.iter().map(|(v, w)| w * known.means[*v]).sum::<f64>()).collect();
    let mut v = Mat::from_fn(count, count, |a, b| between[(a, b)] * deviations[a] * deviations[b]);
    if plan.needs_rows() {
        let found = second(&lines);
        (v, means) = (found.covariances(), found.means());
    }
    let raw = v.clone();
    for (a, b) in (0..nodes).flat_map(|a| (0..nodes).map(move |b| (a, b))).filter(|(a, b)| a != b) {
        v[(a, b)] /= quality.get(a).unwrap_or(&1.0) * quality.get(b).unwrap_or(&1.0);
    }

    let (mut paths, mut f2, mut vif) = (Vec::with_capacity(count), vec![Vec::new(); count], vec![Vec::new(); count]);
    let (mut r2, mut r2_adjusted, mut intercepts, mut bic) = (vec![f64::NAN; count], vec![f64::NAN; count], vec![f64::NAN; count], vec![f64::NAN; count]);
    let n = known.cases;
    for c in 0..count {
        let on = &plan.before[c];
        if on.is_empty() {
            paths.push(Vec::new());
            continue;
        }
        let k = on.len() as f64;
        if n - k - 1.0 < 1.0 {
            return Err(format!("There are too few rows for the {} paths that lead to {}.", on.len(), plan.names[c]));
        }
        let (b, explained, inverse) = regress(&v, on, c).ok_or_else(|| {
            if how.consistent {
                format!("Corrected for measurement error, some constructs that lead to {} can't be told apart. Use standard PLS-SEM, or join them.", plan.names[c])
            } else {
                same(plan, c)
            }
        })?;
        r2[c] = explained;
        r2_adjusted[c] = 1.0 - (1.0 - explained) * (n - 1.0) / (n - k - 1.0);
        intercepts[c] = means[c] - on.iter().zip(&b).map(|(o, b)| b * means[*o]).sum::<f64>();
        if full {
            f2[c] = b.iter().zip(&inverse).map(|(b, i)| b * b / i / v[(c, c)] / (1.0 - explained)).collect();
            bic[c] = n * ((1.0 - explained) * (n - 1.0) / n).ln() + (k + 1.0) * n.ln();
            // Of the scores themselves, as the correction would exaggerate it.
            let inverse = if how.consistent { regress(&raw, on, c).ok_or_else(|| same(plan, c))?.2 } else { inverse };
            vif[c] = on.iter().zip(inverse).map(|(o, i)| raw[(*o, *o)] * i).collect();
        }
        paths.push(b);
    }

    // Effects along all ways: those of the constructs before it, times the
    // path from there.
    let path = |from: usize, to: usize| plan.before[to].iter().position(|b| *b == from).map_or(0.0, |at| paths[to][at]);
    let (mut total, mut indirect) = (Mat::zeros(nodes, count), Mat::zeros(nodes, count));
    for &to in &plan.order {
        for from in 0..nodes {
            indirect[(from, to)] = plan.before[to].iter().zip(&paths[to]).filter(|(b, _)| **b < count).map(|(b, p)| total[(from, *b)] * p).sum();
            total[(from, to)] = indirect[(from, to)] + path(from, to);
        }
    }
    let specific = plan.chains.iter().map(|way| way.windows(2).map(|step| path(step[0], step[1])).product()).collect();
    let score = |c: usize, hold: &Hold| match hold {
        Hold::Deviations(by) => means[c] + by * deviations[c],
        Hold::Answer(answer, _) => {
            let (item, weight) = lines[c].parts[0];
            lines[c].shift + weight * (answer - known.own_means[item]) / known.own_deviations[item]
        }
    };
    // How much a construct changes with another one, while some have these
    // scores and all others are at their means.
    type Off<'a> = &'a [(usize, f64)];
    let value = |c: usize, off: Off| off.iter().find(|(o, _)| *o == c).map_or(means[c], |(_, score)| *score);
    let slope = |from: usize, to: usize, off: Off| {
        let product = |p: &Product| -> f64 {
            let change = |skip: usize| p.factors.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, f)| value(*f, off)).product::<f64>();
            p.factors.iter().enumerate().filter(|(_, f)| **f == from).map(|(i, _)| change(i)).sum()
        };
        path(from, to) + plan.products.iter().enumerate().map(|(i, p)| path(count + i, to) * product(p)).sum::<f64>()
    };
    let held: Vec<Vec<f64>> = plan.holds.iter().enumerate().map(|(c, holds)| holds.iter().map(|h| score(c, h)).collect()).collect();
    let slopes = plan.moderated.iter().map(|m| held[m.moderator].iter().map(|at| slope(m.from, m.to, &[(m.moderator, *at)])).collect()).collect();
    let conditional = |c: &Conditional| {
        let along = |mix: &Vec<Hold>| {
            let off: Vec<(usize, f64)> = c.moderators.iter().zip(mix).map(|(m, h)| (*m, score(*m, h))).collect();
            plan.chains[c.chain].windows(2).map(|p| slope(p[0], p[1], &off)).product()
        };
        c.mixes.iter().map(along).collect()
    };
    let conditional = plan.conditional.iter().map(conditional).collect();
    let index = |i: &Indexed| {
        let off: Vec<(usize, f64)> = i.held.iter().map(|(m, h)| (*m, score(*m, h))).collect();
        // What the path itself gains, from each product that has all of these.
        let gains = plan.moderators(i.path).filter(|(_, others)| i.by.iter().all(|b| others.contains(b)));
        let gain: f64 = gains.map(|(p, others)| path(p, i.path[1]) * others.iter().filter(|o| !i.by.contains(o)).map(|o| value(*o, &off)).product::<f64>()).sum();
        plan.chains[i.chain].windows(2).map(|p| if p == i.path { gain } else { slope(p[0], p[1], &[]) }).product()
    };
    let indices = plan.indices.iter().map(index).collect();

    let mut out = Estimate { iterations, settled, r2, r2_adjusted, intercepts, total, indirect, specific, held, slopes, conditional, indices, paths, ..Estimate::default() };
    if full {
        let factor = |c: usize| plan.reflective[c];
        let over = |c: usize, of: &dyn Fn(&[f64]) -> f64| if factor(c) { of(&loadings[c]) } else { f64::NAN };
        out.rho_c = (0..count).map(|c| over(c, &rho_c)).collect();
        out.ave = (0..count).map(|c| over(c, &ave)).collect();
        out.rho_a = (0..count).map(|c| if factor(c) && !whole { reliable[c] } else { f64::NAN }).collect();
        out.alpha = (0..count).map(|c| if factor(c) { alpha(&blocks[c]) } else { f64::NAN }).collect();
        out.item_vif = blocks.iter().map(|b| Cholesky::new(b).map_or(vec![f64::NAN; b.rows], |s| (0..b.rows).map(|i| s.inverse()[(i, i)]).collect())).collect();
        out.htmt = htmt(&plan.items, &plan.reflective, r);
        // Each construct with itself as well as it is measured.
        let own = |c: usize| [out.rho_a[c], out.rho_c[c]].into_iter().find(|v| v.is_finite()).unwrap_or(1.0);
        out.congruence = congruence(&Mat::from_fn(count, count, |a, b| if a == b { own(a) } else { between[(a, b)] }));
        (out.f2, out.vif, out.bic) = (f2, vif, bic);
    }
    out.correlations = Mat::from_fn(count, count, |a, b| if a == b { 1.0 } else { between[(a, b)] / (quality[a] * quality[b]) });
    out.cross = Mat::from_fn(r.rows, count, |i, c| plan.items[c].iter().position(|o| *o == i).map_or(cross[(i, c)] / quality[c], |at| loadings[c][at]));
    (out.weights, out.loadings, out.deviations) = (weights, loadings, deviations);
    means.truncate(count);
    out.means = means;
    Ok(out)
}

/// The congruence coefficient of each two columns (Franke, Sarstedt and Danks).
fn congruence(m: &Mat) -> Mat {
    let with = |a: usize, b: usize| (0..m.rows).map(|i| m[(i, a)] * m[(i, b)]).sum::<f64>();
    Mat::from_fn(m.rows, m.rows, |a, b| if a == b { 1.0 } else { with(a, b) / (with(a, a) * with(b, b)).sqrt() })
}

impl Estimate {
    /// The goodness of fit index (Tenenhaus): the explained variance of the
    /// indicators and of the constructs, as one number.
    pub fn gof(&self, plan: &Plan) -> f64 {
        let mean = |all: Vec<f64>| all.iter().sum::<f64>() / all.len() as f64;
        let loadings = self.loadings.iter().filter(|l| l.len() > 1).flatten().map(|l| l * l).collect();
        (mean(loadings) * mean((0..plan.constructs()).filter(|c| plan.is_explained(*c)).map(|c| self.r2[c]).collect())).sqrt()
    }
}

/// Composite reliability, from standardized loadings.
pub(crate) fn rho_c(l: &[f64]) -> f64 {
    let all = l.iter().sum::<f64>().powi(2);
    all / (all + l.iter().map(|l| 1.0 - l * l).sum::<f64>())
}

/// The average variance that a construct explains of its indicators.
pub(crate) fn ave(l: &[f64]) -> f64 {
    l.iter().map(|l| l * l).sum::<f64>() / l.len() as f64
}

/// Cronbach's alpha of standardized indicators.
pub(crate) fn alpha(block: &Mat) -> f64 {
    let k = block.rows as f64;
    if block.rows < 2 {
        return 1.0;
    }
    let all: f64 = (0..block.rows).map(|i| block.row(i).iter().sum::<f64>()).sum();
    k / (k - 1.0) * (1.0 - k / all)
}

/// The heterotrait-monotrait ratio from absolute correlations (HTMT+). Only
/// for reflective constructs.
pub(crate) fn htmt(all: &[Vec<usize>], reflective: &[bool], r: &Mat) -> Mat {
    let count = all.len();
    let within: Vec<f64> = (0..count)
        .map(|c| {
            let items = &all[c];
            let pairs: Vec<f64> = (0..items.len()).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| r[(items[i], items[j])].abs()).collect();
            if pairs.is_empty() { 1.0 } else { pairs.iter().sum::<f64>() / pairs.len() as f64 }
        })
        .collect();
    Mat::from_fn(count, count, |a, b| {
        if a == b || [a, b].iter().any(|c| !reflective[*c] || all[*c].is_empty()) {
            return f64::NAN;
        }
        let across: f64 = all[a].iter().flat_map(|i| all[b].iter().map(|j| r[(*i, *j)].abs())).sum();
        across / (all[a].len() * all[b].len()) as f64 / (within[a] * within[b]).sqrt()
    })
}

/// Estimates a model from a sample.
pub fn estimate(plan: &Plan, sample: &Sample, how: &Pls) -> Result<Estimate, String> {
    check(plan, sample)?;
    solve(plan, how, &whole(sample, &vec![0.0; plan.variables.len()], &vec![1.0; plan.variables.len()]), &|lines| sample.second(plan, lines), true)
}

pub(crate) fn check(plan: &Plan, sample: &Sample) -> Result<(), String> {
    if plan.needs_rows() && !sample.has_rows() {
        return Err("Moderators, quadratic effects and Gaussian copulas need rows of answers. This data is a matrix.".into());
    }
    Ok(())
}

pub(crate) fn whole<'a>(sample: &'a Sample, means: &'a [f64], deviations: &'a [f64]) -> Known<'a> {
    Known { cases: sample.cases as f64, correlations: &sample.correlations, means, deviations, own_means: &sample.means, own_deviations: &sample.deviations }
}

/// The constructs' scores in the rows that are used, one list for each construct.
pub fn scores(plan: &Plan, sample: &Sample, units: Units, estimate: &Estimate) -> Result<Vec<Vec<f64>>, String> {
    if !sample.has_rows() {
        return Err("Scores need rows of answers. This data is a matrix.".into());
    }
    let (means, deviations) = (vec![0.0; plan.variables.len()], vec![1.0; plan.variables.len()]);
    Ok(sample.scores(&lines(plan, units, &estimate.weights, &whole(sample, &means, &deviations)).0))
}
