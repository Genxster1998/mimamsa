//! Regressions of panel data: the same people, companies or countries, seen
//! several times. What never changes about them can then be told apart from
//! what has an effect.

use mimamsa_data::{Data, Progress, Rows, count, grouped};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{chi2_above, f_above};
use crate::describe::{Shape, different, shape};
use crate::linear::{Checked, Coefficient, five_percent, yes};
use crate::matrix::{Cholesky, Mat, inverse};
use crate::table::{Cross, Design, Factor, Table, mean, sums};

/// What is done about units that differ from each other in ways nobody measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PanelModel {
    /// Fixed effects: only changes within each unit count, so nothing that stays the same about a unit can distort results.
    #[default]
    Fixed,
    /// Fixed effects of units and of times, so that what happened to all units at the same time doesn't count either.
    FixedBoth,
    /// Random effects: units differ by chance, and in ways that have nothing to do with the variables. Also tells effects of what never changes.
    Random,
    /// All rows as if they were different units.
    Pooled,
    /// Only the means of the units.
    Between,
    /// Changes from each time to the next.
    Differences,
}

impl PanelModel {
    pub const ALL: [Self; 6] = [Self::Fixed, Self::FixedBoth, Self::Random, Self::Pooled, Self::Between, Self::Differences];

    pub fn name(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed effects",
            Self::FixedBoth => "Fixed effects of units and times",
            Self::Random => "Random effects",
            Self::Pooled => "Pooled",
            Self::Between => "Between units",
            Self::Differences => "First differences",
        }
    }
}

/// A regression of panel data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RegressPanel {
    /// The variable that is explained.
    pub dependent: String,
    /// The variables that explain it, as numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub independent: Vec<String>,
    /// Variables that explain it and whose values are groups. Each value is compared with the first one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// The variable that says whom a row is about, such as a person, a company or a country.
    pub unit: String,
    /// The variable that says when, such as a year or a wave. Each unit has at most one row for each time.
    pub time: String,
    /// What is done about units that differ from each other in ways nobody measured.
    #[serde(default)]
    pub model: PanelModel,
    /// Standard errors that are also right if the rows of a unit resemble each other or spread unevenly (clustered by unit). Needs about 30 units or more.
    #[serde(default = "yes")]
    pub clustered: bool,
    /// Tests in one direction only. For when theory says whether an effect is positive or negative.
    #[serde(default)]
    pub one_tailed: bool,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for RegressPanel {
    fn default() -> Self {
        Self {
            dependent: String::new(),
            independent: Vec::new(),
            categories: Vec::new(),
            unit: String::new(),
            time: String::new(),
            model: PanelModel::Fixed,
            clustered: true,
            one_tailed: false,
            level: 0.05,
        }
    }
}

/// More times than this can't have effects of their own.
const TIMES: usize = 400;

impl RegressPanel {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        if self.unit.is_empty() {
            return Err("Choose the variable that says whom a row is about, such as a company.".into());
        }
        if self.time.is_empty() {
            return Err("Choose the variable that says when, such as a year.".into());
        }
        crate::linear::roles(&self.dependent, &[&self.independent, &self.categories])?;
        let all = [vec![self.dependent.clone(), self.unit.clone(), self.time.clone()], self.independent.clone(), self.categories.clone()].concat();
        different(&all, 1).map_err(|_| "The unit, the time and the dependent variable can't explain anything here. Take them out of the independent variables.".to_string())
    }
}

/// One of the models, estimated.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelFit {
    pub model: PanelModel,
    pub intercept: Option<Coefficient>,
    /// Of each term. None if it never changes within a unit and the model only looks there.
    pub coefficients: Vec<Option<Coefficient>>,
    /// The rows that the model uses: fewer for differences and means.
    pub rows: usize,
    pub freedom: f64,
    /// How much is explained of the changes within units, of the differences between units, and of everything.
    pub r2: [f64; 3],
    /// Whether all coefficients are zero. An F value, for random effects a chi² value.
    pub test: Checked,
    /// The standard deviation of what is left.
    pub spread: f64,
}

/// How much a variable varies: in all rows, between the means of units, and within units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Varies {
    pub mean: f64,
    pub overall: f64,
    pub between: f64,
    pub within: f64,
}

/// One time: how many rows it has, and their mean of the dependent variable.
#[derive(Clone, Debug, PartialEq)]
pub struct Time {
    pub name: String,
    pub rows: usize,
    pub mean: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Panel {
    pub rows: usize,
    pub left_out: usize,
    pub units: usize,
    pub times: Vec<Time>,
    /// How many rows units have: at least, on average, and at most.
    pub each: [f64; 3],
    /// What explains, without the intercept: variables and values of categories.
    pub terms: Vec<String>,
    /// For each category, which value the others are compared with.
    pub references: Vec<[String; 2]>,
    /// The chosen model first, then the others that are possible.
    pub fits: Vec<PanelFit>,
    /// Of the dependent variable and of each term.
    pub varies: Vec<Varies>,
    /// The standard deviations of units and of the rest, and which part of all variance is that of units. From random effects, and from fixed effects.
    pub parts: Option<[f64; 3]>,
    pub parts_fixed: Option<[f64; 3]>,
    /// How much of the mean of each unit random effects take away: for the units with the fewest rows, and with the most.
    pub theta: Option<[f64; 2]>,
    /// Whether units differ at all (F), and whether times do beyond that.
    pub units_differ: Option<Checked>,
    pub times_differ: Option<Checked>,
    /// The same question about units, from pooled residuals (Breusch and Pagan).
    pub lagrange: Option<Checked>,
    /// Whether random effects are distorted, because units differ in ways that go together with the variables (Hausman).
    pub hausman: Option<Checked>,
    /// Whether the rest of a row goes together with that of the time before (Wooldridge).
    pub serial: Option<Checked>,
    /// What is special about each unit, from fixed effects.
    pub effects: Shape,
}

/// The rows, sorted by unit and time.
struct Sorted {
    /// Where the rows of each unit start, and where the last ones end.
    starts: Vec<usize>,
    time: Vec<u32>,
    /// The terms and then the dependent variable, about their means.
    columns: Vec<Vec<f64>>,
    centres: Vec<f64>,
}

impl Sorted {
    fn units(&self) -> usize {
        self.starts.len() - 1
    }

    fn size(&self, unit: usize) -> f64 {
        (self.starts[unit + 1] - self.starts[unit]) as f64
    }

    /// The mean of each unit.
    fn means(&self, column: &[f64]) -> Vec<f64> {
        (0..self.units()).into_par_iter().map(|u| column[self.starts[u]..self.starts[u + 1]].iter().sum::<f64>() / self.size(u)).collect()
    }

    /// Takes a part of the mean of its unit from each row.
    fn without(&self, column: &[f64], part: impl Fn(usize) -> f64) -> Vec<f64> {
        let means = self.means(column);
        let mut out = column.to_vec();
        for u in 0..self.units() {
            let less = part(u) * means[u];
            out[self.starts[u]..self.starts[u + 1]].iter_mut().for_each(|v| *v -= less);
        }
        out
    }
}

/// A least squares fit of columns that were made ready for it.
struct Fitted {
    b: Vec<f64>,
    /// Of the coefficients: plain, and clustered by unit.
    plain: Mat,
    clustered: Mat,
    left: f64,
    residuals: Vec<f64>,
    freedom: f64,
}

/// `starts` says where the rows of each unit start. `lost` are degrees of
/// freedom that went into what was taken away before.
fn fitted(x: &[&[f64]], y: &[f64], starts: &[usize], lost: usize) -> Option<Fitted> {
    let (k, n) = (x.len(), y.len());
    let columns: Vec<&[f64]> = x.iter().copied().chain([y]).collect();
    let solved = Cross::new(&columns, false).solve(&(0..k).collect::<Vec<_>>(), k)?;
    let freedom = n as f64 - (k + lost) as f64;
    if freedom < 1.0 {
        return None;
    }
    let residuals: Vec<f64> = (0..n).into_par_iter().map(|i| y[i] - x.iter().zip(&solved.b).map(|(c, b)| c[i] * b).sum::<f64>()).collect();
    let left: f64 = sums(n, 1, |rows, out| out[0] = residuals[rows].iter().map(|e| e * e).sum())[0];
    let units = starts.len() - 1;
    let middle = sums(units, k * k, |some, out| {
        let mut one = vec![0.0; k];
        for u in some {
            for (to, c) in one.iter_mut().zip(x) {
                *to = (starts[u]..starts[u + 1]).map(|i| c[i] * residuals[i]).sum();
            }
            for i in 0..k {
                for j in 0..k {
                    out[i * k + j] += one[i] * one[j];
                }
            }
        }
    });
    // The correction for few units that Stata makes.
    let (g, m) = (units as f64, n as f64);
    let by = g / (g - 1.0) * (m - 1.0) / (m - k as f64);
    let middle = Mat::from_fn(k, k, |i, j| middle[i * k + j] * by);
    let clustered = solved.inverse.times(&middle).times(&solved.inverse);
    let variance = left / freedom;
    Some(Fitted { plain: Mat::from_fn(k, k, |i, j| solved.inverse[(i, j)] * variance), clustered, b: solved.b, left, residuals, freedom })
}

fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let c = Cross::new(&[a, b], true).products;
    c[(0, 1)].powi(2) / (c[(0, 0)] * c[(1, 1)])
}

/// Which variances of the units and of the rest there are (Swamy and Arora's
/// way, for units with different numbers of rows that of Baltagi and Chang).
fn variances(s: &Sorted, within: &Fitted, terms: usize) -> Option<[f64; 2]> {
    let rest = within.left / within.freedom;
    let units = s.units();
    let means: Vec<Vec<f64>> = std::iter::once(vec![1.0; units]).chain(s.columns.iter().map(|c| s.means(c))).collect();
    let weighed = |power: i32| {
        let columns: Vec<Vec<f64>> = means.iter().map(|m| m.iter().enumerate().map(|(u, v)| v * s.size(u).powi(power).sqrt()).collect()).collect();
        Cross::new(&columns.iter().map(Vec::as_slice).collect::<Vec<_>>(), false)
    };
    let (once, twice) = (weighed(1), weighed(2));
    let on: Vec<usize> = (0..=terms).collect();
    let solved = once.solve(&on, terms + 1)?;
    let trace: f64 = on.iter().flat_map(|i| on.iter().map(move |j| (*i, *j))).map(|(i, j)| solved.inverse[(i, j)] * twice.products[(j, i)]).sum();
    let free = units as f64 - on.len() as f64;
    (free > 0.0).then(|| [((solved.left - free * rest) / (s.columns[0].len() as f64 - trace)).max(0.0), rest])
}

struct Estimator<'a> {
    s: &'a Sorted,
    how: &'a RegressPanel,
    terms: usize,
    /// The terms that change within units.
    change: Vec<usize>,
}

/// What a model leaves, next to its results.
struct Estimated {
    fit: PanelFit,
    inner: Fitted,
}

impl Estimator<'_> {
    /// Turns a fit into results. Its columns are the intercept, if there is
    /// one, the terms in `own`, and maybe others that nobody asked about.
    fn finish(&self, model: PanelModel, inner: Fitted, own: &[usize], intercept: bool, rows: usize) -> Estimated {
        let (s, first) = (self.s, usize::from(intercept));
        let v = if self.how.clustered { &inner.clustered } else { &inner.plain };
        // With clusters, as many independent things as there are units.
        let freedom = match model {
            PanelModel::Random => f64::INFINITY,
            _ if self.how.clustered => s.units() as f64 - 1.0,
            _ => inner.freedom,
        };
        let coefficient = |value: f64, variance: f64| Coefficient::new(value, variance.sqrt(), freedom, self.how.one_tailed, self.how.level);
        let mut coefficients = vec![None; self.terms];
        own.iter().enumerate().for_each(|(i, t)| coefficients[*t] = Some(coefficient(inner.b[first + i], v[(first + i, first + i)])));
        // The fit is about the means of all columns, which only moves the intercept.
        let constant = intercept.then(|| {
            let moved: Vec<f64> = std::iter::once(1.0).chain(own.iter().map(|t| if model == PanelModel::Differences { 0.0 } else { -s.centres[*t] })).collect();
            let at = if model == PanelModel::Differences { 0.0 } else { s.centres[self.terms] };
            let value = at + moved.iter().zip(&inner.b).map(|(m, b)| m * b).sum::<f64>();
            let variance: f64 = (0..moved.len()).flat_map(|i| (0..moved.len()).map(move |j| (i, j))).map(|(i, j)| moved[i] * moved[j] * v[(i, j)]).sum();
            coefficient(value, variance)
        });
        let k = own.len();
        let part = Mat::from_fn(k, k, |i, j| v[(first + i, first + j)]);
        let b: Vec<f64> = own.iter().enumerate().map(|(i, _)| inner.b[first + i]).collect();
        let wald = Cholesky::new(&part).map_or(f64::NAN, |h| h.solve(&b).iter().zip(&b).map(|(a, b)| a * b).sum());
        let m = k as f64;
        let test = if model == PanelModel::Random {
            Checked { value: wald, freedom: [m, 0.0], p: chi2_above(wald, m) }
        } else {
            Checked { value: wald / m, freedom: [m, freedom], p: f_above(wald / m, m, freedom) }
        };
        let n = s.columns[0].len();
        let predicted: Vec<f64> = (0..n).into_par_iter().map(|i| own.iter().zip(&b).map(|(t, b)| s.columns[*t][i] * b).sum()).collect();
        let y = &s.columns[self.terms];
        let r2 = [correlation(&s.without(&predicted, |_| 1.0), &s.without(y, |_| 1.0)), correlation(&s.means(&predicted), &s.means(y)), correlation(&predicted, y)];
        Estimated { fit: PanelFit { model, intercept: constant, coefficients, rows, freedom: inner.freedom, r2, test, spread: (inner.left / inner.freedom).sqrt() }, inner }
    }

    fn slices(columns: &[Vec<f64>]) -> Vec<&[f64]> {
        columns.iter().map(Vec::as_slice).collect()
    }

    fn pooled(&self, part: Option<&dyn Fn(usize) -> f64>) -> Option<Estimated> {
        let (s, n) = (self.s, self.s.columns[0].len());
        let mut columns: Vec<Vec<f64>> = std::iter::once(&vec![1.0; n]).chain(&s.columns).map(|c| part.map_or_else(|| c.clone(), |p| s.without(c, p))).collect();
        let y = columns.pop()?;
        let inner = fitted(&Self::slices(&columns), &y, &s.starts, 0)?;
        Some(self.finish(if part.is_some() { PanelModel::Random } else { PanelModel::Pooled }, inner, &(0..self.terms).collect::<Vec<_>>(), true, n))
    }

    fn fixed(&self, times: Option<usize>) -> Option<Estimated> {
        let s = self.s;
        if self.change.is_empty() {
            return None;
        }
        let mut columns: Vec<Vec<f64>> = self.change.par_iter().map(|t| s.without(&s.columns[*t], |_| 1.0)).collect();
        // Every time but the first one.
        columns.par_extend((1..times.unwrap_or(1) as u32).into_par_iter().map(|t| s.without(&s.time.iter().map(|now| f64::from(u8::from(*now == t))).collect::<Vec<_>>(), |_| 1.0)));
        let y = s.without(&s.columns[self.terms], |_| 1.0);
        let inner = fitted(&Self::slices(&columns), &y, &s.starts, s.units())?;
        Some(self.finish(if times.is_some() { PanelModel::FixedBoth } else { PanelModel::Fixed }, inner, &self.change, false, y.len()))
    }

    fn between(&self) -> Option<Estimated> {
        let s = self.s;
        let mut columns: Vec<Vec<f64>> = std::iter::once(vec![1.0; s.units()]).chain(s.columns.iter().map(|c| s.means(c))).collect();
        let y = columns.pop()?;
        let inner = fitted(&Self::slices(&columns), &y, &(0..=s.units()).collect::<Vec<_>>(), 0)?;
        Some(self.finish(PanelModel::Between, inner, &(0..self.terms).collect::<Vec<_>>(), true, s.units()))
    }

    /// And where the differences of each unit start.
    fn differences(&self) -> Option<(Estimated, Vec<usize>)> {
        let s = self.s;
        if self.change.is_empty() {
            return None;
        }
        let less = |c: &Vec<f64>| -> Vec<f64> { (0..s.units()).flat_map(|u| c[s.starts[u]..s.starts[u + 1]].windows(2).map(|w| w[1] - w[0])).collect() };
        // Units with a single row have no differences.
        let mut starts = vec![0];
        for u in 0..s.units() {
            let more = s.starts[u + 1] - s.starts[u] - 1;
            if more > 0 {
                starts.push(starts[starts.len() - 1] + more);
            }
        }
        let y = less(&s.columns[self.terms]);
        let columns: Vec<Vec<f64>> = std::iter::once(vec![1.0; y.len()]).chain(self.change.iter().map(|t| less(&s.columns[*t]))).collect();
        let inner = fitted(&Self::slices(&columns), &y, &starts, 0)?;
        let n = y.len();
        Some((self.finish(PanelModel::Differences, inner, &self.change, true, n), starts))
    }
}

/// Wooldridge's test: without serial correlation, each difference takes back
/// half of what the one before it added by chance.
fn serial(residuals: &[f64], starts: &[usize]) -> Option<Checked> {
    let (mut now, mut before, mut from) = (Vec::new(), Vec::new(), vec![0]);
    for u in starts.windows(2) {
        for pair in residuals[u[0]..u[1]].windows(2) {
            before.push(pair[0]);
            now.push(pair[1]);
        }
        if now.len() > from[from.len() - 1] {
            from.push(now.len());
        }
    }
    if from.len() < 3 {
        return None;
    }
    let (n, k, g) = (now.len() as f64, 2.0, from.len() as f64 - 1.0);
    let f = fitted(&[&vec![1.0; now.len()], &before], &now, &from, 0)?;
    // Without the correction for few units, as in plm.
    let variance = f.clustered[(1, 1)] / (g / (g - 1.0) * (n - 1.0) / (n - k));
    let value = (f.b[1] + 0.5).powi(2) / variance;
    Some(Checked { value, freedom: [1.0, n - k], p: f_above(value, 1.0, n - k) })
}

fn hausman(fixed: &Estimated, random: &Estimated, change: &[usize]) -> Option<Checked> {
    let k = change.len();
    let apart: Vec<f64> = change.iter().map(|t| Some(fixed.fit.coefficients[*t]?.value - random.fit.coefficients[*t]?.value)).collect::<Option<_>>()?;
    let more = Mat::from_fn(k, k, |i, j| fixed.inner.plain[(i, j)] - random.inner.plain[(change[i] + 1, change[j] + 1)]);
    let back = inverse(&more)?;
    let value: f64 = (0..k).flat_map(|i| (0..k).map(move |j| (i, j))).map(|(i, j)| apart[i] * back[(i, j)] * apart[j]).sum();
    // Both models can contradict what the test supposes. Then it says nothing.
    (value >= 0.0).then(|| Checked { value, freedom: [k as f64, 0.0], p: chi2_above(value, k as f64) })
}

fn sort(columns: Vec<Vec<f64>>, unit: &Factor, time: &Factor) -> Result<Sorted, String> {
    let n = unit.of.len();
    let mut order: Vec<u32> = (0..n as u32).collect();
    let key = |i: u32| (unit.of[i as usize], time.of[i as usize]);
    order.par_sort_unstable_by_key(|i| (key(*i), *i));
    if let Some(pair) = order.windows(2).find(|w| key(w[0]) == key(w[1])) {
        let (u, t) = key(pair[0]);
        return Err(format!(
            "{} {} has more than one row for {} {}. Each unit can only have one row for each time. Is {} the right variable for the units?",
            unit.name, unit.levels[u as usize], time.name, time.levels[t as usize], unit.name
        ));
    }
    let mut starts = vec![0];
    for (i, w) in order.windows(2).enumerate() {
        if unit.of[w[0] as usize] != unit.of[w[1] as usize] {
            starts.push(i + 1);
        }
    }
    starts.push(n);
    let centres: Vec<f64> = columns.iter().map(|c| mean(c)).collect();
    let columns = columns.par_iter().zip(&centres).map(|(c, m)| order.iter().map(|i| c[*i as usize] - m).collect()).collect();
    Ok(Sorted { starts, time: order.iter().map(|i| time.of[*i as usize]).collect(), columns, centres })
}

pub fn regress_panel(data: &Data, rows: &Rows, how: &RegressPanel, progress: &Progress) -> Result<Panel, String> {
    how.complete()?;
    let numbers = [how.independent.clone(), vec![how.dependent.clone()]].concat();
    let factors = [how.categories.clone(), vec![how.unit.clone(), how.time.clone()]].concat();
    let mut table = Table::read(data, rows, &numbers, &factors, progress)?;
    let (time, unit) = (table.factors.pop().ok_or("There is no time.")?, table.factors.pop().ok_or("There is no unit.")?);
    unit.with(2, usize::MAX)?;
    time.with(2, usize::MAX)?;
    let y = table.numbers.pop().ok_or("There is nothing to explain.")?;
    let design = Design::new(&how.independent, &table.numbers, &table.factors)?;
    let (terms, references) = (design.names.clone(), table.factors.iter().map(|f| [f.name.clone(), f.levels[0].clone()]).collect());
    progress.check()?;
    design.check(&Cross::new(&design.slices(), true), 0)?;
    let (k, n, units) = (terms.len(), y.len(), unit.levels.len());
    let s = sort(design.columns.into_iter().chain([y]).collect(), &unit, &time)?;
    if units == n {
        return Err(format!("Each {} has only one row, so there is nothing to follow over time. Use a linear regression instead.", unit.name));
    }
    progress.check()?;

    let squares = |c: &[f64]| sums(c.len(), 1, |rows, out| out[0] = c[rows].iter().map(|v| v * v).sum())[0];
    let varies = |t: usize| {
        let c = &s.columns[t];
        let means = s.means(c);
        let middle = mean(&means);
        let all = n as f64 - 1.0;
        let between = means.iter().map(|m| (m - middle).powi(2)).sum::<f64>() / (units as f64 - 1.0);
        Varies { mean: s.centres[t], overall: (squares(c) / all).sqrt(), between: between.sqrt(), within: (squares(&s.without(c, |_| 1.0)) / all).sqrt() }
    };
    let varies: Vec<Varies> = std::iter::once(k).chain(0..k).map(varies).collect();
    let change: Vec<usize> = (0..k).filter(|t| varies[t + 1].within > 1e-7 * varies[t + 1].overall).collect();
    if !(varies[0].within > 1e-9 * varies[0].overall) {
        return Err(format!("{} never changes within a unit, so there is nothing to explain over time.", how.dependent));
    }
    let of = Estimator { s: &s, how, terms: k, change: change.clone() };
    progress.check()?;

    let pooled = of.pooled(None);
    let fixed = of.fixed(None);
    let parts = fixed.as_ref().and_then(|f| variances(&s, &f.inner, k));
    let theta = parts.map(|[own, rest]| move |rows: f64| 1.0 - (rest / (rows * own + rest)).sqrt());
    let random = theta.and_then(|theta| of.pooled(Some(&|u| theta(s.size(u)))));
    progress.check()?;
    let both = (time.levels.len() <= TIMES).then(|| of.fixed(Some(time.levels.len()))).flatten();
    let differences = of.differences();
    progress.check()?;

    let sizes: Vec<f64> = (0..units).map(|u| s.size(u)).collect();
    let (least, most) = sizes.iter().fold((f64::INFINITY, 0.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
    let versus = |less: &Estimated, more: &Estimated| {
        let first = less.inner.freedom - more.inner.freedom;
        let value = (less.inner.left - more.inner.left) / first / (more.inner.left / more.inner.freedom);
        (first > 0.0).then(|| Checked { value, freedom: [first, more.inner.freedom], p: f_above(value, first, more.inner.freedom) })
    };
    let lagrange = pooled.as_ref().map(|p| {
        let e = &p.inner.residuals;
        let together: f64 = (0..units).map(|u| e[s.starts[u]..s.starts[u + 1]].iter().sum::<f64>().powi(2)).sum();
        let m = n as f64;
        let value = m * m / (2.0 * (sizes.iter().map(|t| t * t).sum::<f64>() - m)) * (together / p.inner.left - 1.0).powi(2);
        Checked { value, freedom: [1.0, 0.0], p: chi2_above(value, 1.0) }
    });
    // What the mean of each unit has beyond what its variables explain.
    let (mut effects, mut parts_fixed) = (Vec::new(), None);
    if let Some(f) = &fixed {
        let means: Vec<Vec<f64>> = s.columns.iter().map(|c| s.means(c)).collect();
        effects = (0..units).map(|u| means[k][u] - change.iter().zip(&f.inner.b).map(|(t, b)| means[*t][u] * b).sum::<f64>()).collect();
        let middle = mean(&effects);
        effects.iter_mut().for_each(|e| *e -= middle);
        let (own, rest) = (squares(&effects) / (units as f64 - 1.0), f.inner.left / f.inner.freedom);
        parts_fixed = Some([own.sqrt(), rest.sqrt(), own / (own + rest)]);
        effects.par_sort_unstable_by(f64::total_cmp);
    }
    let mut out = Panel {
        rows: n,
        left_out: table.left_out,
        units,
        each: [least, n as f64 / units as f64, most],
        terms,
        references,
        varies,
        parts: parts.map(|[own, rest]| [own.sqrt(), rest.sqrt(), own / (own + rest)]),
        parts_fixed,
        theta: theta.map(|theta| [theta(least), theta(most)]),
        units_differ: pooled.as_ref().zip(fixed.as_ref()).and_then(|(p, f)| versus(p, f)),
        times_differ: fixed.as_ref().zip(both.as_ref()).and_then(|(f, b)| versus(f, b)),
        lagrange,
        hausman: fixed.as_ref().zip(random.as_ref()).and_then(|(f, r)| hausman(f, r, &change)),
        serial: differences.as_ref().and_then(|(d, starts)| serial(&d.inner.residuals, starts)),
        effects: shape(&effects),
        ..Panel::default()
    };
    let totals = sums(n, 2 * time.levels.len(), |rows, out| {
        for i in rows {
            out[2 * s.time[i] as usize] += 1.0;
            out[2 * s.time[i] as usize + 1] += s.columns[k][i];
        }
    });
    out.times = time.levels.iter().enumerate().map(|(t, name)| Time { name: name.clone(), rows: totals[2 * t] as usize, mean: s.centres[k] + totals[2 * t + 1] / totals[2 * t] }).collect();
    let all = [fixed, both, random, pooled, of.between(), differences.map(|(d, _)| d)];
    let mut fits: Vec<PanelFit> = all.into_iter().flatten().map(|e| e.fit).collect();
    let Some(chosen) = fits.iter().position(|f| f.model == how.model) else {
        return Err(if change.is_empty() && !matches!(how.model, PanelModel::Random | PanelModel::Pooled | PanelModel::Between) {
            "None of the independent variables changes within a unit, and this model only looks at such changes. Choose random effects.".into()
        } else if how.model == PanelModel::FixedBoth && time.levels.len() > TIMES {
            format!("There are {} times, and at most {TIMES} can have effects of their own. Choose fixed effects of units only.", grouped(time.levels.len()))
        } else {
            format!("This model can't be estimated with {} of {}. Take out some variables, or choose another model.", count(n, "row", "rows"), count(units, "unit", "units"))
        });
    };
    let first = fits.remove(chosen);
    fits.insert(0, first);
    out.fits = fits;
    Ok(out)
}
