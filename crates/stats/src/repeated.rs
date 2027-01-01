//! Repeated measures: whether the means of several variables of the same rows
//! differ, such as of one question that was asked three times, and whether
//! they differ in another way from group to group.

use mimamsa_data::{Data, Progress, Rows};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::anova::Distance;
use crate::chance::{chi2_above, f_above, t_both, t_quantile};
use crate::describe::different;
use crate::linear::{Checked, five_percent};
use crate::matrix::{Cholesky, Mat};
use crate::ranks::{Adjust, Order, friedman};
use crate::table::{Table, sums};

/// An analysis of variance with repeated measures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CompareMeasures {
    /// The variables with the measures, in the order in which they were taken, such as before, after and a year later. They hold numbers on the same scale.
    pub variables: Vec<String>,
    /// A variable whose values are groups, such as treatment and control. Then the results also say whether measures change differently from group to group.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// How p values of comparisons make up for their number.
    #[serde(default)]
    pub adjust: Adjust,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for CompareMeasures {
    fn default() -> Self {
        Self { variables: Vec::new(), by: String::new(), adjust: Adjust::Holm, level: 0.05 }
    }
}

const MEASURES: usize = 60;
const GROUPS: usize = 50;

impl CompareMeasures {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        different(&self.variables, 2)?;
        if self.variables.len() > MEASURES {
            return Err(format!("There can be up to {MEASURES} measures."));
        }
        if self.variables.contains(&self.by) { Err(format!("{} can't be a measure and the groups at the same time.", self.by)) } else { Ok(()) }
    }
}

/// An effect, and what is left to compare it with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub squares: f64,
    pub left: f64,
    pub test: Checked,
    pub partial_eta: f64,
    /// Generalized eta², which can be compared with that of studies without repeated measures.
    pub general_eta: f64,
}

/// An effect on the changes between measures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moved {
    pub share: Share,
    /// The p values if degrees of freedom are corrected by Greenhouse and Geisser, by Huynh and Feldt, and by the least they can be.
    pub corrected: [f64; 3],
    /// The test that doesn't need sphericity at all (Pillai's trace). Only if there are enough rows.
    pub pillai: Option<Checked>,
}

/// The mean of a measure, in all rows or in one group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub group: Option<usize>,
    pub measure: usize,
    pub rows: usize,
    pub mean: f64,
    pub deviation: f64,
    pub error: f64,
    pub interval: [f64; 2],
}

#[derive(Clone, Debug, Default)]
pub struct Measures {
    pub rows: usize,
    pub left_out: usize,
    pub groups: Vec<String>,
    pub within: Moved,
    /// Whether changes differ between groups, and whether groups differ over all measures.
    pub both: Option<Moved>,
    pub between: Option<Share>,
    /// Whether all differences between measures spread alike (Mauchly). Only for three measures or more.
    pub sphericity: Option<Checked>,
    /// How far they do: Greenhouse and Geisser's epsilon, Huynh and Feldt's, and the lowest possible.
    pub epsilon: [f64; 3],
    /// Of all rows, as if groups were equally large, and then of each group.
    pub means: Vec<Measured>,
    pub pairs: Vec<Distance>,
    /// The same question with ranks, without regard to groups (Friedman).
    pub ranks: Option<Order>,
}

fn trace(m: &Mat) -> f64 {
    (0..m.rows).map(|i| m[(i, i)]).sum()
}

/// Pillai's test of an effect with `first` degrees of freedom.
fn pillai(h: &Mat, e: &Mat, first: f64, left: f64) -> Option<Checked> {
    let p = h.rows as f64;
    if left < p {
        return None;
    }
    let halves = Cholesky::new(&Mat::from_fn(h.rows, h.rows, |i, j| h[(i, j)] + e[(i, j)]))?;
    let v = (0..h.rows).map(|i| halves.solve(&(0..h.rows).map(|j| h[(j, i)]).collect::<Vec<_>>())[i]).sum::<f64>();
    let s = p.min(first);
    let (m, n) = (((p - first).abs() - 1.0) / 2.0, (left - p - 1.0) / 2.0);
    let (a, b) = (s * (2.0 * m + s + 1.0), s * (2.0 * n + s + 1.0));
    let value = v / (s - v) * b / a;
    Some(Checked { value, freedom: [a, b], p: f_above(value, a, b) })
}

pub fn compare_measures(data: &Data, rows: &Rows, how: &CompareMeasures, progress: &Progress) -> Result<Measures, String> {
    how.complete()?;
    let by: Vec<String> = Some(how.by.clone()).filter(|b| !b.is_empty()).into_iter().collect();
    let table = Table::read(data, rows, &how.variables, &by, progress)?;
    let factor = table.factors.first();
    if let Some(factor) = factor {
        factor.with(2, GROUPS)?;
    }
    let (n, k, g) = (table.rows(), how.variables.len(), factor.map_or(1, |f| f.levels.len()));
    let group = |place: usize| factor.map_or(0, |f| f.of[place] as usize);
    let sizes = factor.map_or_else(|| vec![n], crate::table::Factor::counts);
    if sizes.iter().any(|s| *s < 2) {
        return Err("Each group needs at least two rows with answers to all measures.".into());
    }
    let c = &table.numbers;
    let totals = sums(n, g * k, |rows, out| rows.for_each(|place| (0..k).for_each(|j| out[group(place) * k + j] += c[j][place])));
    let mean = |at: usize, j: usize| totals[at * k + j] / sizes[at] as f64;
    progress.check()?;
    // How the measures go together within each group, and in all of them.
    let products = sums(n, g * k * k, |rows, out| {
        let mut one = vec![0.0; k];
        for place in rows {
            let at = group(place);
            (0..k).for_each(|j| one[j] = c[j][place] - mean(at, j));
            for i in 0..k {
                for j in 0..=i {
                    out[(at * k + i) * k + j] += one[i] * one[j];
                }
            }
        }
    });
    let inside = Mat::from_fn(k, k, |i, j| (0..g).map(|at| products[(at * k + i.max(j)) * k + i.min(j)]).sum());
    let rows_all = n as f64;
    let (measures, left, p) = (k as f64, rows_all - g as f64, k as f64 - 1.0);

    // Differences between measures, each at right angles to the others (Helmert).
    let contrast = Mat::from_fn(k - 1, k, |i, j| {
        let m = (i + 1) as f64;
        let size = (m * (m + 1.0)).sqrt();
        if j <= i { 1.0 / size } else { f64::from(u8::from(j == i + 1)) * -m / size }
    });
    let turned = |m: &Mat| contrast.times(m).times(&contrast.turned());
    let error = turned(&inside);
    let spread = trace(&error);
    if !(spread > 1e-12 * trace(&inside)) {
        return Err("The measures always differ by the same amount, so there is nothing to test.".into());
    }
    let over: f64 = sizes.iter().map(|s| 1.0 / *s as f64).sum::<f64>() / (g * g) as f64;
    let middle: Vec<f64> = (0..k).map(|j| (0..g).map(|at| mean(at, j)).sum::<f64>() / g as f64).collect();
    let weighted: Vec<f64> = (0..k).map(|j| (0..g).map(|at| totals[at * k + j]).sum::<f64>() / rows_all).collect();
    let own = contrast.times(&Mat::from_fn(k, 1, |j, _| middle[j]));
    let within = Mat::from_fn(k - 1, k - 1, |i, j| own[(i, 0)] * own[(j, 0)] / over);
    let apart = Mat::from_fn(k, k, |i, j| (0..g).map(|at| sizes[at] as f64 * (mean(at, i) - weighted[i]) * (mean(at, j) - weighted[j])).sum());

    let squared: f64 = (0..k - 1).flat_map(|i| error.row(i).to_vec()).map(|v| v * v).sum();
    let greenhouse = spread * spread / (p * squared);
    let huynh = (((left + 1.0) * p * greenhouse - 2.0) / (p * (left - p * greenhouse))).clamp(greenhouse, 1.0);
    let epsilon = [greenhouse, huynh, 1.0 / p];
    let between_left = (0..k).flat_map(|i| inside.row(i).to_vec()).sum::<f64>() / measures;
    let share = |squares: f64, left: f64, freedom: [f64; 2]| {
        let value = squares / freedom[0] / (left / freedom[1]);
        Share {
            squares,
            left,
            test: Checked { value, freedom, p: f_above(value, freedom[0], freedom[1]) },
            partial_eta: squares / (squares + left),
            general_eta: squares / (squares + spread + between_left),
        }
    };
    let change = |h: &Mat, first: f64| {
        let share = share(trace(h), spread, [first * p, left * p]);
        let corrected = epsilon.map(|e| f_above(share.test.value, e * first * p, e * left * p));
        Moved { share, corrected, pillai: pillai(h, &error, first, left) }
    };
    let sphericity = (k > 2 && left >= p).then(|| Cholesky::new(&error)).flatten().map(|halves| {
        let log = halves.log_determinant() - p * (spread / p).ln();
        let rho = 1.0 - (2.0 * p * p + p + 2.0) / (6.0 * p * left);
        let second = (p + 2.0) * (p - 1.0) * (p - 2.0) * (2.0 * p.powi(3) + 6.0 * p * p + 3.0 * p + 2.0) / (288.0 * (left * p * rho).powi(2));
        let (z, free) = (-left * rho * log, p * (p + 1.0) / 2.0 - 1.0);
        let first = chi2_above(z, free);
        Checked { value: log.exp(), freedom: [free, 0.0], p: (first + second * (chi2_above(z, free + 4.0) - first)).clamp(0.0, 1.0) }
    });

    let far = |freedom: f64| t_quantile(1.0 - how.level / 2.0, freedom);
    let measured = |group: Option<usize>, measure: usize, rows: usize, mean: f64, deviation: f64, error: f64, freedom: f64| Measured {
        group,
        measure,
        rows,
        mean,
        deviation,
        error,
        interval: [mean - far(freedom) * error, mean + far(freedom) * error],
    };
    let mut means: Vec<Measured> = (0..k)
        .map(|j| {
            let whole = ((inside[(j, j)] + apart[(j, j)]) / (rows_all - 1.0)).sqrt();
            measured(None, j, n, middle[j], whole, (inside[(j, j)] / left * over).sqrt(), left)
        })
        .collect();
    if g > 1 {
        means.extend((0..g).flat_map(|at| (0..k).map(move |j| (at, j))).map(|(at, j)| {
            let size = sizes[at] as f64;
            let deviation = (products[(at * k + j) * k + j] / (size - 1.0)).sqrt();
            measured(Some(at), j, sizes[at], mean(at, j), deviation, deviation / size.sqrt(), size - 1.0)
        }));
    }

    let many = k * (k - 1) / 2;
    let reach = if how.adjust == Adjust::None { far(left) } else { t_quantile(1.0 - how.level / 2.0 / many as f64, left) };
    let mut pairs: Vec<Distance> = (0..k)
        .flat_map(|a| (a + 1..k).map(move |b| [a, b]))
        .map(|[a, b]| {
            let difference = middle[a] - middle[b];
            let error = ((inside[(a, a)] + inside[(b, b)] - 2.0 * inside[(a, b)]).max(0.0) / left * over).sqrt();
            let t = difference / error;
            Distance { pair: [a, b], difference, error, t, freedom: left, p: t_both(t, left), interval: [difference - reach * error, difference + reach * error] }
        })
        .collect();
    let adjusted = how.adjust.adjust(&pairs.iter().map(|d| d.p).collect::<Vec<_>>());
    pairs.iter_mut().zip(adjusted).for_each(|(d, p)| d.p = p);

    let first = g as f64 - 1.0;
    let between = (0..k).flat_map(|i| apart.row(i).to_vec()).sum::<f64>() / measures;
    Ok(Measures {
        rows: n,
        left_out: table.left_out,
        groups: factor.map(|f| f.levels.clone()).unwrap_or_default(),
        within: change(&within, 1.0),
        both: (g > 1).then(|| change(&turned(&apart), first)),
        between: (g > 1).then(|| share(between, between_left, [first, left])),
        sphericity,
        epsilon,
        means,
        pairs,
        ranks: friedman(&c.iter().map(Vec::as_slice).collect::<Vec<_>>(), how.adjust),
    })
}
