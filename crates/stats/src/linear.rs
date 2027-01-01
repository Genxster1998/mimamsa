//! Linear regression: coefficients with the usual standard errors or robust
//! ones, and all that says whether they can be trusted.

use std::f64::consts::TAU;

use mimamsa_data::{Data, Progress, Rows};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::bootstrap::{Again, Bootstrap, Bootstrapped, Part, repeat};
use crate::chance::{Random, chi2_above, f_above, normal, normal_quantile, t_both, t_quantile};
use crate::copula::{Normality, normality, of_columns};
use crate::matrix::{Mat, eigen};
use crate::table::{Cross, Design, Solved, Table, dot, mean, sums};

/// Which standard errors coefficients get.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Robust {
    /// The usual ones. They suppose that the residuals spread alike everywhere (homoscedasticity).
    #[default]
    Usual,
    /// Robust (White). For large samples.
    Hc0,
    /// HC0 with a correction for the number of coefficients. What Stata calls robust.
    Hc1,
    /// Robust, corrected for leverage.
    Hc2,
    /// Robust, the best choice for most samples, also small ones.
    Hc3,
    /// Robust, for when some rows have much leverage.
    Hc4,
}

impl Robust {
    pub const ALL: [Self; 6] = [Self::Usual, Self::Hc0, Self::Hc1, Self::Hc2, Self::Hc3, Self::Hc4];

    pub fn name(self) -> &'static str {
        match self {
            Self::Usual => "Usual",
            Self::Hc0 => "Robust (HC0)",
            Self::Hc1 => "Robust (HC1)",
            Self::Hc2 => "Robust (HC2)",
            Self::Hc3 => "Robust (HC3)",
            Self::Hc4 => "Robust (HC4)",
        }
    }
}

/// A linear regression.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Regression {
    /// The variable that is explained.
    pub dependent: String,
    /// The variables that explain it, as numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub independent: Vec<String>,
    /// Variables that explain it and whose values are groups, such as a region. Each value is compared with the first one, so no dummy variables are needed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// Those of `independent` that get a Gaussian copula, because something that the regression lacks may be behind both them and the dependent variable (endogeneity). Only works for variables that are not normally distributed. Test the copulas with `bootstrap_regression`: if one is significant, the coefficient without it was distorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copulas: Vec<String>,
    /// Whether it has an intercept. Nearly always right.
    #[serde(default = "yes")]
    pub intercept: bool,
    /// Which standard errors coefficients get. Robust ones are also right if the residuals spread unevenly.
    #[serde(default)]
    pub errors: Robust,
    /// Tests in one direction only. For when theory says whether an effect is positive or negative.
    #[serde(default)]
    pub one_tailed: bool,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

pub(crate) fn yes() -> bool {
    true
}

pub(crate) fn five_percent() -> f64 {
    0.05
}

impl Default for Regression {
    fn default() -> Self {
        Self { dependent: String::new(), independent: Vec::new(), categories: Vec::new(), copulas: Vec::new(), intercept: true, errors: Robust::Usual, one_tailed: false, level: 0.05 }
    }
}

impl Regression {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        roles(&self.dependent, &[&self.independent, &self.categories])?;
        match self.copulas.iter().enumerate().find(|(i, name)| !self.independent.contains(name) || self.copulas[..*i].contains(name)) {
            Some((_, name)) => Err(format!("{name} can only have a Gaussian copula if it is among the independent variables, and only one.")),
            None => Ok(()),
        }
    }

    /// The places of variables with a copula among the independent ones.
    fn with_copulas(&self) -> Vec<usize> {
        self.copulas.iter().filter_map(|name| self.independent.iter().position(|i| i == name)).collect()
    }
}

/// Complains unless there is something to explain, and something else that does.
pub(crate) fn roles(dependent: &str, independent: &[&[String]]) -> Result<(), String> {
    if dependent.is_empty() {
        return Err("Choose the dependent variable.".into());
    }
    let all: Vec<&String> = independent.iter().copied().flatten().collect();
    if all.is_empty() {
        return Err("Choose at least one independent variable.".into());
    }
    if all.iter().any(|name| *name == dependent) {
        return Err(format!("{dependent} can't explain itself. Take it out of the independent variables."));
    }
    match all.iter().enumerate().find(|(i, name)| all[..*i].contains(name)) {
        Some((_, name)) => Err(format!("{name} is there twice. Take it out once.")),
        None => Ok(()),
    }
}

/// One test of whether a regression can be trusted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Checked {
    pub value: f64,
    /// Its degrees of freedom, if it has any.
    pub freedom: [f64; 2],
    pub p: f64,
}

/// A coefficient, and how sure it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefficient {
    pub value: f64,
    pub error: f64,
    /// Over its standard error: a t value or, with many rows, a z value.
    pub t: f64,
    pub p: f64,
    pub interval: [f64; 2],
}

impl Coefficient {
    /// `freedom` is infinite for a z value.
    pub fn new(value: f64, error: f64, freedom: f64, one_tailed: bool, level: f64) -> Self {
        let t = value / error;
        let part = if one_tailed { level } else { level / 2.0 };
        let (both, far) = if freedom.is_finite() { (t_both(t, freedom), t_quantile(1.0 - part, freedom)) } else { (2.0 * normal(-t.abs()), normal_quantile(1.0 - part)) };
        Self { value, error, t, p: if one_tailed { both / 2.0 } else { both }, interval: [value - far * error, value + far * error] }
    }
}

/// How strongly the terms of a regression go together (Belsley, Kuh and Welsch).
#[derive(Clone, Debug, PartialEq)]
pub struct Tangle {
    pub eigenvalue: f64,
    pub index: f64,
    /// Which part of the variance of each coefficient, the intercept first, belongs to it.
    pub parts: Vec<f64>,
}

/// A row that stands out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outlier {
    /// Its place among the rows that are used.
    pub place: usize,
    pub actual: f64,
    pub predicted: f64,
    /// Its residual in standard errors of its own.
    pub standardized: f64,
    pub leverage: f64,
    /// How far all coefficients would move without it (Cook's distance).
    pub distance: f64,
}

/// What charts of the residuals are made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// Of some rows: what is predicted, the standardized residual, and the real answer.
    pub rows: Vec<[f64; 3]>,
    /// The standardized residuals in their order, or some of them, each with
    /// what it would be if they were normally distributed.
    pub quantiles: Vec<[f64; 2]>,
    /// How many residuals are in each of as many equal steps, and where the
    /// first step starts and the last one ends.
    pub counts: Vec<u32>,
    pub range: [f64; 2],
    /// How each residual goes with those of 1, 2 and more rows before.
    pub echoes: Vec<f64>,
}

/// A variable that something outside the regression may be behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Endogenous {
    /// Its place among the terms, and that of its copula.
    pub term: usize,
    pub copula: usize,
    /// Its coefficient in the same regression without any copulas.
    pub without: f64,
    pub normality: Normality,
}

#[derive(Clone, Debug, Default)]
pub struct Linear {
    pub rows: usize,
    pub left_out: usize,
    /// What explains, without the intercept: variables and values of categories,
    /// and copulas, such as "GC (age)".
    pub terms: Vec<String>,
    pub endogenous: Vec<Endogenous>,
    /// For each category, which value the others are compared with.
    pub references: Vec<[String; 2]>,
    /// Of the intercept, if there is one, and then of each term.
    pub coefficients: Vec<Coefficient>,
    pub intercept: bool,
    /// In standard deviations, for each term.
    pub standardized: Vec<f64>,
    /// What is explained, and what is left.
    pub squares: [f64; 2],
    pub freedom: [f64; 2],
    pub f: f64,
    pub p: f64,
    pub r2: f64,
    pub r2_adjusted: f64,
    /// The standard deviation of the residuals.
    pub spread: f64,
    pub aic: f64,
    pub bic: f64,
    /// For each term.
    pub vif: Vec<f64>,
    pub tangles: Vec<Tangle>,
    /// How the coefficients vary together, the intercept first.
    pub covariances: Mat,
    /// Of the dependent variable and then each term.
    pub means: Vec<f64>,
    pub deviations: Vec<f64>,
    pub between: Mat,
    /// Whether residuals follow from those before them (Durbin and Watson).
    pub durbin: Checked,
    /// Whether they spread differently in some places (Breusch and Pagan): as
    /// Koenker proposed it, and as it was at first.
    pub breusch: [Checked; 2],
    /// Whether they are normally distributed (Jarque and Bera).
    pub jarque: Checked,
    /// Whether something else than straight lines is needed (Ramsey's RESET).
    pub reset: Option<Checked>,
    pub outliers: Vec<Outlier>,
    pub look: Look,
}

/// How many rows a chart shows at most. More would only be a blot.
const SHOWN: usize = 1500;
const QUANTILES: usize = 400;
const STEPS: usize = 40;
const ECHOES: usize = 20;
const OUTLIERS: usize = 15;

/// What is estimated before anything is said about it.
struct Estimated {
    design: Design,
    /// The dependent variable comes last.
    cross: Cross,
    solved: Solved,
    /// With the intercept first, if there is one.
    b: Vec<f64>,
}

impl Estimated {
    fn new(how: &Regression, table: &Table) -> Result<Self, String> {
        let mut design = Design::new(&table.names[1..], &table.numbers[1..], &table.factors)?;
        let numbers: Vec<&[f64]> = table.numbers[1..].iter().map(Vec::as_slice).collect();
        let copulas = if how.copulas.is_empty() { Vec::new() } else { of_columns(&numbers, &how.with_copulas(), None) };
        for (name, term) in how.copulas.iter().zip(copulas) {
            design.names.push(copula_of(name));
            design.columns.push(term.ok_or_else(|| format!("{name} has too few different answers for a Gaussian copula."))?);
        }
        let (k, n) = (design.names.len(), table.rows());
        let needed = k + usize::from(how.intercept) + 1;
        if n < needed {
            return Err(format!("There are too few rows: {n} with all answers. At least {needed} are needed for these variables."));
        }
        let mut columns = design.slices();
        columns.push(&table.numbers[0]);
        let cross = Cross::new(&columns, how.intercept);
        if !(cross.products[(k, k)] > 0.0) {
            return Err(format!("{} has the same value in all rows that can be used, so there is nothing to explain.", how.dependent));
        }
        design.check(&cross, 0)?;
        let on: Vec<usize> = (0..k).collect();
        let solved = cross.solve(&on, k).ok_or("The regression can't be calculated with these variables.")?;
        let b = with_intercept(&cross, &solved, k, how.intercept);
        Ok(Self { design, cross, solved, b })
    }

    /// What is predicted for the rows of a part, and how much each of them
    /// can move that (its leverage).
    fn predict(&self, rows: std::ops::Range<usize>, mut give: impl FnMut(usize, f64, f64, &[f64])) {
        let k = self.design.names.len();
        let centred = self.b.len() > k;
        let base = if centred { self.cross.centres[k] } else { 0.0 };
        let mut x = vec![0.0; k];
        for row in rows {
            x.iter_mut().zip(&self.design.columns).zip(&self.cross.centres).for_each(|((x, c), m)| *x = c[row] - m);
            let leverage: f64 = (0..k).map(|i| x[i] * dot(self.solved.inverse.row(i), &x)).sum();
            give(row, base + dot(&x, &self.solved.b), leverage + if centred { 1.0 / self.cross.rows } else { 0.0 }, &x);
        }
    }
}

fn with_intercept(cross: &Cross, solved: &Solved, y: usize, intercept: bool) -> Vec<f64> {
    let first = intercept.then(|| cross.centres[y] - dot(&solved.b, &cross.centres));
    first.into_iter().chain(solved.b.iter().copied()).collect()
}

/// What the copula of something is called.
pub(crate) fn copula_of(name: &str) -> String {
    format!("GC ({name})")
}

/// The variables of a regression, the dependent one first.
fn read(data: &Data, rows: &Rows, how: &Regression, progress: &Progress) -> Result<Table, String> {
    how.complete()?;
    let numbers: Vec<String> = std::iter::once(&how.dependent).chain(&how.independent).cloned().collect();
    Table::read(data, rows, &numbers, &how.categories, progress)
}

/// Fits a regression and checks it.
pub fn regress(data: &Data, rows: &Rows, how: &Regression, progress: &Progress) -> Result<(Linear, Table), String> {
    let table = read(data, rows, how, progress)?;
    let found = Estimated::new(how, &table)?;
    progress.check()?;
    let out = describe(&found, &table, how);
    Ok((out, table))
}

/// The same with variables that were read already, the dependent one first.
pub(crate) fn fitted(how: &Regression, table: &Table) -> Result<Linear, String> {
    Ok(describe(&Estimated::new(how, table)?, table, how))
}

/// What a regression predicts for each row that is used, and what is left.
pub fn predictions(data: &Data, rows: &Rows, how: &Regression, progress: &Progress) -> Result<(Table, [Vec<f64>; 2]), String> {
    let table = read(data, rows, how, progress)?;
    let found = Estimated::new(how, &table)?;
    let all: Vec<f64> = each(table.rows(), |rows, out| found.predict(rows, |_, predicted, _, _| out.push(predicted)));
    let left = all.par_iter().zip(&table.numbers[0]).map(|(p, y)| y - p).collect();
    Ok((table, [all, left]))
}

/// One number, or more, for each row in their order.
pub(crate) fn each<T: Send>(rows: usize, one: impl Fn(std::ops::Range<usize>, &mut Vec<T>) + Sync) -> Vec<T> {
    const PART: usize = 1 << 14;
    let part = |part: usize| {
        let mut out = Vec::new();
        one(part * PART..((part + 1) * PART).min(rows), &mut out);
        out
    };
    let parts: Vec<Vec<T>> = (0..rows.div_ceil(PART)).into_par_iter().map(part).collect();
    parts.into_iter().flatten().collect()
}

fn describe(found: &Estimated, table: &Table, how: &Regression) -> Linear {
    let y = &table.numbers[0];
    let (k, n) = (found.design.names.len(), table.rows());
    let p = k + usize::from(how.intercept);
    let (count, free) = (n as f64, (n - p) as f64);
    let (cross, inverse) = (&found.cross, &found.solved.inverse);
    // Predicted, left over, leverage.
    let rows: Vec<[f64; 3]> = each(n, |rows, out| found.predict(rows, |row, predicted, leverage, _| out.push([predicted, y[row] - predicted, leverage.min(1.0)])));
    let left = sums(n, 1, |r, out| out[0] = rows[r].iter().map(|r| r[1] * r[1]).sum())[0];
    let total = cross.products[(k, k)];
    let variance = left / free;
    let covariances = covariances(found, &rows, how.errors, variance);
    let coefficients = found.b.iter().enumerate().map(|(i, b)| Coefficient::new(*b, covariances[(i, i)].sqrt(), free, how.one_tailed, how.level)).collect();
    let explained = (total - left).max(0.0);
    let f = explained / k as f64 / variance;
    let r2 = 1.0 - left / total;
    let log = count * ((TAU * left / count).ln() + 1.0);
    let spread = |i: usize| (cross.products[(i, i)] / if how.intercept { count - 1.0 } else { count }).sqrt();
    // Of the variables themselves, also if there is no intercept.
    let order: Vec<usize> = std::iter::once(k).chain(0..k).collect();
    let mut columns = found.design.slices();
    columns.push(y);
    let about = if how.intercept { cross.clone() } else { Cross::new(&columns, true) };
    let mut out = Linear {
        rows: n,
        left_out: table.left_out,
        terms: found.design.names.clone(),
        references: table.factors.iter().map(|f| [f.name.clone(), f.levels[0].clone()]).collect(),
        coefficients,
        intercept: how.intercept,
        standardized: (0..k).map(|i| found.solved.b[i] * spread(i) / spread(k)).collect(),
        squares: [explained, left],
        freedom: [k as f64, free],
        f,
        p: f_above(f, k as f64, free),
        r2,
        r2_adjusted: 1.0 - (1.0 - r2) * (count - f64::from(u8::from(how.intercept))) / free,
        spread: variance.sqrt(),
        aic: log + 2.0 * (p as f64 + 1.0),
        bic: log + count.ln() * (p as f64 + 1.0),
        vif: (0..k).map(|i| inverse[(i, i)] * cross.products[(i, i)]).collect(),
        tangles: tangles(cross, k, how.intercept),
        covariances,
        means: order.iter().map(|i| about.centres[*i]).collect(),
        deviations: order.iter().map(|i| (about.products[(*i, *i)] / (count - 1.0)).sqrt()).collect(),
        between: Mat::from_fn(k + 1, k + 1, |i, j| about.products[(order[i], order[j])] / (count - 1.0)),
        ..Linear::default()
    };
    if !how.copulas.is_empty() {
        let plain = Estimated::new(&Regression { copulas: Vec::new(), ..how.clone() }, table).ok();
        let first = usize::from(how.intercept);
        let one = |(at, term): (usize, usize)| Endogenous {
            term,
            copula: k - how.copulas.len() + at,
            without: plain.as_ref().map_or(f64::NAN, |p| p.b[term + first]),
            normality: normality(&table.numbers[term + 1]),
        };
        out.endogenous = how.with_copulas().into_iter().enumerate().map(one).collect();
    }
    // A perfect fit leaves nothing to check.
    if left > total * 1e-20 {
        out.durbin = durbin(&rows, &found.design, &cross.centres, inverse, left, free);
        out.breusch = breusch(&rows, &found.design, left);
        out.jarque = jarque(&rows);
        out.reset = reset(&rows, &found.design, y, how.intercept, left);
        (out.outliers, out.look) = look(&rows, y, variance, p as f64);
    }
    out
}

/// How the coefficients vary together, the intercept first.
fn covariances(found: &Estimated, rows: &[[f64; 3]], errors: Robust, variance: f64) -> Mat {
    let (k, inverse) = (found.design.names.len(), &found.solved.inverse);
    let first = found.b.len() - k;
    let p = k + first;
    let (n, count) = (rows.len(), rows.len() as f64);
    // About the means, the intercept has nothing to do with the others.
    let bread = Mat::from_fn(p, p, |i, j| match (i < first, j < first) {
        (true, true) => 1.0 / count,
        (false, false) => inverse[(i - first, j - first)],
        _ => 0.0,
    });
    let middle = if errors == Robust::Usual {
        Mat::from_fn(p, p, |i, j| bread[(i, j)] * variance)
    } else {
        let all = sums(n, p * p, |part, out| {
            let mut full = vec![1.0; p];
            found.predict(part, |row, _, _, x| {
                let [_, left, leverage] = rows[row];
                let rest = (1.0 - leverage).max(1e-12);
                let weight = left
                    * left
                    * match errors {
                        Robust::Usual | Robust::Hc0 => 1.0,
                        Robust::Hc1 => count / (count - p as f64),
                        Robust::Hc2 => 1.0 / rest,
                        Robust::Hc3 => 1.0 / (rest * rest),
                        Robust::Hc4 => rest.powf(-(count * leverage / p as f64).min(4.0)),
                    };
                full[first..].copy_from_slice(x);
                for i in 0..p {
                    for j in 0..=i {
                        out[i * p + j] += weight * full[i] * full[j];
                    }
                }
            });
        });
        bread.times(&Mat::from_fn(p, p, |i, j| all[i.max(j) * p + i.min(j)])).times(&bread)
    };
    // Back from the means to zero.
    let turn = Mat::from_fn(p, p, |i, j| {
        if i == j {
            1.0
        } else if i < first {
            -found.cross.centres[j - first]
        } else {
            0.0
        }
    });
    turn.times(&middle).times(&turn.turned())
}

fn tangles(cross: &Cross, k: usize, intercept: bool) -> Vec<Tangle> {
    let first = usize::from(intercept);
    let p = k + first;
    let n = cross.rows;
    let m = |i: usize| cross.centres[i];
    let about_zero = Mat::from_fn(p, p, |i, j| match (i < first, j < first) {
        (true, true) => n,
        (true, false) => n * m(j - first),
        (false, true) => n * m(i - first),
        _ => cross.products[(i - first, j - first)] + n * m(i - first) * m(j - first),
    });
    let Some((values, vectors)) = about_zero.correlations().as_ref().and_then(eigen) else { return Vec::new() };
    let most = values.last().copied().unwrap_or(f64::NAN);
    let share = |term: usize, at: usize| vectors[(term, at)].powi(2) / values[at].max(1e-300);
    let whole: Vec<f64> = (0..p).map(|term| (0..p).map(|at| share(term, at)).sum()).collect();
    (0..p).rev().map(|at| Tangle { eigenvalue: values[at], index: (most / values[at].max(1e-300)).sqrt(), parts: (0..p).map(|term| share(term, at) / whole[term]).collect() }).collect()
}

/// Durbin and Watson's test, with the p value of both directions from the
/// normal distribution that comes close to its own.
fn durbin(rows: &[[f64; 3]], design: &Design, centres: &[f64], inverse: &Mat, left: f64, free: f64) -> Checked {
    let (n, k) = (rows.len(), design.names.len());
    // The products of steps from row to row, and of steps of these steps.
    let all = sums(n, 1 + 2 * k * k, |part, out| {
        let (mut step, mut twice) = (vec![0.0; k], vec![0.0; k]);
        for row in part {
            if row > 0 {
                out[0] += (rows[row][1] - rows[row - 1][1]).powi(2);
            }
            for (i, column) in design.columns.iter().enumerate() {
                let at = |r: usize| column[r] - centres[i];
                step[i] = if row > 0 { at(row) - at(row - 1) } else { 0.0 };
                twice[i] = match row {
                    _ if n < 2 => 0.0,
                    0 => at(0) - at(1),
                    _ if row == n - 1 => at(row) - at(row - 1),
                    _ => 2.0 * at(row) - at(row - 1) - at(row + 1),
                };
            }
            for i in 0..k {
                for j in 0..k {
                    out[1 + i * k + j] += step[i] * step[j];
                    out[1 + k * k + i * k + j] += twice[i] * twice[j];
                }
            }
        }
    });
    let value = all[0] / left;
    let of = |from: usize| Mat::from_fn(k, k, |i, j| all[from + i * k + j]).times(inverse);
    let (one, two) = (of(1), of(1 + k * k));
    let trace = |m: &Mat| (0..k).map(|i| m[(i, i)]).sum::<f64>();
    let count = n as f64;
    let first = 2.0 * (count - 1.0) - trace(&one);
    let second = 2.0 * (3.0 * count - 4.0) - 2.0 * trace(&two) + trace(&one.times(&one));
    let expected = first / free;
    let varies = 2.0 / (free * (free + 2.0)) * (second - first * expected);
    Checked { value, freedom: [f64::NAN; 2], p: 2.0 * normal(-((value - expected) / varies.sqrt()).abs()) }
}

/// Breusch and Pagan's test: whether the squares of what is left follow from
/// the variables.
fn breusch(rows: &[[f64; 3]], design: &Design, left: f64) -> [Checked; 2] {
    let k = design.names.len();
    let usual = left / rows.len() as f64;
    let squares: Vec<f64> = rows.par_iter().map(|r| r[1] * r[1] / usual).collect();
    let mut columns = design.slices();
    columns.push(&squares);
    let cross = Cross::new(&columns, true);
    let whole = cross.products[(k, k)];
    let Some(solved) = cross.solve(&(0..k).collect::<Vec<_>>(), k) else { return [Checked { value: f64::NAN, freedom: [k as f64, f64::NAN], p: f64::NAN }; 2] };
    let explained = whole - solved.left;
    [rows.len() as f64 * explained / whole, explained / 2.0].map(|value| Checked { value, freedom: [k as f64, f64::NAN], p: chi2_above(value, k as f64) })
}

fn jarque(rows: &[[f64; 3]]) -> Checked {
    let n = rows.len() as f64;
    let middle = sums(rows.len(), 1, |r, out| out[0] = rows[r].iter().map(|r| r[1]).sum())[0] / n;
    let m = sums(rows.len(), 3, |r, out| {
        for row in &rows[r] {
            let (d, two) = (row[1] - middle, (row[1] - middle).powi(2));
            out[0] += two;
            out[1] += two * d;
            out[2] += two * two;
        }
    });
    let (skewness, kurtosis) = (m[1] / n / (m[0] / n).powf(1.5), m[2] / n / (m[0] / n).powi(2));
    let value = n / 6.0 * (skewness.powi(2) + (kurtosis - 3.0).powi(2) / 4.0);
    Checked { value, freedom: [2.0, f64::NAN], p: chi2_above(value, 2.0) }
}

/// Ramsey's test: whether powers of what is predicted explain more.
fn reset(rows: &[[f64; 3]], design: &Design, y: &[f64], intercept: bool, left: f64) -> Option<Checked> {
    let k = design.names.len();
    let free = rows.len() as f64 - (k + 2 + usize::from(intercept)) as f64;
    if free < 1.0 {
        return None;
    }
    // In standard deviations, so that large powers don't drown small ones.
    let predicted: Vec<f64> = rows.iter().map(|r| r[0]).collect();
    let middle = if intercept { mean(&predicted) } else { 0.0 };
    let spread = (predicted.iter().map(|p| (p - middle).powi(2)).sum::<f64>() / rows.len() as f64).sqrt();
    let power = |n: i32| predicted.iter().map(|p| ((p - middle) / spread).powi(n)).collect::<Vec<f64>>();
    let powers = [power(2), power(3)];
    let mut columns = design.slices();
    columns.extend(powers.iter().map(Vec::as_slice));
    columns.push(y);
    let solved = Cross::new(&columns, intercept).solve(&(0..k + 2).collect::<Vec<_>>(), k + 2)?;
    let value = (left - solved.left).max(0.0) / 2.0 / (solved.left / free);
    Some(Checked { value, freedom: [2.0, free], p: f_above(value, 2.0, free) })
}

fn look(rows: &[[f64; 3]], y: &[f64], variance: f64, p: f64) -> (Vec<Outlier>, Look) {
    let n = rows.len();
    let own: Vec<f64> = rows.par_iter().map(|[_, left, leverage]| if *leverage < 1.0 - 1e-9 { left / (variance * (1.0 - leverage)).sqrt() } else { 0.0 }).collect();
    let distance = |place: usize| own[place].powi(2) * rows[place][2] / (1.0 - rows[place][2]).max(1e-9) / p;
    let mut far: Vec<(f64, usize)> = (0..n).map(|place| (distance(place), place)).collect();
    let most = OUTLIERS.min(n);
    let order = |a: &(f64, usize), b: &(f64, usize)| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1));
    if most < n {
        far.select_nth_unstable_by(most, order);
        far.truncate(most);
    }
    far.sort_by(order);
    let outliers =
        far.iter().map(|(distance, place)| Outlier { place: *place, actual: y[*place], predicted: rows[*place][0], standardized: own[*place], leverage: rows[*place][2], distance: *distance });
    let outliers = outliers.collect();

    let shown = some(n, SHOWN).into_iter().map(|place| [rows[place][0], own[place], y[place]]).collect();
    let mut sorted = own.clone();
    sorted.par_sort_unstable_by(f64::total_cmp);
    let (low, high) = (sorted[0], sorted[n - 1]);
    let steps = STEPS.min(n.max(4));
    let mut counts = vec![0u32; steps];
    own.iter().for_each(|v| counts[(((v - low) / (high - low).max(1e-300) * steps as f64) as usize).min(steps - 1)] += 1);
    let middle = mean(&rows.iter().map(|r| r[1]).collect::<Vec<_>>());
    let whole: f64 = rows.iter().map(|r| (r[1] - middle).powi(2)).sum();
    let echo = |lag: usize| rows[lag..].iter().zip(rows).map(|(a, b)| (a[1] - middle) * (b[1] - middle)).sum::<f64>() / whole;
    let look = Look { rows: shown, quantiles: quantiles(&sorted), counts, range: [low, high], echoes: (1..=ECHOES.min(n.saturating_sub(1))).into_par_iter().map(echo).collect() };
    (outliers, look)
}

/// Sorted values, or some of them, each after the value that it would have in
/// a normal distribution.
pub(crate) fn quantiles(sorted: &[f64]) -> Vec<[f64; 2]> {
    let n = sorted.len();
    let shift = if n <= 10 { 0.375 } else { 0.5 };
    let one = |place: usize| [normal_quantile((place as f64 + 1.0 - shift) / (n as f64 + 1.0 - 2.0 * shift)), sorted[place]];
    if n <= QUANTILES {
        return (0..n).map(one).collect();
    }
    // The ends matter most, so all of them are there.
    let ends = QUANTILES / 8;
    let between = (1..QUANTILES - 2 * ends).map(|i| ends + i * (n - 2 * ends) / (QUANTILES - 2 * ends));
    (0..ends).chain(between).chain(n - ends..n).map(one).collect()
}

/// All places or, if there are more than `most`, some of them by chance:
/// always the same ones.
pub(crate) fn some(rows: usize, most: usize) -> Vec<usize> {
    if rows <= most {
        return (0..rows).collect();
    }
    let mut chance = Random::new(1, rows as u64);
    let mut all = std::collections::BTreeSet::new();
    while all.len() < most {
        all.insert(chance.below(rows));
    }
    all.into_iter().collect()
}

struct Run<'a> {
    columns: Vec<&'a [f64]>,
    intercept: bool,
    /// How many of them are variables with numbers, which come first.
    numbers: usize,
    /// Those with a copula, which stands right before the last column.
    copulas: Vec<usize>,
}

impl Run<'_> {
    /// All results that are tested, one after the other.
    fn collect(cross: &Cross, solved: &Solved, intercept: bool) -> Vec<(Part, Vec<f64>)> {
        let k = cross.centres.len() - 1;
        let first = usize::from(intercept) as f64;
        let free = cross.rows - k as f64 - first;
        let r2 = 1.0 - solved.left / cross.products[(k, k)];
        vec![
            (Part::Numbers, with_intercept(cross, solved, k, intercept)),
            (Part::Standardized, (0..k).map(|i| solved.b[i] * (cross.products[(i, i)] / cross.products[(k, k)]).sqrt()).collect()),
            (Part::R2, vec![r2]),
            (Part::R2Adjusted, vec![1.0 - (1.0 - r2) * (cross.rows - first) / free]),
            (Part::Vif, (0..k).map(|i| solved.inverse[(i, i)] * cross.products[(i, i)]).collect()),
        ]
    }
}

impl Again for Run<'_> {
    type Spare = ();

    fn spare(&self) {}

    fn again(&self, counts: &[u8], (): &mut (), _: bool) -> Option<(Vec<f32>, Vec<f64>)> {
        let k = self.columns.len() - 1;
        // Which places answers have differs from sample to sample.
        let copulas = if self.copulas.is_empty() { Some(Vec::new()) } else { of_columns(&self.columns[..self.numbers], &self.copulas, Some(counts)).into_iter().collect::<Option<Vec<_>>>() }?;
        let mut columns = self.columns.clone();
        copulas.iter().enumerate().for_each(|(i, c)| columns[k - copulas.len() + i] = c);
        let cross = Cross::counted(&columns, counts, self.intercept)?;
        let solved = cross.solve(&(0..k).collect::<Vec<_>>(), k)?;
        Some((Self::collect(&cross, &solved, self.intercept).into_iter().flat_map(|(_, v)| v).map(|v| v as f32).collect(), Vec::new()))
    }
}

/// Draws samples and fits the regression to each. Gives the regression itself, too.
pub fn bootstrap_regression(data: &Data, rows: &Rows, how: &Regression, settings: &Bootstrap, seed: u64, progress: &Progress) -> Result<(Linear, Bootstrapped), String> {
    let table = read(data, rows, how, progress)?;
    let found = Estimated::new(how, &table)?;
    let mut columns = found.design.slices();
    columns.push(&table.numbers[0]);
    // Small numbers near zero keep more digits.
    let original = Run::collect(&found.cross, &found.solved, how.intercept);
    let (drawn, _) = repeat(&Run { columns, intercept: how.intercept, numbers: table.numbers.len() - 1, copulas: how.with_copulas() }, table.rows(), &original, &[], settings, seed, progress)?;
    Ok((describe(&found, &table, how), drawn))
}
