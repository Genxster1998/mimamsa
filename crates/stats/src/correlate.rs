//! Correlations of variables with their tests, and those that are left once
//! other variables are taken into account.

use mimamsa_data::{Data, Progress, Rows};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{normal, normal_quantile, t_both};
use crate::describe::different;
use crate::linear::five_percent;
use crate::matrix::{Mat, inverse};
use crate::ranks::{Adjust, kendall, ranks};
use crate::table::{Cross, Table};

/// How a correlation is measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Correlation {
    /// How close two variables are to a straight line (Pearson).
    #[default]
    Pearson,
    /// The same with the ranks of the values (Spearman). For answers that have an order but no equal distances, or with outliers.
    Spearman,
    /// How much more pairs of rows are in the same order than not (Kendall's tau-b). For few rows or many equal values.
    Kendall,
}

impl Correlation {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pearson => "Pearson",
            Self::Spearman => "Spearman",
            Self::Kendall => "Kendall's tau-b",
        }
    }
}

/// Which rows count if answers are missing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Lacking {
    /// Each correlation uses all rows that have answers to its own variables.
    #[default]
    Pairwise,
    /// Only rows with answers to all of the variables count.
    Listwise,
}

/// Correlations of some variables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Correlate {
    /// The variables. They hold numbers.
    pub variables: Vec<String>,
    /// Variables that are taken into account, so that only what goes beyond them counts (partial correlations).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beyond: Vec<String>,
    /// How correlations are measured.
    #[serde(default)]
    pub method: Correlation,
    /// Which rows count if answers are missing.
    #[serde(default)]
    pub missing: Lacking,
    /// How p values make up for many tests at once.
    #[serde(default)]
    pub adjust: Adjust,
    /// Tests in one direction only. For when theory says whether correlations are positive or negative.
    #[serde(default)]
    pub one_tailed: bool,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for Correlate {
    fn default() -> Self {
        Self { variables: Vec::new(), beyond: Vec::new(), method: Correlation::Pearson, missing: Lacking::Pairwise, adjust: Adjust::Holm, one_tailed: false, level: 0.05 }
    }
}

impl Correlate {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        different(&self.variables, 2)?;
        different(&self.beyond, 0)?;
        if let Some(name) = self.beyond.iter().find(|b| self.variables.contains(b)) {
            return Err(format!("{name} can't be correlated and taken into account at the same time. Take it out of one of them."));
        }
        if self.method == Correlation::Kendall && !self.beyond.is_empty() {
            return Err("Kendall's tau can't take other variables into account here. Choose Pearson or Spearman.".into());
        }
        Ok(())
    }
}

/// Two variables and how they go together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correlated {
    pub pair: [usize; 2],
    pub value: f64,
    pub rows: usize,
    /// The t value or, for Kendall, the z value.
    pub t: f64,
    pub p: f64,
    /// After what makes up for many tests.
    pub adjusted: f64,
    pub interval: [f64; 2],
}

#[derive(Clone, Debug, Default)]
pub struct Correlations {
    /// Each two variables, the first with all others first.
    pub pairs: Vec<Correlated>,
    /// With a one in the diagonal. NaN where there is none.
    pub values: Mat,
    pub rows: usize,
    pub left_out: usize,
}

/// The correlation that is left between the first two of these.
fn partial(columns: &[&[f64]]) -> f64 {
    let Some(r) = Cross::new(columns, true).products.correlations() else { return f64::NAN };
    if columns.len() == 2 {
        return r[(0, 1)];
    }
    inverse(&r).map_or(f64::NAN, |i| -i[(0, 1)] / (i[(0, 0)] * i[(1, 1)]).sqrt())
}

fn one(pair: [usize; 2], columns: &[&[f64]], how: &Correlate) -> Correlated {
    let (rows, taken) = (columns[0].len(), columns.len() as f64 - 2.0);
    let n = rows as f64;
    let (value, t, p, spread) = if how.method == Correlation::Kendall {
        let (tau, z) = kendall(columns[0], columns[1]).unwrap_or((f64::NAN, f64::NAN));
        // Fieller, Hartley and Pearson's standard error.
        (tau, z, 2.0 * normal(-z.abs()), (0.437 / (n - 4.0)).sqrt())
    } else {
        let value = partial(columns).clamp(-1.0, 1.0);
        let free = n - 2.0 - taken;
        let t = value * (free / (1.0 - value * value)).sqrt();
        let more = if how.method == Correlation::Spearman { 1.0 + value * value / 2.0 } else { 1.0 };
        (value, t, if free > 0.0 { t_both(t, free) } else { f64::NAN }, (more / (n - 3.0 - taken)).sqrt())
    };
    let part = if how.one_tailed { how.level } else { how.level / 2.0 };
    let far = normal_quantile(1.0 - part) * spread;
    let interval = if far.is_finite() && value.abs() < 1.0 { [(value.atanh() - far).tanh(), (value.atanh() + far).tanh()] } else { [f64::NAN; 2] };
    Correlated { pair, value, rows, t, p: if how.one_tailed { p / 2.0 } else { p }, adjusted: f64::NAN, interval }
}

pub fn correlate(data: &Data, rows: &Rows, how: &Correlate, progress: &Progress) -> Result<Correlations, String> {
    how.complete()?;
    let k = how.variables.len();
    let pairs: Vec<[usize; 2]> = (0..k).flat_map(|a| (a + 1..k).map(move |b| [a, b])).collect();
    progress.begin(pairs.len() as u64);
    let ranked = |mut t: Table| {
        if how.method == Correlation::Spearman {
            t.numbers.par_iter_mut().for_each(|c| *c = ranks(c).0);
        }
        t
    };
    let whole = match how.missing {
        Lacking::Listwise => Some(ranked(Table::read(data, rows, &[how.variables.clone(), how.beyond.clone()].concat(), &[], progress)?)),
        Lacking::Pairwise => None,
    };
    let mut out = Correlations { values: Mat::from_fn(k, k, |i, j| if i == j { 1.0 } else { f64::NAN }), rows: rows.len(), ..Correlations::default() };
    if let Some(t) = &whole {
        (out.rows, out.left_out) = (t.rows(), t.left_out);
    }
    for pair in pairs {
        progress.check()?;
        let found = if let Some(t) = &whole {
            one(pair, &pair.into_iter().chain(k..t.numbers.len()).map(|c| t.numbers[c].as_slice()).collect::<Vec<_>>(), how)
        } else {
            let names: Vec<String> = pair.iter().map(|v| how.variables[*v].clone()).chain(how.beyond.iter().cloned()).collect();
            match Table::read(data, rows, &names, &[], progress) {
                Ok(t) => one(pair, &ranked(t).numbers.iter().map(Vec::as_slice).collect::<Vec<_>>(), how),
                // Text can't be used at all. Two variables that no row has both of only lack a result.
                Err(e) if names.iter().any(|n| data.find(n).is_ok_and(|v| data.columns[v].is_text())) => return Err(e),
                Err(_) => Correlated { pair, value: f64::NAN, rows: 0, t: f64::NAN, p: f64::NAN, adjusted: f64::NAN, interval: [f64::NAN; 2] },
            }
        };
        let [a, b] = pair;
        (out.values[(a, b)], out.values[(b, a)]) = (found.value, found.value);
        out.pairs.push(found);
        progress.add(1);
    }
    let adjusted = how.adjust.adjust(&out.pairs.iter().map(|p| p.p).collect::<Vec<_>>());
    out.pairs.iter_mut().zip(adjusted).for_each(|(one, p)| one.adjusted = p);
    Ok(out)
}
