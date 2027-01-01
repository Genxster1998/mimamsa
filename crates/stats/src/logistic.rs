//! Logistic regression: how likely one of two outcomes is, by maximum
//! likelihood with Newton's method.

use mimamsa_data::{Data, Progress, Rows, Value};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::bootstrap::quantile;
use crate::chance::chi2_above;
use crate::linear::{Checked, Coefficient, each, five_percent, roles, yes};
use crate::matrix::{Cholesky, Mat};
use crate::table::{Cross, Design, Table, dot, sums};

/// A logistic regression.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Logistic {
    /// The variable that is explained. It has two different values, such as 0 and 1.
    pub dependent: String,
    /// The variables that explain it, as numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub independent: Vec<String>,
    /// Variables that explain it and whose values are groups, such as a region. Each value is compared with the first one, so no dummy variables are needed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// The value of the dependent variable whose probability is explained. The higher one, if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focal: Option<Value>,
    /// Whether it has an intercept. Nearly always right.
    #[serde(default = "yes")]
    pub intercept: bool,
    /// From which probability on a row is counted as having the focal value.
    #[serde(default = "half")]
    #[schemars(range(min = 0.01, max = 0.99))]
    pub cutoff: f64,
    /// Tests in one direction only. For when theory says whether an effect is positive or negative.
    #[serde(default)]
    pub one_tailed: bool,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
    /// How many rounds it takes at most to find the coefficients.
    #[serde(default = "rounds")]
    #[schemars(range(min = 1, max = 10000))]
    pub iterations: u32,
    /// It stops once the log-likelihood changes by less than 10 to the power of minus this.
    #[serde(default = "stop")]
    #[schemars(range(min = 1, max = 12))]
    pub stop: u32,
}

fn half() -> f64 {
    0.5
}

fn rounds() -> u32 {
    100
}

fn stop() -> u32 {
    8
}

impl Default for Logistic {
    fn default() -> Self {
        Self {
            dependent: String::new(),
            independent: Vec::new(),
            categories: Vec::new(),
            focal: None,
            intercept: true,
            cutoff: 0.5,
            one_tailed: false,
            level: 0.05,
            iterations: rounds(),
            stop: stop(),
        }
    }
}

impl Logistic {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        roles(&self.dependent, &[&self.independent, &self.categories])
    }
}

#[derive(Clone, Debug, Default)]
pub struct Logit {
    pub rows: usize,
    pub left_out: usize,
    /// What explains, without the intercept: variables and values of categories.
    pub terms: Vec<String>,
    /// For each category, which value the others are compared with.
    pub references: Vec<[String; 2]>,
    /// What the two outcomes are called. The second one is the focal one.
    pub outcomes: [String; 2],
    /// How many rows have each.
    pub counts: [usize; 2],
    /// Of the intercept, if there is one, and then of each term.
    pub coefficients: Vec<Coefficient>,
    pub intercept: bool,
    pub rounds: u32,
    /// How much the log-likelihood changed in the last round.
    pub change: f64,
    pub converged: bool,
    /// Some probabilities are 0 or 1, or nearly so, in all rows with some answers.
    pub separated: bool,
    /// The log-likelihood without the variables, and with them.
    pub likelihood: [f64; 2],
    /// How many numbers were estimated for each.
    pub parameters: [usize; 2],
    /// Whether the variables explain anything at all.
    pub omnibus: Checked,
    /// Whether the probabilities are off (Hosmer and Lemeshow).
    pub hosmer: Option<Checked>,
    /// How many rows of each outcome, the first row being the other one, are
    /// predicted to have each of them.
    pub classes: [[usize; 2]; 2],
    /// How well it tells the outcomes apart, and how sure that is.
    pub auc: [f64; 2],
    /// From the strictest cutoff to the loosest: the share of wrong and of
    /// right ones among those that are taken for focal.
    pub roc: Vec<[f64; 2]>,
    /// For each cutoff: itself, the accuracy, sensitivity, specificity and precision.
    pub cutoffs: Vec<[f64; 5]>,
    pub vif: Vec<f64>,
    /// How many rows of each outcome have a probability in each of as many equal steps.
    pub spread: [Vec<u32>; 2],
}

struct Estimated {
    design: Design,
    cross: Cross,
    /// How much each column varies. They are worked with in these units.
    scales: Vec<f64>,
    /// 1 for the focal outcome.
    is: Vec<f64>,
    outcomes: [String; 2],
    counts: [usize; 2],
    /// About the means and in those units, the intercept first.
    b: Vec<f64>,
    covariances: Mat,
    likelihood: f64,
    rounds: u32,
    change: f64,
    converged: bool,
}

/// What one round needs to know: the log-likelihood, in which direction it
/// grows, and how it bends.
struct Pass {
    likelihood: f64,
    slope: Vec<f64>,
    bend: Mat,
}

pub(crate) fn probability(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

impl Estimated {
    fn new(how: &Logistic, table: &Table, progress: &Progress) -> Result<Self, String> {
        let outcome = &table.factors[0];
        if outcome.levels.len() != 2 {
            let n = outcome.levels.len();
            return Err(if n < 2 {
                format!("{} has the same value in all rows that can be used, so there is nothing to explain.", how.dependent)
            } else {
                format!("{} has {} different values. Logistic regression needs exactly two. Recode it, or filter the rows.", how.dependent, mimamsa_data::grouped(n))
            });
        }
        let focal = match &how.focal {
            None => 1,
            Some(value) => {
                let same = |v: &Value| v == value || v.exact() == value.exact();
                let found = outcome.values.iter().position(same).or_else(|| outcome.levels.iter().position(|l| *l == value.exact()));
                found.ok_or_else(|| format!("No row has the value {} for {}. It has {} and {}.", value.exact(), how.dependent, outcome.levels[0], outcome.levels[1]))?
            }
        };
        let is: Vec<f64> = outcome.of.iter().map(|l| f64::from(u8::from(*l as usize == focal))).collect();
        let counts = outcome.counts();
        let design = Design::new(&table.names, &table.numbers, &table.factors[1..])?;
        let k = design.names.len();
        let first = usize::from(how.intercept);
        if table.rows() <= k + first {
            return Err(format!("There are too few rows: {} with all answers. More than {} are needed for these variables.", table.rows(), k + first));
        }
        let cross = Cross::new(&design.slices(), how.intercept);
        design.check(&cross, 0)?;
        let scales: Vec<f64> = (0..k).map(|i| (cross.products[(i, i)] / cross.rows).sqrt()).collect();
        let mut out = Self {
            design,
            cross,
            scales,
            is,
            outcomes: [1 - focal, focal].map(|i| outcome.levels[i].clone()),
            counts: [counts[1 - focal], counts[focal]],
            b: vec![0.0; k + first],
            covariances: Mat::default(),
            likelihood: f64::NAN,
            rounds: 0,
            change: f64::NAN,
            converged: false,
        };
        out.climb(how, progress)?;
        Ok(out)
    }

    /// Hands over the columns of each row of a part as they are worked with.
    fn each(&self, rows: std::ops::Range<usize>, mut give: impl FnMut(usize, &[f64])) {
        let first = self.b.len() - self.design.names.len();
        let mut x = vec![1.0; self.b.len()];
        for row in rows {
            x[first..].iter_mut().zip(&self.design.columns).zip(&self.cross.centres).zip(&self.scales).for_each(|(((x, c), m), s)| *x = (c[row] - m) / s);
            give(row, &x);
        }
    }

    fn pass(&self, b: &[f64]) -> Pass {
        let p = b.len();
        let all = sums(self.is.len(), 1 + p + p * p, |rows, out| {
            self.each(rows, |row, x| {
                let (z, is) = (dot(x, b), self.is[row]);
                // The logarithm of its probability, also where that is almost 0.
                let against = if is > 0.5 { -z } else { z };
                out[0] -= if against > 0.0 { against + (-against).exp().ln_1p() } else { against.exp().ln_1p() };
                let chance = probability(z);
                let (off, weight) = (is - chance, chance * (1.0 - chance));
                for i in 0..p {
                    out[1 + i] += off * x[i];
                    let times = weight * x[i];
                    for j in 0..=i {
                        out[1 + p + i * p + j] += times * x[j];
                    }
                }
            });
        });
        Pass { likelihood: all[0], slope: all[1..=p].to_vec(), bend: Mat::from_fn(p, p, |i, j| all[1 + p + i.max(j) * p + i.min(j)]) }
    }

    fn climb(&mut self, how: &Logistic, progress: &Progress) -> Result<(), String> {
        let stop = 10f64.powi(-(how.stop as i32));
        let apart = || "The variables tell the two outcomes apart perfectly, so there is no end to how large the coefficients can get. Take out the variable that does it.".to_string();
        let mut now = self.pass(&self.b);
        for round in 1..=how.iterations {
            progress.check()?;
            let step = Cholesky::new(&now.bend).ok_or_else(apart)?.solve(&now.slope);
            let mut size = 1.0;
            let (next, b) = loop {
                let b: Vec<f64> = self.b.iter().zip(&step).map(|(b, s)| b + size * s).collect();
                let next = self.pass(&b);
                // A step that is too long is made shorter.
                if next.likelihood >= now.likelihood - 1e-9 * now.likelihood.abs() || size < 1e-6 {
                    break (next, b);
                }
                size /= 2.0;
            };
            (self.rounds, self.change) = (round, next.likelihood - now.likelihood);
            (self.b, now) = (b, next);
            if self.change.abs() < stop {
                self.converged = true;
                break;
            }
        }
        if now.likelihood > -1e-5 * self.is.len() as f64 {
            return Err(apart());
        }
        self.covariances = Cholesky::new(&now.bend).ok_or_else(apart)?.inverse();
        self.likelihood = now.likelihood;
        Ok(())
    }

    /// The probability of the focal outcome in each row.
    fn chances(&self) -> Vec<f64> {
        each(self.is.len(), |rows, out| self.each(rows, |_, x| out.push(probability(dot(x, &self.b)))))
    }
}

fn read(data: &Data, rows: &Rows, how: &Logistic, progress: &Progress) -> Result<Table, String> {
    how.complete()?;
    let factors: Vec<String> = std::iter::once(&how.dependent).chain(&how.categories).cloned().collect();
    Table::read(data, rows, &how.independent, &factors, progress)
}

pub fn logistic(data: &Data, rows: &Rows, how: &Logistic, progress: &Progress) -> Result<(Logit, Table), String> {
    let table = read(data, rows, how, progress)?;
    let found = Estimated::new(how, &table, progress)?;
    progress.check()?;
    Ok((describe(&found, &table, how), table))
}

/// The probability of the focal outcome in each row that is used.
pub fn probabilities(data: &Data, rows: &Rows, how: &Logistic, progress: &Progress) -> Result<(Table, Vec<f64>), String> {
    let table = read(data, rows, how, progress)?;
    let all = Estimated::new(how, &table, progress)?.chances();
    Ok((table, all))
}

fn describe(found: &Estimated, table: &Table, how: &Logistic) -> Logit {
    let k = found.design.names.len();
    let p = found.b.len();
    let first = p - k;
    let n = table.rows();
    // Back from the means and standard deviations to the answers themselves.
    let turn = Mat::from_fn(p, p, |i, j| match (i < first, j < first) {
        (true, true) => 1.0,
        (true, false) => -found.cross.centres[j - first] / found.scales[j - first],
        (false, false) if i == j => 1.0 / found.scales[i - first],
        _ => 0.0,
    });
    let covariances = turn.times(&found.covariances).times(&turn.turned());
    let b = (0..p).map(|i| dot(turn.row(i), &found.b));
    let coefficients = b.enumerate().map(|(i, b)| Coefficient::new(b, covariances[(i, i)].sqrt(), f64::INFINITY, how.one_tailed, how.level)).collect();
    let chances = found.chances();
    let counts = found.counts.map(|c| c as f64);
    let null = if how.intercept { counts.iter().map(|c| c * (c / n as f64).ln()).sum() } else { n as f64 * 0.5f64.ln() };
    let chi2 = (2.0 * (found.likelihood - null)).max(0.0);
    // From the most likely one to the least.
    let mut order: Vec<(f64, bool)> = chances.iter().zip(&found.is).map(|(c, is)| (*c, *is > 0.5)).collect();
    order.par_sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let (roc, auc) = curve(&order, counts);
    let classes = |cutoff: f64| {
        let taken = order.partition_point(|(c, _)| *c >= cutoff);
        let right = order[..taken].iter().filter(|(_, is)| *is).count();
        let missed = found.counts[1] - right;
        [[found.counts[0] - (taken - right), taken - right], [missed, right]]
    };
    let rates = |cutoff: f64| {
        let [[a, b], [c, d]] = classes(cutoff).map(|r| r.map(|n| n as f64));
        [cutoff, (a + d) / n as f64, d / (c + d), a / (a + b), d / (b + d)]
    };
    let mut spread = [vec![0u32; 20], vec![0u32; 20]];
    order.iter().for_each(|(c, is)| spread[usize::from(*is)][((c * 20.0) as usize).min(19)] += 1);
    let inverse = found.cross.solve(&(0..k).collect::<Vec<_>>(), 0).map(|s| s.inverse);
    Logit {
        rows: n,
        left_out: table.left_out,
        terms: found.design.names.clone(),
        references: table.factors[1..].iter().map(|f| [f.name.clone(), f.levels[0].clone()]).collect(),
        outcomes: found.outcomes.clone(),
        counts: found.counts,
        coefficients,
        intercept: how.intercept,
        rounds: found.rounds,
        change: found.change,
        converged: found.converged,
        separated: (0..p).any(|i| found.covariances[(i, i)].sqrt() > 50.0),
        likelihood: [null, found.likelihood],
        parameters: [first, p],
        omnibus: Checked { value: chi2, freedom: [k as f64, f64::NAN], p: chi2_above(chi2, k as f64) },
        hosmer: hosmer(&order),
        classes: classes(how.cutoff),
        auc,
        roc,
        cutoffs: (0..=100).map(|i| rates(f64::from(i) / 100.0)).collect(),
        vif: (0..k).map(|i| inverse.as_ref().map_or(f64::NAN, |v| v[(i, i)] * found.cross.products[(i, i)])).collect(),
        spread,
    }
}

/// The ROC curve, and the area under it with its standard error (Hanley and
/// McNeil). Takes the rows from the most likely one to the least.
fn curve(order: &[(f64, bool)], counts: [f64; 2]) -> (Vec<[f64; 2]>, [f64; 2]) {
    let mut all = vec![[0.0, 0.0]];
    let (mut wrong, mut right, mut area) = (0.0, 0.0, 0.0);
    for same in order.chunk_by(|a, b| a.0 == b.0) {
        let hits = same.iter().filter(|(_, is)| *is).count() as f64;
        let misses = same.len() as f64 - hits;
        area += misses * (right + hits / 2.0);
        (wrong, right) = (wrong + misses, right + hits);
        all.push([wrong / counts[0], right / counts[1]]);
    }
    let a = area / (counts[0] * counts[1]);
    let (q1, q2) = (a / (2.0 - a), 2.0 * a * a / (1.0 + a));
    let error = ((a * (1.0 - a) + (counts[1] - 1.0) * (q1 - a * a) + (counts[0] - 1.0) * (q2 - a * a)) / (counts[0] * counts[1])).max(0.0).sqrt();
    (thinned(all), [a, error])
}

/// Only the corners of a line, and not more than a chart can show.
pub(crate) fn thinned(all: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    const MOST: usize = 400;
    let straight = |i: usize| (all[i - 1][0] == all[i][0] && all[i][0] == all[i + 1][0]) || (all[i - 1][1] == all[i][1] && all[i][1] == all[i + 1][1]);
    let last = all.len() - 1;
    let corners: Vec<[f64; 2]> = (0..=last).filter(|i| *i == 0 || *i == last || !straight(*i)).map(|i| all[i]).collect();
    if corners.len() <= MOST {
        return corners;
    }
    (0..MOST).map(|i| corners[i * (corners.len() - 1) / (MOST - 1)]).collect()
}

/// Compares what is expected with what there is, in ten groups of rows.
/// Takes the rows from the most likely one to the least.
fn hosmer(order: &[(f64, bool)]) -> Option<Checked> {
    const GROUPS: usize = 10;
    let sorted: Vec<f64> = order.iter().rev().map(|(c, _)| *c).collect();
    let mut ends: Vec<f64> = (0..=GROUPS).map(|i| quantile(&sorted, i as f64 / GROUPS as f64)).collect();
    ends.dedup();
    if ends.len() < 4 {
        return None;
    }
    let groups = ends.len() - 1;
    let mut of = vec![[0.0f64; 3]; groups];
    for (chance, is) in order {
        let group = ends[1..groups].partition_point(|end| end < chance);
        of[group][0] += 1.0;
        of[group][1] += chance;
        of[group][2] += f64::from(u8::from(*is));
    }
    let value = of.iter().filter(|g| g[0] > 0.0).map(|[n, expected, seen]| (seen - expected).powi(2) / expected + (seen - expected).powi(2) / (n - expected)).sum();
    let freedom = groups as f64 - 2.0;
    Some(Checked { value, freedom: [freedom, f64::NAN], p: chi2_above(value, freedom) })
}
