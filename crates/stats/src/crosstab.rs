//! How often each mix of two variables' values comes, and whether the two
//! have anything to do with each other.

use mimamsa_data::{Data, Progress, Rows, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{chi2_above, normal_quantile};
use crate::linear::{Checked, five_percent};
use crate::matrix::Mat;
use crate::table::{Table, sums};

/// A table of two variables with groups.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CrossTabulate {
    /// The variable whose values are the rows of the table.
    pub rows: String,
    /// The variable whose values are its columns.
    pub columns: String,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for CrossTabulate {
    fn default() -> Self {
        Self { rows: String::new(), columns: String::new(), level: 0.05 }
    }
}

impl CrossTabulate {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        if self.rows.is_empty() {
            return Err("Choose the variable for the rows of the table.".into());
        }
        if self.columns.is_empty() {
            return Err("Choose the variable for the columns of the table.".into());
        }
        if self.rows == self.columns { Err("Choose two different variables.".into()) } else { Ok(()) }
    }
}

/// How strongly two variables go together, with its standard error if it is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    pub value: f64,
    pub error: f64,
    pub interval: [f64; 2],
}

/// What only tables with two rows and two columns have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fourfold {
    /// Chi² with Yates's correction.
    pub corrected: Checked,
    /// The p value of Fisher's exact test.
    pub fisher: f64,
    /// How much larger the odds of the first column are in the first row than in the second.
    pub odds: Strength,
    /// How much likelier the first column is in the first row than in the second.
    pub risk: Strength,
}

/// Whether both variables say the same, for those with the same values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agreed {
    /// Cohen's kappa.
    pub kappa: Strength,
    /// Whether rows move to one side rather than to the other (McNemar, for larger tables Bowker).
    pub moved: Option<Checked>,
}

#[derive(Clone, Debug, Default)]
pub struct Crossed {
    pub rows: usize,
    pub left_out: usize,
    /// What the values are called.
    pub names: [Vec<String>; 2],
    pub counts: Mat,
    /// What the counts would be if the two had nothing to do with each other.
    pub expected: Mat,
    /// How far each count is from that, in standard errors.
    pub residuals: Mat,
    pub totals: [Vec<f64>; 2],
    pub chi2: Checked,
    /// The same by likelihoods (G²).
    pub likelihood: Checked,
    /// Whether one rises with the other in a straight line, if both have numbers (Mantel and Haenszel).
    pub linear: Option<Checked>,
    /// Which part of the cells is expected to have less than 5 rows, and the least that is expected.
    pub few: [f64; 2],
    pub cramer: f64,
    pub contingency: f64,
    /// For values with an order: Goodman and Kruskal's gamma, and Kendall's tau-b.
    pub ordered: Option<[Strength; 2]>,
    pub fourfold: Option<Fourfold>,
    pub agreed: Option<Agreed>,
}

const LEVELS: usize = 100;

fn strength(value: f64, error: f64, far: f64) -> Strength {
    Strength { value, error, interval: [value - far * error, value + far * error] }
}

/// The p value of Fisher's exact test of a table with two rows and columns:
/// how likely tables are that aren't likelier than this one.
fn fisher(counts: [f64; 4]) -> f64 {
    let [a, b, c, d] = counts;
    let (row, column, n) = (a + b, a + c, a + b + c + d);
    let choose = |n: f64, k: f64| libm::lgamma(n + 1.0) - libm::lgamma(k + 1.0) - libm::lgamma(n - k + 1.0);
    let density = |x: f64| (choose(column, x) + choose(n - column, row - x) - choose(n, row)).exp();
    let (least, most) = ((row + column - n).max(0.0), row.min(column));
    let here = density(a) * (1.0 + 1e-7);
    // Outwards from the most likely one, until nothing is left to add.
    let middle = ((row + 1.0) * (column + 1.0) / (n + 2.0)).floor().clamp(least, most);
    let (mut sum, mut all) = (0.0, 0.0);
    for way in [-1.0, 1.0] {
        let mut x = if way < 0.0 { middle } else { middle + 1.0 };
        while (least..=most).contains(&x) {
            let p = density(x);
            all += p;
            if p <= here {
                sum += p;
            }
            if p < 1e-18 * here.min(1e-2) {
                break;
            }
            x += way;
        }
    }
    (sum / all).min(1.0)
}

/// Gamma and tau-b with their standard errors (Brown and Benedetti).
fn ordered(n: &Mat, totals: &[Vec<f64>; 2], far: f64) -> Option<[Strength; 2]> {
    let (r, c) = (n.rows, n.columns);
    let all: f64 = totals[0].iter().sum();
    // For each cell the rows that lie in the same order with it, and those in the other.
    let mut upto = Mat::zeros(r + 1, c + 1);
    for i in 0..r {
        for j in 0..c {
            upto[(i + 1, j + 1)] = n[(i, j)] + upto[(i, j + 1)] + upto[(i + 1, j)] - upto[(i, j)];
        }
    }
    let block = |i: [usize; 2], j: [usize; 2]| upto[(i[1], j[1])] - upto[(i[0], j[1])] - upto[(i[1], j[0])] + upto[(i[0], j[0])];
    let same = |i: usize, j: usize| block([0, i], [0, j]) + block([i + 1, r], [j + 1, c]);
    let other = |i: usize, j: usize| block([0, i], [j + 1, c]) + block([i + 1, r], [0, j]);
    let cells = || (0..r).flat_map(|i| (0..c).map(move |j| (i, j)));
    let p: f64 = cells().map(|(i, j)| n[(i, j)] * same(i, j)).sum();
    let q: f64 = cells().map(|(i, j)| n[(i, j)] * other(i, j)).sum();
    if !(p + q > 0.0) {
        return None;
    }
    let gamma = (p - q) / (p + q);
    let gamma_error = 4.0 / (p + q).powi(2) * cells().map(|(i, j)| n[(i, j)] * (q * same(i, j) - p * other(i, j)).powi(2)).sum::<f64>().sqrt();
    let [across, down] = [0, 1].map(|at| all * all - totals[at].iter().map(|t| t * t).sum::<f64>());
    let w = (across * down).sqrt();
    let tau = (p - q) / w;
    let one = |(i, j): (usize, usize)| {
        let v = totals[0][i] * down + totals[1][j] * across;
        n[(i, j)] * (2.0 * w * (same(i, j) - other(i, j)) + tau * v).powi(2)
    };
    let tau_error = (cells().map(one).sum::<f64>() - all.powi(3) * tau * tau * (across + down).powi(2)).max(0.0).sqrt() / (w * w);
    Some([strength(gamma, gamma_error, far), strength(tau, tau_error, far)])
}

fn agreed(n: &Mat, totals: &[Vec<f64>; 2], far: f64) -> Agreed {
    let (k, all) = (n.rows, totals[0].iter().sum::<f64>());
    let seen = (0..k).map(|i| n[(i, i)]).sum::<f64>() / all;
    let [a, b] = [0, 1].map(|at| totals[at].iter().map(|t| t / all).collect::<Vec<_>>());
    let chance: f64 = a.iter().zip(&b).map(|(a, b)| a * b).sum();
    let value = (seen - chance) / (1.0 - chance);
    // Fleiss, Cohen and Everitt's standard error.
    let left = 1.0 - value;
    let on: f64 = (0..k).map(|i| n[(i, i)] / all * (1.0 - (a[i] + b[i]) * left).powi(2)).sum();
    let off: f64 = (0..k).flat_map(|i| (0..k).filter(move |j| *j != i).map(move |j| (i, j))).map(|(i, j)| n[(i, j)] / all * (b[i] + a[j]).powi(2)).sum();
    let error = (on + left * left * off - (value - chance * left).powi(2)).max(0.0).sqrt() / ((1.0 - chance) * all.sqrt());
    let (mut chi2, mut free) = (0.0, 0.0);
    for i in 0..k {
        for j in 0..i {
            let sum = n[(i, j)] + n[(j, i)];
            if sum > 0.0 {
                chi2 += (n[(i, j)] - n[(j, i)]).powi(2) / sum;
                free += 1.0;
            }
        }
    }
    Agreed { kappa: strength(value, error, far), moved: (free > 0.0).then(|| Checked { value: chi2, freedom: [free, 0.0], p: chi2_above(chi2, free) }) }
}

pub fn cross_tabulate(data: &Data, rows: &Rows, how: &CrossTabulate, progress: &Progress) -> Result<Crossed, String> {
    how.complete()?;
    let table = Table::read(data, rows, &[], &[how.rows.clone(), how.columns.clone()], progress)?;
    let [a, b] = [&table.factors[0], &table.factors[1]];
    a.with(2, LEVELS)?;
    b.with(2, LEVELS)?;
    progress.check()?;
    let (r, c, all) = (a.levels.len(), b.levels.len(), table.rows() as f64);
    let counted = sums(table.rows(), r * c, |rows, out| rows.for_each(|i| out[a.of[i] as usize * c + b.of[i] as usize] += 1.0));
    let n = Mat::from_fn(r, c, |i, j| counted[i * c + j]);
    let totals = [(0..r).map(|i| n.row(i).iter().sum()).collect::<Vec<f64>>(), (0..c).map(|j| (0..r).map(|i| n[(i, j)]).sum()).collect()];
    let expected = Mat::from_fn(r, c, |i, j| totals[0][i] * totals[1][j] / all);
    let cells = || (0..r).flat_map(|i| (0..c).map(move |j| (i, j)));
    let free = ((r - 1) * (c - 1)) as f64;
    let chi = |value: f64, free: f64| Checked { value, freedom: [free, 0.0], p: chi2_above(value, free) };
    let chi2 = cells().map(|at| (n[at] - expected[at]).powi(2) / expected[at]).sum::<f64>();
    let likelihood = 2.0 * cells().filter(|at| n[*at] > 0.0).map(|at| n[at] * (n[at] / expected[at]).ln()).sum::<f64>();
    let far = normal_quantile(1.0 - how.level / 2.0);
    let numbers = |values: &[Value]| values.iter().map(|v| if let Value::Number(n) = v { Some(*n) } else { None }).collect::<Option<Vec<f64>>>();
    let linear = numbers(&a.values).zip(numbers(&b.values)).map(|(x, y)| {
        let middle = |v: &[f64], t: &[f64]| v.iter().zip(t).map(|(v, t)| v * t).sum::<f64>() / all;
        let (mx, my) = (middle(&x, &totals[0]), middle(&y, &totals[1]));
        let spread = |v: &[f64], t: &[f64], m: f64| v.iter().zip(t).map(|(v, t)| t * (v - m).powi(2)).sum::<f64>();
        let both: f64 = cells().map(|(i, j)| n[(i, j)] * (x[i] - mx) * (y[j] - my)).sum();
        chi((all - 1.0) * both * both / (spread(&x, &totals[0], mx) * spread(&y, &totals[1], my)), 1.0)
    });
    let fourfold = (r == 2 && c == 2).then(|| {
        let [w, x, y, z] = [n[(0, 0)], n[(0, 1)], n[(1, 0)], n[(1, 1)]];
        // Where a cell is empty, half a row more in each keeps things finite.
        let [p, q, s, t] = if [w, x, y, z].contains(&0.0) { [w + 0.5, x + 0.5, y + 0.5, z + 0.5] } else { [w, x, y, z] };
        let ratio = |value: f64, error: f64| Strength { value, error, interval: [value * (-far * error).exp(), value * (far * error).exp()] };
        let off = ((w * z - x * y).abs() - (all / 2.0).min((w * z - x * y).abs())).powi(2) * all;
        Fourfold {
            corrected: chi(off / (totals[0].iter().product::<f64>() * totals[1].iter().product::<f64>()), 1.0),
            fisher: fisher([w, x, y, z]),
            odds: ratio(p * t / (q * s), (1.0 / p + 1.0 / q + 1.0 / s + 1.0 / t).sqrt()),
            risk: ratio(p / (p + q) / (s / (s + t)), (1.0 / p - 1.0 / (p + q) + 1.0 / s - 1.0 / (s + t)).sqrt()),
        }
    });
    let few = cells().filter(|at| expected[*at] < 5.0).count() as f64 / (r * c) as f64;
    Ok(Crossed {
        rows: table.rows(),
        left_out: table.left_out,
        names: [a.levels.clone(), b.levels.clone()],
        residuals: Mat::from_fn(r, c, |i, j| (n[(i, j)] - expected[(i, j)]) / (expected[(i, j)] * (1.0 - totals[0][i] / all) * (1.0 - totals[1][j] / all)).sqrt()),
        chi2: chi(chi2, free),
        likelihood: chi(likelihood, free),
        linear,
        few: [few, cells().map(|at| expected[at]).fold(f64::INFINITY, f64::min)],
        cramer: (chi2 / (all * (r.min(c) - 1) as f64)).sqrt(),
        contingency: (chi2 / (chi2 + all)).sqrt(),
        ordered: ordered(&n, &totals, far),
        fourfold,
        agreed: (a.values == b.values).then(|| agreed(&n, &totals, far)),
        counts: n,
        expected,
        totals,
    })
}
