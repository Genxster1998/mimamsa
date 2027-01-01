//! How well a model predicts answers it hasn't seen (PLSpredict), and whether
//! that is better than simpler ways to predict them, or than another model
//! (CVPAT).

use mimamsa_data::{Gaps, Progress};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{Random, t_both};
use crate::matrix::Cholesky;
use crate::plan::Plan;
use crate::pls::{Known, Pls, Units, lines, solve};
use crate::sample::{BLOCK, Line, Moments, Sample};

/// What a construct is predicted from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Antecedents {
    /// Only the constructs that no path leads to. Those in between are predicted themselves, and that goes on from one to the next. The usual choice.
    #[default]
    Earliest,
    /// The actual scores of the constructs right before it, also if paths lead to these. This says more about each single part of the model.
    Direct,
}

impl Antecedents {
    pub const ALL: [Self; 2] = [Self::Earliest, Self::Direct];

    pub fn name(self) -> &'static str {
        match self {
            Self::Earliest => "Earliest antecedents",
            Self::Direct => "Direct antecedents",
        }
    }
}

/// How predictions are tested.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Predict {
    /// Into how many parts the rows are split. Each part is predicted by a model that was estimated from all others.
    #[schemars(range(min = 2, max = 1000))]
    pub folds: u32,
    /// How often this is done, each time with other parts.
    #[schemars(range(min = 1, max = 100))]
    pub repeats: u32,
    /// What each construct is predicted from.
    pub antecedents: Antecedents,
    /// The same seed makes the same parts. Left out, a new one is chosen and noted in the results.
    pub seed: Option<u64>,
}

impl Default for Predict {
    fn default() -> Self {
        Self { folds: 10, repeats: 10, antecedents: Antecedents::Earliest, seed: None }
    }
}

/// How far predictions are off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Errors {
    pub rmse: f64,
    pub mae: f64,
    /// In percent of the answer itself. Answers of 0 are left out.
    pub mape: f64,
}

/// How well the answers to one indicator are predicted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Foretold {
    /// Which variable of the plan.
    pub variable: usize,
    pub construct: usize,
    pub pls: Errors,
    /// By a linear regression on all indicators of the constructs that
    /// nothing leads to. NaN if they can't be told apart.
    pub lm: Errors,
    /// By the average answer.
    pub mean: Errors,
    /// How much better the model is than the average answer.
    pub q2: f64,
}

/// How well a construct's score is predicted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForetoldScore {
    pub construct: usize,
    pub rmse: f64,
    pub mae: f64,
    pub q2: f64,
}

/// The average squared error of a model, compared with that of another way to
/// predict. Below 0, the model is better.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Against {
    pub loss: f64,
    pub other: f64,
    pub difference: f64,
    pub t: f64,
    pub p: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Predictions {
    pub items: Vec<Foretold>,
    pub scores: Vec<ForetoldScore>,
    /// The constructs that `against_lm` and the like go by. Over all of them
    /// comes last there.
    pub constructs: Vec<usize>,
    pub against_lm: Vec<Against>,
    pub against_mean: Vec<Against>,
    pub folds: u32,
    pub repeats: u32,
    pub seed: u64,
}

/// A model that was estimated from all rows but those of one part.
struct Trained {
    /// Of all variables, standardized by the whole sample.
    means: Vec<f64>,
    lines: Vec<Line>,
    paths: Vec<Vec<f64>>,
    intercepts: Vec<f64>,
    /// What a construct's score adds to each of its indicators.
    steps: Vec<Vec<f64>>,
    /// The benchmark: for each indicator that is predicted, an intercept and
    /// what each of its construct's `Task::causes` adds.
    linear: Option<Vec<Vec<f64>>>,
}

/// What is predicted from what.
struct Task<'a> {
    plan: &'a Plan,
    sample: &'a Sample,
    /// The indicators that are predicted, and their constructs.
    goals: Vec<(usize, usize, usize)>,
    /// For each construct, the indicators of those that it is predicted from.
    causes: Vec<Vec<usize>>,
    from: Antecedents,
}

impl<'a> Task<'a> {
    fn new(plan: &'a Plan, sample: &'a Sample, from: Antecedents) -> Self {
        let goals = plan.order.iter().filter(|c| plan.is_explained(**c)).flat_map(|c| plan.items[*c].iter().enumerate().map(|(i, v)| (*v, *c, i))).collect();
        let of = |constructs: Vec<usize>| {
            let mut items: Vec<usize> = constructs.into_iter().flat_map(|c| plan.items[c].clone()).collect();
            items.sort_unstable();
            items.dedup();
            items
        };
        let causes = (0..plan.constructs()).map(|c| match from {
            Antecedents::Earliest => of((0..plan.constructs()).filter(|c| !plan.is_explained(*c)).collect()),
            Antecedents::Direct => of(plan.plain_before(c)),
        });
        Self { plan, sample, goals, causes: causes.collect(), from }
    }

    fn train(&self, how: &Pls, held: &[u16], fold: u16, all: &Moments, left: &Moments) -> Result<Trained, String> {
        let training = all.without(left);
        let (means, covariances) = (training.means(), training.covariances());
        let correlations = covariances.correlations().ok_or("In some parts of the rows, an indicator always has the same answer. Choose fewer parts.")?;
        let deviations: Vec<f64> = (0..means.len()).map(|i| covariances[(i, i)].sqrt()).collect();
        let known = Known { cases: training.rows, correlations: &correlations, means: &means, deviations: &deviations, own_means: &self.sample.means, own_deviations: &self.sample.deviations };
        // Only products need the rows themselves.
        let second = |lines: &[Line]| self.sample.second_of(self.plan, lines, &|row| held[row] != fold);
        let e = solve(self.plan, how, &known, &second, false)?;
        let lines = lines(self.plan, Units::Standardized, &e.weights, &known).0;
        let steps = self.plan.items.iter().zip(&e.loadings).map(|(items, loadings)| items.iter().zip(loadings).map(|(v, l)| l * deviations[*v]).collect()).collect();
        // Indicators with the same causes stand one after the other.
        let mut solver: Option<(&[usize], Cholesky)> = None;
        let linear = self.goals.iter().map(|(goal, construct, _)| {
            let causes = self.causes[*construct].as_slice();
            if solver.as_ref().is_none_or(|(of, _)| *of != causes) {
                solver = Some((causes, Cholesky::new(&covariances.pick(causes, causes))?));
            }
            let b = solver.as_ref()?.1.solve(&causes.iter().map(|c| covariances[(*c, *goal)]).collect::<Vec<_>>());
            let start = means[*goal] - b.iter().zip(causes).map(|(b, c)| b * means[*c]).sum::<f64>();
            Some([&[start], &b[..]].concat())
        });
        let linear = linear.collect();
        Ok(Trained { means, lines, paths: e.paths, intercepts: e.intercepts, steps, linear })
    }
}

/// What was predicted for one row, as errors in the units of the indicators.
struct Missed {
    pls: Vec<f64>,
    lm: Vec<f64>,
    mean: Vec<f64>,
    /// Of the constructs' scores: predicted and actual.
    scores: Vec<f64>,
    actual: Vec<f64>,
}

impl Trained {
    fn miss(&self, task: &Task, answers: &[f64], nodes: &mut [f64], out: &mut Missed) {
        let (plan, own) = (task.plan, &task.sample.deviations);
        let count = plan.constructs();
        // Constructs that are explained are only known by what leads to them,
        // unless those right before each one count.
        for &c in &plan.order {
            let actual = self.lines[c].shift + self.lines[c].parts.iter().map(|(v, w)| w * answers[*v]).sum::<f64>();
            out.actual[c] = actual;
            nodes[c] = if plan.is_explained(c) {
                let known: &[f64] = if task.from == Antecedents::Direct { &out.actual } else { &*nodes };
                let value = |node: usize| if node < count { known[node] } else { plan.products[node - count].factors.iter().map(|f| known[*f]).product() };
                self.intercepts[c] + plan.before[c].iter().zip(&self.paths[c]).map(|(b, p)| p * value(*b)).sum::<f64>()
            } else {
                actual
            };
            out.scores[c] = nodes[c];
        }
        for (at, &(v, c, i)) in task.goals.iter().enumerate() {
            out.pls[at] = own[v] * (answers[v] - self.means[v] - self.steps[c][i] * nodes[c]);
            out.mean[at] = own[v] * (answers[v] - self.means[v]);
            out.lm[at] = self.linear.as_ref().map_or(f64::NAN, |b| {
                let b = &b[at];
                own[v] * (answers[v] - b[0] - task.causes[c].iter().zip(&b[1..]).map(|(c, b)| b * answers[*c]).sum::<f64>())
            });
        }
    }
}

/// Sums over rows: of errors, their squares and the like.
#[derive(Clone, Default)]
struct Tally {
    /// For PLS, the linear model and the mean: of each indicator the squared,
    /// absolute and relative errors, and how many of the last there are.
    errors: [Vec<[f64; 4]>; 3],
    /// Of each construct: squared and absolute errors, and squared scores.
    scores: Vec<[f64; 3]>,
    /// Of each construct, and over all of them: the loss itself, and that of
    /// the others. Then of their differences: sum and sum of squares.
    losses: Vec<[f64; 8]>,
    rows: f64,
}

impl Tally {
    fn join(&mut self, other: &Self) {
        fn add<const N: usize>(a: &mut Vec<[f64; N]>, b: &[[f64; N]]) {
            if a.is_empty() {
                *a = b.to_vec();
            } else {
                a.iter_mut().zip(b).for_each(|(a, b)| a.iter_mut().zip(b).for_each(|(a, b)| *a += b));
            }
        }
        self.errors.iter_mut().zip(&other.errors).for_each(|(a, b)| add(a, b));
        add(&mut self.scores, &other.scores);
        add(&mut self.losses, &other.losses);
        self.rows += other.rows;
    }
}

/// A t test of whether two losses are the same, from sums over rows.
fn against(loss: f64, other: f64, sum: f64, square: f64, n: f64) -> Against {
    let difference = sum / n;
    let deviation = ((square - sum * sum / n) / (n - 1.0)).max(0.0).sqrt();
    let t = difference / (deviation / n.sqrt());
    Against { loss: loss / n, other: other / n, difference, t, p: t_both(t, n - 1.0) }
}

/// Predicts for one model after the other, with the same parts for all.
struct Tested<'a> {
    task: Task<'a>,
    /// By repetition and part.
    trained: Vec<Vec<Trained>>,
}

fn check(sample: &Sample, how: &Pls, settings: &Predict) -> Result<(), String> {
    if !sample.has_rows() {
        return Err("Predictions need rows of answers. This data is a matrix.".into());
    }
    if sample.is_weighted() {
        return Err("Predictions can't be made with a weighting variable. Take it out of the settings.".into());
    }
    if how.missing == Gaps::Pairwise {
        return Err("Predictions can't be made with pairwise deletion. Choose mean replacement for missing answers.".into());
    }
    if (sample.cases as u32) < settings.folds.max(2) * 2 && settings.folds as usize != sample.cases {
        return Err(format!("There are too few rows for {} parts. Choose fewer.", settings.folds));
    }
    Ok(())
}

/// Which part each row is in, for every repetition. All parts have the same size, or almost.
fn parts(rows: usize, settings: &Predict, seed: u64) -> Vec<Vec<u16>> {
    let folds = settings.folds.clamp(2, 1000) as usize;
    let one = |repeat: u32| {
        let mut held: Vec<u16> = (0..rows).map(|i| (i % folds) as u16).collect();
        Random::new(seed, u64::from(repeat)).shuffle(&mut held);
        held
    };
    (0..settings.repeats.clamp(1, 100)).into_par_iter().map(one).collect()
}

impl<'a> Tested<'a> {
    fn new(plan: &'a Plan, sample: &'a Sample, how: &Pls, held: &[Vec<u16>], settings: &Predict, progress: &Progress) -> Result<Self, String> {
        let (task, folds) = (Task::new(plan, sample, settings.antecedents), settings.folds.clamp(2, 1000) as usize);
        if task.goals.is_empty() {
            return Err("No path leads to any construct, so there is nothing to predict.".into());
        }
        if !plan.copulas.is_empty() {
            return Err("Gaussian copulas are for explaining, not for predicting. Take them out of the model first.".into());
        }
        // Consistent PLS estimates relations, and isn't made for predictions.
        let how = Pls { units: Units::Standardized, consistent: false, ..how.clone() };
        let k = sample.means.len();
        let one = |held: &Vec<u16>| -> Result<Vec<Trained>, String> {
            progress.check()?;
            let by_part = sample.grouped(folds, &|row| usize::from(held[row]));
            let mut all = Moments::new(k);
            by_part.iter().for_each(|m| all.join(m));
            let trained = by_part.par_iter().enumerate().map(|(fold, left)| task.train(&how, held, fold as u16, &all, left)).collect();
            progress.add(1);
            trained
        };
        Ok(Self { trained: held.iter().map(one).collect::<Result<_, _>>()?, task })
    }

    fn room(&self) -> Missed {
        let (goals, count) = (self.task.goals.len(), self.task.plan.constructs());
        Missed { pls: vec![0.0; goals], lm: vec![0.0; goals], mean: vec![0.0; goals], scores: vec![0.0; count], actual: vec![0.0; count] }
    }

    /// The losses of the constructs in one row, and their mean.
    fn losses(&self, errors: &[f64], constructs: &[usize], out: &mut [f64]) {
        let mut all = 0.0;
        for (at, construct) in constructs.iter().enumerate() {
            let (mut sum, mut n) = (0.0, 0.0);
            for (error, _) in errors.iter().zip(&self.task.goals).filter(|(_, (_, c, _))| c == construct) {
                sum += error * error;
                n += 1.0;
            }
            out[at] = sum / n;
            all += sum / n;
        }
        out[constructs.len()] = all / constructs.len() as f64;
    }
}

/// Goes through all rows of a sample, a few thousand at a time, and adds up.
fn tally(sample: &Sample, progress: &Progress, one: impl Fn(&mut Tally, usize, &[f64]) + Sync) -> Result<Tally, String> {
    let part = |part: usize| -> Result<Tally, String> {
        progress.check()?;
        let (mut out, mut answers) = (Tally::default(), vec![0.0; sample.means.len()]);
        sample.part(part, |block, rows| {
            for (i, row) in rows.enumerate() {
                answers.iter_mut().enumerate().for_each(|(v, a)| *a = block[v * BLOCK + i]);
                one(&mut out, row, &answers);
            }
        });
        Ok(out)
    };
    let parts: Vec<Tally> = (0..sample.parts()).into_par_iter().map(part).collect::<Result<_, _>>()?;
    let mut all = Tally::default();
    parts.iter().for_each(|p| all.join(p));
    Ok(all)
}

/// Predicts the answers to all indicators of the constructs that paths lead to.
pub fn predict(plan: &Plan, sample: &Sample, how: &Pls, settings: &Predict, seed: u64, progress: &Progress) -> Result<Predictions, String> {
    check(sample, how, settings)?;
    let held = parts(sample.cases, settings, seed);
    let folds = settings.folds.clamp(2, 1000) as usize;
    progress.begin(held.len() as u64 + 1);
    let tested = Tested::new(plan, sample, how, &held, settings, progress)?;
    let task = &tested.task;
    let constructs: Vec<usize> = plan.order.iter().copied().filter(|c| plan.is_explained(*c)).collect();
    let (goals, count, repeats) = (task.goals.len(), constructs.len(), held.len() as f64);

    let one = |out: &mut Tally, row: usize, answers: &[f64]| {
        if out.rows == 0.0 {
            out.errors = std::array::from_fn(|_| vec![[0.0; 4]; goals]);
            (out.scores, out.losses) = (vec![[0.0; 3]; count], vec![[0.0; 8]; count + 1]);
        }
        let (mut missed, mut nodes) = (tested.room(), vec![0.0; plan.constructs()]);
        let mut errors: [Vec<f64>; 3] = std::array::from_fn(|_| vec![0.0; goals]);
        let (mut off, mut actual) = (vec![0.0; count], vec![0.0; count]);
        let mut losses: [Vec<f64>; 3] = std::array::from_fn(|_| vec![0.0; count + 1]);
        let mut loss = vec![0.0; count + 1];
        for (held, trained) in held.iter().zip(&tested.trained) {
            trained[usize::from(held[row])].miss(task, answers, &mut nodes, &mut missed);
            for (which, found) in [&missed.pls, &missed.lm, &missed.mean].into_iter().enumerate() {
                errors[which].iter_mut().zip(found).for_each(|(e, f)| *e += f / repeats);
                tested.losses(found, &constructs, &mut loss);
                losses[which].iter_mut().zip(&loss).for_each(|(l, f)| *l += f / repeats);
            }
            for (at, c) in constructs.iter().enumerate() {
                off[at] += (missed.actual[*c] - missed.scores[*c]) / repeats;
                actual[at] += missed.actual[*c] / repeats;
            }
        }
        for (sums, errors) in out.errors.iter_mut().zip(&errors) {
            for ((sums, error), (v, ..)) in sums.iter_mut().zip(errors).zip(&task.goals) {
                let answer = sample.means[*v] + sample.deviations[*v] * answers[*v];
                sums[0] += error * error;
                sums[1] += error.abs();
                if answer.abs() > 1e-9 {
                    sums[2] += (error / answer).abs();
                    sums[3] += 1.0;
                }
            }
        }
        for (sums, (off, actual)) in out.scores.iter_mut().zip(off.iter().zip(&actual)) {
            sums.iter_mut().zip([off * off, off.abs(), actual * actual]).for_each(|(s, v)| *s += v);
        }
        for (at, sums) in out.losses.iter_mut().enumerate() {
            let [pls, lm, mean] = [0, 1, 2].map(|which| losses[which][at]);
            let values = [pls, lm, mean, pls - lm, (pls - lm).powi(2), pls - mean, (pls - mean).powi(2), 0.0];
            sums.iter_mut().zip(values).for_each(|(s, v)| *s += v);
        }
        out.rows += 1.0;
    };
    let all = tally(sample, progress, one)?;
    progress.add(1);

    let n = all.rows;
    let errors = |which: usize, at: usize| {
        let [square, absolute, relative, counted] = all.errors[which][at];
        Errors { rmse: (square / n).sqrt(), mae: absolute / n, mape: 100.0 * relative / counted }
    };
    let item = |(at, (variable, construct, _)): (usize, &(usize, usize, usize))| Foretold {
        variable: *variable,
        construct: *construct,
        pls: errors(0, at),
        lm: errors(1, at),
        mean: errors(2, at),
        q2: 1.0 - all.errors[0][at][0] / all.errors[2][at][0],
    };
    let score = |(construct, [square, absolute, actual]): (&usize, &[f64; 3])| ForetoldScore { construct: *construct, rmse: (square / n).sqrt(), mae: absolute / n, q2: 1.0 - square / actual };
    Ok(Predictions {
        items: task.goals.iter().enumerate().map(item).collect(),
        scores: constructs.iter().zip(&all.scores).map(score).collect(),
        against_lm: all.losses.iter().map(|l| against(l[0], l[1], l[3], l[4], n)).collect(),
        against_mean: all.losses.iter().map(|l| against(l[0], l[2], l[5], l[6], n)).collect(),
        constructs,
        folds: folds as u32,
        repeats: held.len() as u32,
        seed,
    })
}

/// Whether one model predicts better than another one.
#[derive(Clone, Debug, Default)]
pub struct Versus {
    /// The constructs that both explain, by their names. Over all of them
    /// comes last in `against`.
    pub constructs: Vec<String>,
    pub against: Vec<Against>,
    pub seed: u64,
}

/// Compares how well two models predict the indicators of the constructs that
/// both of them explain. `sample` has the variables of both.
pub fn predict_both(plans: [&Plan; 2], sample: &Sample, variables: &[String], how: &Pls, settings: &Predict, seed: u64, progress: &Progress) -> Result<Versus, String> {
    check(sample, how, settings)?;
    let [a, b] = plans;
    let (a, b) = (a.over(variables)?, b.over(variables)?);
    let sorted = |plan: &Plan, c: usize| {
        let mut items = plan.items[c].clone();
        items.sort_unstable();
        items
    };
    let mut shared: Vec<(usize, usize)> = Vec::new();
    for &c in a.order.iter().filter(|c| a.is_explained(**c)) {
        if let Some(d) = (0..b.constructs()).find(|d| b.names[*d] == a.names[c] && b.is_explained(*d) && sorted(&b, *d) == sorted(&a, c)) {
            shared.push((c, d));
        }
    }
    if shared.is_empty() {
        return Err("The two models can't be compared: they need at least one construct that paths lead to, with the same name and the same indicators in both.".into());
    }
    let held = parts(sample.cases, settings, seed);
    progress.begin(held.len() as u64 * 2 + 1);
    let both = [Tested::new(&a, sample, how, &held, settings, progress)?, Tested::new(&b, sample, how, &held, settings, progress)?];
    let of: [Vec<usize>; 2] = [shared.iter().map(|s| s.0).collect(), shared.iter().map(|s| s.1).collect()];
    let repeats = held.len() as f64;
    let one = |out: &mut Tally, row: usize, answers: &[f64]| {
        if out.rows == 0.0 {
            out.losses = vec![[0.0; 8]; shared.len() + 1];
        }
        let losses = [0, 1].map(|which: usize| {
            let (tested, mut missed) = (&both[which], both[which].room());
            let (mut nodes, mut loss, mut sum) = (vec![0.0; tested.task.plan.constructs()], vec![0.0; shared.len() + 1], vec![0.0; shared.len() + 1]);
            for (held, trained) in held.iter().zip(&tested.trained) {
                trained[usize::from(held[row])].miss(&tested.task, answers, &mut nodes, &mut missed);
                tested.losses(&missed.pls, &of[which], &mut loss);
                sum.iter_mut().zip(&loss).for_each(|(s, l)| *s += l / repeats);
            }
            sum
        });
        for (at, sums) in out.losses.iter_mut().enumerate() {
            let (a, b) = (losses[0][at], losses[1][at]);
            sums.iter_mut().zip([a, b, a - b, (a - b).powi(2)]).for_each(|(s, v)| *s += v);
        }
        out.rows += 1.0;
    };
    let all = tally(sample, progress, one)?;
    progress.add(1);
    Ok(Versus { constructs: shared.iter().map(|s| a.names[s.0].clone()).collect(), against: all.losses.iter().map(|l| against(l[0], l[1], l[2], l[3], all.rows)).collect(), seed })
}

/// How likely each of some models is the best one, from their information
/// criteria (Akaike weights).
pub fn akaike_weights(criteria: &[f64]) -> Vec<f64> {
    let best = criteria.iter().copied().fold(f64::INFINITY, f64::min);
    let likely: Vec<f64> = criteria.iter().map(|c| (-0.5 * (c - best)).exp()).collect();
    let all: f64 = likely.iter().sum();
    likely.iter().map(|l| l / all).collect()
}
