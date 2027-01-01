//! Whether some questions measure the same thing (Cronbach's alpha and
//! others), and whether raters agree (intraclass correlations).

use mimamsa_data::{Data, Progress, Rows};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{f_above, f_quantile};
use crate::describe::different;
use crate::factors::{one_factor, squared};
use crate::linear::{Checked, five_percent};
use crate::matrix::Mat;
use crate::table::{Cross, Table, sums};

/// The reliability of a scale.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CheckReliability {
    /// The questions of one scale, or the ratings of the same things by several raters. They hold numbers, and high values mean the same in all of them.
    pub variables: Vec<String>,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for CheckReliability {
    fn default() -> Self {
        Self { variables: Vec::new(), level: 0.05 }
    }
}

impl CheckReliability {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        different(&self.variables, 2)?;
        if self.variables.len() > 300 { Err("There can be up to 300 variables.".into()) } else { Ok(()) }
    }
}

/// One of the questions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub mean: f64,
    pub deviation: f64,
    /// How it goes together with the sum of the others.
    pub rest: f64,
    /// How much of it the others explain.
    pub explained: f64,
    /// Cronbach's alpha without it.
    pub without: f64,
}

/// An intraclass correlation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agreement {
    pub value: f64,
    pub interval: [f64; 2],
    pub test: Checked,
}

#[derive(Clone, Debug, Default)]
pub struct Reliability {
    pub rows: usize,
    pub left_out: usize,
    pub alpha: f64,
    pub interval: [f64; 2],
    /// Alpha as if all questions spread alike.
    pub standardized: f64,
    /// McDonald's omega, which lets questions count differently. None if they have no single factor.
    pub omega: Option<f64>,
    /// Guttman's lambda 2, which is never below alpha.
    pub lambda: f64,
    /// Both halves of the questions against each other (Spearman and Brown).
    pub halves: f64,
    /// The mean correlation of two questions.
    pub between: f64,
    pub items: Vec<Item>,
    /// The mean and standard deviation of the sum of all questions.
    pub sum: [f64; 2],
    /// Intraclass correlations of a single rating, then of the mean of all. In each:
    /// raters differ from row to row, raters are some of many, and only their order of rows counts.
    pub agreement: [Option<Agreement>; 6],
}

fn alpha(c: &Mat, items: &[usize]) -> f64 {
    let k = items.len() as f64;
    let all: f64 = items.iter().flat_map(|i| items.iter().map(move |j| c[(*i, *j)])).sum();
    let own: f64 = items.iter().map(|i| c[(*i, *i)]).sum();
    k / (k - 1.0) * (1.0 - own / all)
}

pub fn check_reliability(data: &Data, rows: &Rows, how: &CheckReliability, progress: &Progress) -> Result<Reliability, String> {
    how.complete()?;
    let table = Table::read(data, rows, &how.variables, &[], progress)?;
    let (n, k) = (table.rows(), how.variables.len());
    if n < 3 {
        return Err("At least three rows need answers to all of these variables.".into());
    }
    let cross = Cross::new(&table.numbers.iter().map(Vec::as_slice).collect::<Vec<_>>(), true);
    if let Some(same) = (0..k).find(|i| !(cross.products[(*i, *i)] > 0.0)) {
        return Err(format!("{} has the same value in all rows that can be used. Take it out.", how.variables[same]));
    }
    progress.check()?;
    let (m, p) = (n as f64, k as f64);
    let c = Mat::from_fn(k, k, |i, j| cross.products[(i, j)] / (m - 1.0));
    let r = c.correlations().ok_or("The correlations can't be worked out.")?;
    let everything: Vec<usize> = (0..k).collect();
    let pairs = || (0..k).flat_map(|i| (0..i).map(move |j| (i, j)));
    let whole: f64 = everything.iter().map(|i| c.row(*i).iter().sum::<f64>()).sum();
    if !(whole > 1e-12 * (0..k).map(|i| c[(i, i)]).sum::<f64>()) {
        return Err("The sum of these variables is the same in all rows, so they can't be one scale. Were some asked the other way round? Then reverse them first.".into());
    }
    let value = alpha(&c, &everything);
    let [first, second] = [m - 1.0, (m - 1.0) * (p - 1.0)];
    let end = |above: f64| 1.0 - (1.0 - value) * f_quantile(above, first, second);
    let between = pairs().map(|at| r[at]).sum::<f64>() / (p * (p - 1.0) / 2.0);
    let omega = (k > 2).then(|| one_factor(&r, progress).ok()).flatten().map(|l| {
        let common = (0..k).map(|i| l[i] * c[(i, i)].sqrt()).sum::<f64>().powi(2);
        common / (common + (0..k).map(|i| c[(i, i)] * (1.0 - l[i] * l[i])).sum::<f64>())
    });
    let explained = squared(&r);
    let items = (0..k)
        .map(|i| {
            let others: Vec<usize> = everything.iter().copied().filter(|j| *j != i).collect();
            let with: f64 = others.iter().map(|j| c[(i, *j)]).sum();
            let rest: f64 = others.iter().flat_map(|a| others.iter().map(|b| c[(*a, *b)])).sum();
            Item {
                mean: cross.centres[i],
                deviation: c[(i, i)].sqrt(),
                rest: with / (c[(i, i)] * rest).sqrt(),
                explained: explained.as_ref().map_or(f64::NAN, |e| e[i]),
                without: if k > 2 { alpha(&c, &others) } else { f64::NAN },
            }
        })
        .collect();
    let apart = pairs().map(|at| c[at]).sum::<f64>() * 2.0;
    let squares = pairs().map(|at| c[at].powi(2)).sum::<f64>() * 2.0;
    let half = k.div_ceil(2);
    let part = |a: std::ops::Range<usize>, b: std::ops::Range<usize>| a.flat_map(|i| b.clone().map(move |j| (i, j))).map(|at| c[at]).sum::<f64>();
    let (one, other, both) = (part(0..half, 0..half), part(half..k, half..k), part(0..half, half..k));
    let split = both / (one * other).sqrt();
    Ok(Reliability {
        rows: n,
        left_out: table.left_out,
        alpha: value,
        interval: [end(how.level / 2.0), end(1.0 - how.level / 2.0)],
        standardized: p * between / (1.0 + (p - 1.0) * between),
        omega,
        lambda: (apart + (p / (p - 1.0) * squares).sqrt()) / whole,
        halves: 2.0 * split / (1.0 + split),
        between,
        items,
        sum: [cross.centres.iter().sum(), whole.sqrt()],
        agreement: agreement(&table, &cross, how.level),
    })
}

/// Intraclass correlations (Shrout and Fleiss, McGraw and Wong).
fn agreement(table: &Table, cross: &Cross, level: f64) -> [Option<Agreement>; 6] {
    let (n, k) = (table.rows() as f64, table.numbers.len() as f64);
    let middle = cross.centres.iter().sum::<f64>() / k;
    let c = &table.numbers;
    let of_rows = sums(table.rows(), 1, |rows, out| {
        out[0] = rows.map(|place| (c.iter().zip(&cross.centres).map(|(c, m)| c[place] - m).sum::<f64>() / k).powi(2)).sum();
    })[0]
        * k;
    let of_raters = n * cross.centres.iter().map(|m| (m - middle).powi(2)).sum::<f64>();
    let left = (0..c.len()).map(|i| cross.products[(i, i)]).sum::<f64>() - of_rows;
    let (rows, raters) = (of_rows / (n - 1.0), of_raters / (k - 1.0));
    let error = left / ((n - 1.0) * (k - 1.0));
    let within = (of_raters + left) / (n * (k - 1.0));
    if !(error > 0.0) {
        return [None; 6];
    }
    let part = level / 2.0;
    // Of one rating, and of the mean of all, from an F value.
    let plain = |under: f64, free: f64| {
        let f = rows / under;
        let test = Checked { value: f, freedom: [n - 1.0, free], p: f_above(f, n - 1.0, free) };
        let (low, high) = (f / f_quantile(part, n - 1.0, free), f * f_quantile(part, free, n - 1.0));
        [
            Agreement { value: (f - 1.0) / (f + k - 1.0), interval: [low, high].map(|e| (e - 1.0) / (e + k - 1.0)), test },
            Agreement { value: 1.0 - 1.0 / f, interval: [low, high].map(|e| 1.0 - 1.0 / e), test },
        ]
    };
    let free = (n - 1.0) * (k - 1.0);
    let [one, one_mean] = plain(within, n * (k - 1.0));
    let [three, three_mean] = plain(error, free);
    let two = (rows - error) / (rows + (k - 1.0) * error + k * (raters - error) / n);
    let f = raters / error;
    let side = n * (1.0 + (k - 1.0) * two) - k * two;
    let v = free * (k * two * f + side).powi(2) / ((n - 1.0) * (k * two * f).powi(2) + side * side);
    let (up, down) = (f_quantile(part, n - 1.0, v), f_quantile(part, v, n - 1.0));
    let other = k * raters + (k * n - k - n) * error;
    let interval = [n * (rows - up * error) / (up * other + n * rows), n * (down * rows - error) / (other + n * down * rows)];
    let second = Agreement { value: two, interval, test: three.test };
    let mean = |v: f64| v * k / (1.0 + v * (k - 1.0));
    let second_mean = Agreement { value: (rows - error) / (rows + (raters - error) / n), interval: interval.map(mean), test: three.test };
    [Some(one), Some(second), Some(three), Some(one_mean), Some(second_mean), Some(three_mean)]
}
