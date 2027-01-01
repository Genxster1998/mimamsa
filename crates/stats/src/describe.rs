//! What answers look like: where their middle is, how far they spread, and
//! whether they are normally distributed.

use mimamsa_data::{Data, Progress, Rows};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{normal, normal_quantile, t_quantile};
use crate::linear::{Checked, five_percent, quantiles};
use crate::table::{Factor, Table, mean, sums};

/// Descriptive statistics of some variables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Describe {
    /// The variables that are described. They hold numbers.
    pub variables: Vec<String>,
    /// A variable whose values are groups, such as a region. Each group is then described on its own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for Describe {
    fn default() -> Self {
        Self { variables: Vec::new(), by: String::new(), level: 0.05 }
    }
}

/// Complains if none of some variables is chosen, or one is there twice.
pub(crate) fn different(names: &[String], least: usize) -> Result<(), String> {
    if names.len() < least {
        return Err(if least == 1 { "Choose at least one variable.".into() } else { format!("Choose at least {least} variables.") });
    }
    match names.iter().enumerate().find(|(i, name)| names[..*i].contains(name)) {
        Some((_, name)) => Err(format!("{name} is there twice. Take it out once.")),
        None => Ok(()),
    }
}

impl Describe {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        different(&self.variables, 1)?;
        if self.variables.contains(&self.by) { Err(format!("{} can't be described by its own values. Take it out of the variables.", self.by)) } else { Ok(()) }
    }
}

/// Numbers that sum up how values are spread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spreading {
    pub rows: usize,
    pub mean: f64,
    /// The standard error of the mean.
    pub error: f64,
    pub interval: [f64; 2],
    pub deviation: f64,
    /// The lowest value, the three quartiles and the highest one.
    pub five: [f64; 5],
    /// Above 0 if the longer tail is on the high side, and its standard error.
    pub skewness: [f64; 2],
    /// Above 0 if there are more values far out than in a normal distribution, and its standard error.
    pub kurtosis: [f64; 2],
    /// Shapiro and Wilk's test of a normal distribution. Only for 3 to 5,000 values.
    pub shapiro: Option<Checked>,
    /// Kolmogorov and Smirnov's test of a normal distribution, with Lilliefors's correction.
    pub lilliefors: Option<Checked>,
}

/// What charts of values are made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// How many values are in each of as many equal steps, and where the first
    /// step starts and the last one ends.
    pub counts: Vec<u32>,
    pub range: [f64; 2],
    /// Some of the values, each after what it would be if they were normally distributed.
    pub quantiles: Vec<[f64; 2]>,
    /// The last values on both sides that aren't far out.
    pub whiskers: [f64; 2],
    /// Different values that are further out: more than one and a half times
    /// the distance of the quartiles. Not all of them, if there are many.
    pub beyond: Vec<f64>,
    /// How many rows are that far out.
    pub far: usize,
}

/// One variable, in all rows or in one group of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Described {
    pub variable: String,
    /// The place of its group.
    pub group: Option<usize>,
    pub missing: usize,
    pub spreading: Spreading,
    pub shape: Shape,
}

#[derive(Clone, Debug, Default)]
pub struct Descriptions {
    pub rows: usize,
    /// The groups, if there are any.
    pub groups: Vec<String>,
    /// How many rows have no group.
    pub without: usize,
    /// Each variable with all of its groups, one after the other.
    pub all: Vec<Described>,
}

/// More groups than this can't be compared by looking at them.
const GROUPS: usize = 50;
/// How many values that are far out are remembered.
const BEYOND: usize = 60;

/// Between which values this part of sorted ones is, as in R and Excel.
pub(crate) fn part(sorted: &[f64], part: f64) -> f64 {
    let at = part * (sorted.len() - 1) as f64;
    let (low, high) = (sorted[at.floor() as usize], sorted[at.ceil() as usize]);
    low + (high - low) * at.fract()
}

/// Describes values that are sorted.
pub(crate) fn spreading(sorted: &[f64], level: f64) -> Spreading {
    let n = sorted.len();
    if n == 0 {
        return Spreading {
            mean: f64::NAN,
            error: f64::NAN,
            interval: [f64::NAN; 2],
            deviation: f64::NAN,
            five: [f64::NAN; 5],
            skewness: [f64::NAN; 2],
            kurtosis: [f64::NAN; 2],
            ..Spreading::default()
        };
    }
    let (m, rows) = (mean(sorted), n as f64);
    let powers = sums(n, 3, |rows, out| {
        for v in &sorted[rows] {
            let d = v - m;
            out[0] += d * d;
            out[1] += d * d * d;
            out[2] += d * d * d * d;
        }
    });
    let deviation = if n > 1 { (powers[0] / (rows - 1.0)).sqrt() } else { f64::NAN };
    let error = deviation / rows.sqrt();
    let far = if n > 1 { t_quantile(1.0 - level / 2.0, rows - 1.0) * error } else { f64::NAN };
    let varies = powers[0] > 0.0;
    let second = powers[0] / rows;
    let skewness = if n > 2 && varies {
        let error = (6.0 * rows * (rows - 1.0) / ((rows - 2.0) * (rows + 1.0) * (rows + 3.0))).sqrt();
        [powers[1] / rows / second.powf(1.5) * (rows * (rows - 1.0)).sqrt() / (rows - 2.0), error]
    } else {
        [f64::NAN; 2]
    };
    let kurtosis = if n > 3 && varies {
        let plain = powers[2] / rows / (second * second) - 3.0;
        let error = (24.0 * rows * (rows - 1.0).powi(2) / ((rows - 3.0) * (rows - 2.0) * (rows + 3.0) * (rows + 5.0))).sqrt();
        [(rows - 1.0) / ((rows - 2.0) * (rows - 3.0)) * ((rows + 1.0) * plain + 6.0), error]
    } else {
        [f64::NAN; 2]
    };
    Spreading {
        rows: n,
        mean: m,
        error,
        interval: [m - far, m + far],
        deviation,
        five: [0.0, 0.25, 0.5, 0.75, 1.0].map(|p| part(sorted, p)),
        skewness,
        kurtosis,
        shapiro: shapiro(sorted),
        lilliefors: lilliefors(sorted, m, deviation),
    }
}

/// Shapiro and Wilk's test (Royston's algorithm AS R94).
pub(crate) fn shapiro(sorted: &[f64]) -> Option<Checked> {
    let n = sorted.len();
    if !(3..=5000).contains(&n) || !(sorted[n - 1] > sorted[0]) {
        return None;
    }
    let polynomial = |all: &[f64], x: f64| all.iter().rev().fold(0.0, |sum, c| sum * x + c);
    let (rows, half) = (n as f64, n / 2);
    let mut a = vec![0.0; half];
    if n == 3 {
        a[0] = 0.5f64.sqrt();
    } else {
        let m: Vec<f64> = (1..=half).map(|i| normal_quantile((i as f64 - 0.375) / (rows + 0.25))).collect();
        let squares = 2.0 * m.iter().map(|m| m * m).sum::<f64>();
        let (size, small) = (squares.sqrt(), 1.0 / rows.sqrt());
        a[0] = polynomial(&[0.0, 0.221157, -0.147981, -2.07119, 4.434685, -2.706056], small) - m[0] / size;
        let (from, over) = if n > 5 {
            a[1] = -m[1] / size + polynomial(&[0.0, 0.042981, -0.293762, -1.752461, 5.682633, -3.582633], small);
            (2, (squares - 2.0 * m[0] * m[0] - 2.0 * m[1] * m[1]) / (1.0 - 2.0 * a[0] * a[0] - 2.0 * a[1] * a[1]))
        } else {
            (1, (squares - 2.0 * m[0] * m[0]) / (1.0 - 2.0 * a[0] * a[0]))
        };
        for i in from..half {
            a[i] = -m[i] / over.sqrt();
        }
    }
    let middle = mean(sorted);
    let spread: f64 = sorted.iter().map(|v| (v - middle).powi(2)).sum();
    let line: f64 = a.iter().enumerate().map(|(i, a)| a * (sorted[n - 1 - i] - sorted[i])).sum();
    let value = (line * line / spread).min(1.0);
    let left = (1.0 - value).ln();
    let p = if n == 3 {
        (6.0 / std::f64::consts::PI * (value.sqrt().asin() - 0.75f64.sqrt().asin())).max(0.0)
    } else if n <= 11 {
        let most = 0.459 * rows - 2.273;
        if left >= most {
            1e-99
        } else {
            let (m, s) = (polynomial(&[0.544, -0.39978, 0.025054, -6.714e-4], rows), polynomial(&[1.3822, -0.77857, 0.062767, -0.0020322], rows).exp());
            normal((m + (most - left).ln()) / s)
        }
    } else {
        let log = rows.ln();
        let (m, s) = (polynomial(&[-1.5861, -0.31082, -0.083751, 0.0038915], log), polynomial(&[-0.4803, -0.082676, 0.0030302], log).exp());
        normal((m - left) / s)
    };
    Some(Checked { value, freedom: [rows, 0.0], p })
}

/// How far the values are from a normal distribution at most, and how likely
/// that is (Dallal and Wilkinson's formula, Stephens's above 0.1).
pub(crate) fn lilliefors(sorted: &[f64], mean: f64, deviation: f64) -> Option<Checked> {
    let n = sorted.len();
    if n < 5 || !(deviation > 0.0) {
        return None;
    }
    let rows = n as f64;
    let one = |(i, v): (usize, &f64)| {
        let p = normal((v - mean) / deviation);
        ((i + 1) as f64 / rows - p).max(p - i as f64 / rows)
    };
    let value = sorted.par_iter().enumerate().map(one).reduce(|| 0.0, f64::max);
    let (k, size) = if n <= 100 { (value, rows) } else { (value * (rows / 100.0).powf(0.49), 100.0) };
    let root = (size + 2.78019).sqrt();
    let mut p = (-7.01256 * k * k * (size + 2.78019) + 2.99587 * k * root - 0.122119 + 0.974598 / size.sqrt() + 1.67997 / size).exp();
    if p > 0.1 {
        let k = (rows.sqrt() - 0.01 + 0.85 / rows.sqrt()) * value;
        let polynomial = |c: [f64; 5]| c.iter().rev().fold(0.0, |sum, c| sum * k + c);
        p = match k {
            k if k <= 0.302 => 1.0,
            k if k <= 0.5 => polynomial([2.76773, -19.828315, 80.709644, -138.55152, 81.218052]),
            k if k <= 0.9 => polynomial([-4.901232, 40.662806, -97.490286, 94.029866, -32.355711]),
            k if k <= 1.31 => polynomial([6.198765, -19.558097, 23.186922, -12.234627, 2.423045]),
            _ => 0.0,
        };
    }
    Some(Checked { value, freedom: [rows, 0.0], p })
}

/// What charts of sorted values need.
pub(crate) fn shape(sorted: &[f64]) -> Shape {
    let n = sorted.len();
    if n == 0 {
        return Shape::default();
    }
    let (low, high) = (sorted[0], sorted[n - 1]);
    let whole = sorted.par_iter().all(|v| v.fract() == 0.0);
    let (from, step, steps) = if whole && high - low <= 40.0 {
        // Each answer has a bar of its own.
        (low - 0.5, 1.0, (high - low) as usize + 1)
    } else {
        let rough = ((high - low) / (n as f64).sqrt().clamp(5.0, 30.0)).max(low.abs().max(high.abs()) * 1e-12).max(1e-300);
        let ten = 10f64.powf(rough.log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].map(|s| s * ten).into_iter().find(|s| *s >= rough * (1.0 - 1e-9)).unwrap_or(rough);
        let from = (low / step + 1e-9).floor() * step;
        (from, step, ((high - from) / step + 1e-9).floor() as usize + 1)
    };
    let mut counts = vec![0u32; steps];
    sorted.iter().for_each(|v| counts[(((v - from) / step + 1e-9) as usize).min(steps - 1)] += 1);
    let (lower, upper) = (part(sorted, 0.25), part(sorted, 0.75));
    let reach = 1.5 * (upper - lower);
    let (first, last) = (sorted.partition_point(|v| *v < lower - reach), sorted.partition_point(|v| *v <= upper + reach));
    let mut beyond: Vec<f64> = sorted[..first].iter().chain(&sorted[last..]).copied().collect();
    beyond.dedup();
    if beyond.len() > BEYOND {
        beyond = (0..BEYOND).map(|i| beyond[i * (beyond.len() - 1) / (BEYOND - 1)]).collect();
    }
    Shape { counts, range: [from, from + step * steps as f64], quantiles: quantiles(sorted), whiskers: [sorted[first], sorted[last - 1]], beyond, far: n - (last - first) }
}

/// The values of each group, in their order.
pub(crate) fn split(values: &[f64], factor: Option<&Factor>) -> Vec<Vec<f64>> {
    let Some(factor) = factor else { return vec![values.to_vec()] };
    let mut all: Vec<Vec<f64>> = factor.counts().into_iter().map(Vec::with_capacity).collect();
    values.iter().zip(&factor.of).for_each(|(v, g)| all[*g as usize].push(*v));
    all
}

pub fn describe(data: &Data, rows: &Rows, how: &Describe, progress: &Progress) -> Result<Descriptions, String> {
    how.complete()?;
    let by: Vec<String> = Some(how.by.clone()).filter(|b| !b.is_empty()).into_iter().collect();
    progress.begin(how.variables.len() as u64);
    let mut out = Descriptions { rows: rows.len(), ..Descriptions::default() };
    let whole = if by.is_empty() { None } else { Some(Table::read(data, rows, &[], &by, progress)?) };
    let factor = whole.as_ref().map(|t| &t.factors[0]);
    if let (Some(factor), Some(whole)) = (factor, &whole) {
        factor.with(1, GROUPS)?;
        out.groups = factor.levels.clone();
        out.without = whole.left_out;
    }
    let sizes = factor.map_or_else(|| vec![rows.len()], Factor::counts);
    for variable in &how.variables {
        progress.check()?;
        let used = whole.as_ref().map_or(rows, |w| &w.used);
        let table = match Table::read(data, used, std::slice::from_ref(variable), &by, progress) {
            Ok(table) => table,
            // No answers are a result, too, but text isn't.
            Err(e) if data.columns[data.find(variable)?].is_text() => return Err(e),
            Err(_) => {
                let empty =
                    |(i, missing): (usize, &usize)| Described { variable: variable.clone(), group: factor.map(|_| i), missing: *missing, spreading: spreading(&[], how.level), ..Described::default() };
                out.all.extend(sizes.iter().enumerate().map(empty));
                continue;
            }
        };
        let mut groups = vec![Vec::new(); sizes.len()];
        for (at, values) in split(&table.numbers[0], table.factors.first()).into_iter().enumerate() {
            // A group without any answer to this variable isn't in its table.
            let place = factor.zip(table.factors.first()).and_then(|(all, own)| all.values.iter().position(|v| *v == own.values[at])).unwrap_or(0);
            groups[place] = values;
        }
        for (at, mut values) in groups.into_iter().enumerate() {
            values.par_sort_unstable_by(f64::total_cmp);
            out.all.push(Described { variable: variable.clone(), group: factor.map(|_| at), missing: sizes[at] - values.len(), spreading: spreading(&values, how.level), shape: shape(&values) });
        }
        progress.add(1);
    }
    Ok(out)
}
