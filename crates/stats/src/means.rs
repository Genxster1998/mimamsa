//! T-tests: whether means differ between two groups, between two measures of
//! the same rows, or from a value. With tests of ranks for the same questions.

use mimamsa_data::{Data, Progress, Rows, Value};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{f_above, t_far};
use crate::describe::{different, shapiro, split, spreading};
use crate::linear::{Checked, Coefficient, five_percent};
use crate::ranks::{Ranked, mann_whitney, signed_ranks};
use crate::table::{Cross, Factor, Table, mean};

/// What means are compared with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompareWith {
    /// Two groups of rows, such as customers who stayed and those who left. Takes `by`.
    #[default]
    Groups,
    /// Two variables of the same rows, such as before and after. Every two of the variables are compared.
    Pairs,
    /// One value. Takes `value`.
    Value,
}

/// T-tests of some variables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CompareMeans {
    /// What the means are compared with.
    #[serde(default)]
    pub against: CompareWith,
    /// The variables whose means are compared. They hold numbers.
    pub variables: Vec<String>,
    /// For groups: the variable that says which group a row is in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// The value of the first group. Only needed if there are more than two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<Value>,
    /// The value of the second group. Only needed if there are more than two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Value>,
    /// The value that means are compared with.
    #[serde(default)]
    pub value: f64,
    /// Tests in one direction only. For when theory says which mean is larger.
    #[serde(default)]
    pub one_tailed: bool,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for CompareMeans {
    fn default() -> Self {
        Self { against: CompareWith::Groups, variables: Vec::new(), by: String::new(), first: None, second: None, value: 0.0, one_tailed: false, level: 0.05 }
    }
}

impl CompareMeans {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        different(&self.variables, if self.against == CompareWith::Pairs { 2 } else { 1 })?;
        if self.against == CompareWith::Groups {
            if self.by.is_empty() {
                return Err("Choose the variable that says which group a row is in.".into());
            }
            if self.variables.contains(&self.by) {
                return Err(format!("{} says which group a row is in, so its own means can't be compared. Take it out of the variables.", self.by));
            }
            if self.first.is_some() && self.first == self.second {
                return Err("Choose two different groups.".into());
            }
        }
        if self.value.is_finite() { Ok(()) } else { Err("The value to compare with has to be a number.".into()) }
    }
}

/// One side of a comparison.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Side {
    pub rows: usize,
    pub mean: f64,
    pub deviation: f64,
    pub error: f64,
    pub median: f64,
    /// Whether it is normally distributed (Shapiro and Wilk).
    pub shapiro: Option<Checked>,
}

/// A difference with its test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tried {
    pub difference: Coefficient,
    pub freedom: f64,
}

/// How large an effect is, with its interval.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub value: f64,
    pub interval: [f64; 2],
}

/// Means that were compared.
#[derive(Clone, Debug, PartialEq)]
pub struct MeansCompared {
    /// The variable, or both of them.
    pub names: Vec<String>,
    /// Of both groups or both measures, or of the one variable.
    pub sides: Vec<Side>,
    /// The t-test. Of two groups, as if both spread alike.
    pub test: Tried,
    /// Welch's t-test, which doesn't need groups to spread alike.
    pub welch: Option<Tried>,
    /// Whether two groups spread alike (Levene), by distances from the means and from the medians.
    pub levene: Option<[Checked; 2]>,
    /// The difference in standard deviations: Cohen's d, and corrected for small samples (Hedges's g).
    pub effect: [Size; 2],
    pub ranks: Option<Ranked>,
    /// How both measures of the same rows go together.
    pub correlation: Option<f64>,
    /// Whether the differences of measures are normally distributed.
    pub shapiro: Option<Checked>,
    pub left_out: usize,
}

#[derive(Clone, Debug, Default)]
pub struct MeansTested {
    /// What the two groups are called.
    pub groups: Vec<String>,
    pub all: Vec<MeansCompared>,
}

/// Whether groups spread alike (Levene), by how far values are from the
/// middles of their groups.
pub(crate) fn levene(groups: &[Vec<f64>], middles: &[f64]) -> Checked {
    let far: Vec<Vec<f64>> = groups.iter().zip(middles).map(|(all, m)| all.iter().map(|v| (v - m).abs()).collect()).collect();
    one_way(&far)
}

/// Whether the means of groups differ at all, as if all of them spread alike.
pub(crate) fn one_way(groups: &[Vec<f64>]) -> Checked {
    let rows: f64 = groups.iter().map(|g| g.len() as f64).sum();
    let means: Vec<f64> = groups.iter().map(|g| mean(g)).collect();
    let whole = groups.iter().zip(&means).map(|(g, m)| g.len() as f64 * m).sum::<f64>() / rows;
    let between: f64 = groups.iter().zip(&means).map(|(g, m)| g.len() as f64 * (m - whole).powi(2)).sum();
    let within: f64 = groups.iter().zip(&means).map(|(g, m)| squares(g, *m)).sum();
    let freedom = [groups.len() as f64 - 1.0, rows - groups.len() as f64];
    let value = between / freedom[0] / (within / freedom[1]);
    Checked { value, freedom, p: f_above(value, freedom[0], freedom[1]) }
}

pub(crate) fn squares(values: &[f64], middle: f64) -> f64 {
    crate::table::sums(values.len(), 1, |rows, out| out[0] = values[rows].iter().map(|v| (v - middle).powi(2)).sum())[0]
}

/// The interval of an effect size, from its t value (Steiger and Fouladi).
/// `scale` turns effects in standard errors into those in standard deviations.
fn size(t: f64, freedom: f64, scale: f64, level: f64) -> [Size; 2] {
    let end = |p: f64| {
        // Where the t value would be exceeded just this often.
        let (mut low, mut high) = (t - 10.0 - t.abs(), t + 10.0 + t.abs());
        for _ in 0..80 {
            let middle = 0.5 * (low + high);
            if high - low < 1e-11 * middle.abs().max(1.0) {
                break;
            }
            if t_far(t, freedom, middle) > p { low = middle } else { high = middle }
        }
        0.5 * (low + high) * scale
    };
    let interval = if t.is_finite() { [end(1.0 - level / 2.0), end(level / 2.0)] } else { [f64::NAN; 2] };
    let half = freedom / 2.0;
    let small = if freedom > 1.0 { (libm::lgamma(half) - half.ln() / 2.0 - libm::lgamma(half - 0.5)).exp() } else { f64::NAN };
    [1.0, small].map(|by| Size { value: t * scale * by, interval: interval.map(|e| e * by) })
}

fn side(values: &[f64], level: f64) -> Side {
    let mut sorted = values.to_vec();
    sorted.par_sort_unstable_by(f64::total_cmp);
    let s = spreading(&sorted, level);
    Side { rows: s.rows, mean: s.mean, deviation: s.deviation, error: s.error, median: s.five[2], shapiro: s.shapiro }
}

fn tried(difference: f64, error: f64, freedom: f64, how: &CompareMeans) -> Tried {
    Tried { difference: Coefficient::new(difference, error, freedom, how.one_tailed, how.level), freedom }
}

fn groups(name: &str, a: &[f64], b: &[f64], how: &CompareMeans) -> Result<MeansCompared, String> {
    if a.len() < 2 || b.len() < 2 {
        return Err(format!("{name} needs at least two answers in each group."));
    }
    let sides = [side(a, how.level), side(b, how.level)];
    let [n, m] = [a.len() as f64, b.len() as f64];
    let [v, w] = sides.map(|s| s.deviation * s.deviation);
    if !(v + w > 0.0) {
        return Err(format!("{name} has the same value in all rows of both groups, so there is nothing to compare."));
    }
    let difference = sides[0].mean - sides[1].mean;
    let free = n + m - 2.0;
    let pooled = ((n - 1.0) * v + (m - 1.0) * w) / free;
    let test = tried(difference, (pooled * (1.0 / n + 1.0 / m)).sqrt(), free, how);
    let (x, y) = (v / n, w / m);
    let welch = tried(difference, (x + y).sqrt(), (x + y).powi(2) / (x * x / (n - 1.0) + y * y / (m - 1.0)), how);
    let both = [a.to_vec(), b.to_vec()];
    Ok(MeansCompared {
        names: vec![name.into()],
        levene: Some([levene(&both, &sides.map(|s| s.mean)), levene(&both, &sides.map(|s| s.median))]),
        effect: size(test.difference.t, free, (1.0 / n + 1.0 / m).sqrt(), how.level),
        ranks: mann_whitney(a, b),
        sides: sides.to_vec(),
        test,
        welch: Some(welch),
        correlation: None,
        shapiro: None,
        left_out: 0,
    })
}

/// Whether the mean of some differences is zero.
fn one(names: Vec<String>, sides: Vec<Side>, differences: &[f64], how: &CompareMeans) -> Result<MeansCompared, String> {
    let n = differences.len();
    if n < 2 {
        return Err(format!("At least two rows need answers to {}.", names.join(" and ")));
    }
    let mut sorted = differences.to_vec();
    sorted.par_sort_unstable_by(f64::total_cmp);
    let s = spreading(&sorted, how.level);
    if !(s.deviation > 0.0) {
        return Err(if names.len() > 1 {
            format!("{} always differ by the same amount, so there is nothing to test.", names.join(" and "))
        } else {
            format!("{} has the same value in all rows, so there is nothing to test.", names[0])
        });
    }
    let free = n as f64 - 1.0;
    let test = tried(s.mean, s.error, free, how);
    Ok(MeansCompared {
        names,
        sides,
        effect: size(test.difference.t, free, 1.0 / (n as f64).sqrt(), how.level),
        ranks: signed_ranks(differences),
        test,
        welch: None,
        levene: None,
        correlation: None,
        shapiro: shapiro(&sorted),
        left_out: 0,
    })
}

/// Which two of its values the groups have.
fn two(factor: &Factor, how: &CompareMeans) -> Result<[usize; 2], String> {
    let n = factor.levels.len();
    factor.with(2, usize::MAX)?;
    let place = |given: &Option<Value>| {
        let found = |value: &Value| factor.values.iter().position(|v| v == value).ok_or_else(|| format!("No row that can be used has {} as its {}.", value.exact(), factor.name));
        given.as_ref().map(found).transpose()
    };
    match (place(&how.first)?, place(&how.second)?) {
        (Some(a), Some(b)) => Ok([a, b]),
        (Some(a), None) if n == 2 => Ok([a, 1 - a]),
        (None, Some(b)) if n == 2 => Ok([1 - b, b]),
        (None, None) if n == 2 => Ok([0, 1]),
        _ => Err(format!("{} has {} different values. Choose which two groups to compare. For all of them at once, use analysis of variance.", factor.name, mimamsa_data::grouped(n))),
    }
}

pub fn compare_means(data: &Data, rows: &Rows, how: &CompareMeans, progress: &Progress) -> Result<MeansTested, String> {
    how.complete()?;
    let v = &how.variables;
    let mut out = MeansTested::default();
    match how.against {
        CompareWith::Groups => {
            progress.begin(v.len() as u64);
            for name in v {
                let table = Table::read(data, rows, std::slice::from_ref(name), std::slice::from_ref(&how.by), progress)?;
                let factor = &table.factors[0];
                let pair = two(factor, how)?;
                out.groups = pair.map(|g| factor.levels[g].clone()).to_vec();
                let split = split(&table.numbers[0], Some(factor));
                let mut found = groups(name, &split[pair[0]], &split[pair[1]], how)?;
                found.left_out = table.left_out;
                out.all.push(found);
                progress.add(1);
            }
        }
        CompareWith::Pairs => {
            progress.begin((v.len() * (v.len() - 1) / 2) as u64);
            for (i, a) in v.iter().enumerate() {
                for b in &v[i + 1..] {
                    let table = Table::read(data, rows, &[a.clone(), b.clone()], &[], progress)?;
                    let [x, y] = [&table.numbers[0], &table.numbers[1]];
                    let differences: Vec<f64> = x.iter().zip(y).map(|(x, y)| x - y).collect();
                    let mut found = one(vec![a.clone(), b.clone()], vec![side(x, how.level), side(y, how.level)], &differences, how)?;
                    let c = Cross::new(&[x, y], true).products;
                    found.correlation = Some(c[(0, 1)] / (c[(0, 0)] * c[(1, 1)]).sqrt()).filter(|r| r.is_finite());
                    found.left_out = table.left_out;
                    out.all.push(found);
                    progress.add(1);
                }
            }
        }
        CompareWith::Value => {
            progress.begin(v.len() as u64);
            for name in v {
                let table = Table::read(data, rows, std::slice::from_ref(name), &[], progress)?;
                let differences: Vec<f64> = table.numbers[0].iter().map(|x| x - how.value).collect();
                let mut found = one(vec![name.clone()], vec![side(&table.numbers[0], how.level)], &differences, how)?;
                found.left_out = table.left_out;
                out.all.push(found);
                progress.add(1);
            }
        }
    }
    Ok(out)
}
