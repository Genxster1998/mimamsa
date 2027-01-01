//! The answers that a model is calculated from: standardized, with something
//! in the place of missing ones, and how they go together.

use std::ops::{Add, AddAssign, Mul};
use std::sync::Arc;

use mimamsa_data::{Answers, Data, Gaps, Matrix, MatrixKind, Progress, Rows, relations};
use rayon::prelude::*;

use crate::matrix::{Cholesky, Mat};
use crate::plan::Plan;

/// How many rows are worked on together, so that they fit in fast memory.
pub(crate) const BLOCK: usize = 512;
/// How many rows one thread takes at a time. Sums are added up part by part
/// in the same order, so that results don't depend on the number of threads.
const PART: usize = BLOCK * 64;

pub struct Sample {
    /// How many rows it is from.
    pub cases: usize,
    /// How many rows were left out, because something is missing in them.
    pub left_out: usize,
    /// How many answers are missing in the rows that are used.
    pub missing: usize,
    /// Of each variable of the plan, in its own units.
    pub means: Vec<f64>,
    pub deviations: Vec<f64>,
    pub correlations: Mat,
    pub gaps: Gaps,
    /// A matrix may come without means. They are 0 then.
    means_known: bool,
    /// There are none if only a matrix is known.
    rows: Option<(Data, Vec<usize>, Rows)>,
}

impl Sample {
    /// Reads the variables with these names in some rows.
    pub fn new(data: &Data, rows: &Rows, names: &[String], gaps: Gaps, progress: &Progress) -> Result<Self, String> {
        let variables = names.iter().map(|name| data.find(name)).collect::<Result<Vec<_>, _>>()?;
        let answers: Vec<Answers> = variables.iter().map(|&v| data.answers(v)).collect();
        let mut used = rows.clone();
        if gaps == Gaps::Casewise && answers.iter().any(|a| (0..rows.len()).any(|place| a.number(rows.at(place)).is_nan())) {
            let complete = |place: &usize| answers.iter().all(|a| !a.number(rows.at(*place)).is_nan());
            used = Rows::These(Arc::new((0..rows.len()).into_par_iter().filter(complete).map(|place| rows.at(place) as u32).collect()));
        }
        let cases = used.len();
        if cases < 3 {
            return Err(if rows.len() < 3 {
                "There are too few rows. At least 3 are needed.".into()
            } else {
                "Hardly any row has an answer to everything. Choose mean replacement for missing answers.".into()
            });
        }
        progress.check()?;
        let found: Vec<(f64, f64, usize)> = answers.par_iter().map(|a| spread(a, &used, gaps)).collect();
        for ((_, deviation, found), name) in found.iter().zip(names) {
            if *found == 0 {
                return Err(format!("{name} has no answers in these rows."));
            }
            if !(*deviation > 0.0) {
                return Err(format!("{name} has the same answer in all rows, so it can't explain anything. Take it out of the model."));
            }
        }
        let between = relations(data, &variables, &used, gaps, false, progress)?;
        let correlations = Mat::from_fn(variables.len(), variables.len(), |i, j| between.values[i][j]);
        if !correlations.is_finite() {
            return Err("Some indicators are never answered by the same people. Choose mean replacement for missing answers.".into());
        }
        Ok(Self {
            cases,
            left_out: rows.len() - cases,
            missing: found.iter().map(|(_, _, found)| cases - found).sum(),
            means: found.iter().map(|f| f.0).collect(),
            deviations: found.iter().map(|f| f.1).collect(),
            correlations,
            gaps,
            means_known: true,
            rows: Some((data.clone(), variables, used)),
        })
    }

    /// From a covariance or correlation matrix, without any rows.
    pub fn of_matrix(matrix: &Matrix, names: &[String]) -> Result<Self, String> {
        let at = names.iter().map(|name| matrix.names.iter().position(|n| n == name).ok_or_else(|| format!("{name} isn't in the matrix."))).collect::<Result<Vec<_>, _>>()?;
        let values = Mat::from_fn(at.len(), at.len(), |i, j| matrix.values[at[i]][at[j]]);
        let trouble = "This matrix can't be calculated with: some variables don't vary, or values are missing.";
        let correlations = values.correlations().filter(Mat::is_finite).ok_or(trouble)?;
        let deviation = |i: usize| match &matrix.deviations {
            _ if matrix.kind == MatrixKind::Covariance => values[(i, i)].sqrt(),
            Some(deviations) => deviations[at[i]],
            None => 1.0,
        };
        Ok(Self {
            cases: matrix.cases as usize,
            left_out: 0,
            missing: 0,
            means: at.iter().map(|&a| matrix.means.as_ref().map_or(0.0, |m| m[a])).collect(),
            deviations: (0..at.len()).map(deviation).collect(),
            correlations,
            gaps: Gaps::Casewise,
            means_known: matrix.means.is_some(),
            rows: None,
        })
    }

    pub fn has_rows(&self) -> bool {
        self.rows.is_some()
    }

    pub fn has_means(&self) -> bool {
        self.means_known
    }

    /// Hands over the standardized answers of one part of the rows, a block at
    /// a time: all of the first variable, then all of the second, and so on.
    /// Missing ones are 0, which is the mean.
    fn part(&self, part: usize, mut give: impl FnMut(&[f64], usize)) {
        let Some((data, variables, rows)) = &self.rows else { return };
        let answers: Vec<Answers> = variables.iter().map(|&v| data.answers(v)).collect();
        let mut block = vec![0.0; answers.len() * BLOCK];
        let end = rows.len().min((part + 1) * PART);
        for from in (part * PART..end).step_by(BLOCK) {
            let n = (end - from).min(BLOCK);
            for (i, answers) in answers.iter().enumerate() {
                let values = &mut block[i * BLOCK..][..n];
                rows.copy(answers, from, values);
                let (mean, deviation) = (self.means[i], self.deviations[i]);
                values.iter_mut().for_each(|v| *v = if v.is_nan() { 0.0 } else { (*v - mean) / deviation });
            }
            give(&block, n);
        }
    }

    fn parts(&self) -> usize {
        if self.rows.is_some() { self.cases.div_ceil(PART) } else { 0 }
    }

    /// How constructs and their products go together, in all rows.
    pub(crate) fn second(&self, plan: &Plan, lines: &[Line]) -> Moments {
        let one = |part: usize| {
            let mut out = Moments::new(plan.nodes());
            let (mut nodes, mut spare) = (vec![0.0; plan.nodes() * BLOCK], vec![0.0; BLOCK]);
            self.part(part, |block, n| {
                fill(plan, lines, block, n, &mut nodes);
                out.add(&nodes, n, None, &mut spare);
            });
            out
        };
        let parts: Vec<Moments> = (0..self.parts()).into_par_iter().map(one).collect();
        let mut all = Moments::new(plan.nodes());
        parts.iter().for_each(|p| all.join(p));
        all
    }

    /// The constructs' scores in each row that is used.
    pub(crate) fn scores(&self, lines: &[Line]) -> Vec<Vec<f64>> {
        let one = |part: usize| {
            let mut out = vec![Vec::with_capacity(PART); lines.len()];
            self.part(part, |block, n| {
                for (line, out) in lines.iter().zip(&mut out) {
                    let from = out.len();
                    out.resize(from + n, 0.0);
                    line.fill(block, &mut out[from..]);
                }
            });
            out
        };
        let parts: Vec<_> = (0..self.parts()).into_par_iter().map(one).collect();
        (0..lines.len()).map(|c| parts.iter().flat_map(|p| p[c].iter().copied()).collect()).collect()
    }

    /// How the answers are spread, once `solver` has made them independent of
    /// each other: the squares of all third moments (if `full`), and the sum
    /// of the fourth powers of how far each row is from the middle.
    pub(crate) fn shape(&self, solver: &Cholesky, full: bool, progress: &Progress) -> Result<Option<(f64, f64)>, String> {
        let p = self.means.len();
        if !self.has_rows() {
            return Ok(None);
        }
        let one = |part: usize| -> Result<(Vec<f64>, f64), String> {
            let (mut cubes, mut fourth) = (vec![0.0; if full { p * (p + 1) * (p + 2) / 6 } else { 0 }], 0.0);
            let (mut even, mut pair, mut row, mut far) = (vec![0.0; p * BLOCK], vec![0.0; BLOCK], vec![0.0; p], vec![0.0; BLOCK]);
            let mut stopped = Ok(());
            self.part(part, |block, n| {
                if stopped.is_err() {
                    return;
                }
                stopped = progress.check();
                far.fill(0.0);
                for i in 0..n {
                    (0..p).for_each(|v| row[v] = block[v * BLOCK + i]);
                    solver.forward(&mut row);
                    (0..p).for_each(|v| even[v * BLOCK + i] = row[v]);
                    far[i] = row.iter().map(|x| x * x).sum();
                }
                fourth += far[..n].iter().map(|d| d * d).sum::<f64>();
                if !full {
                    return;
                }
                let mut at = 0;
                for a in 0..p {
                    for b in a..p {
                        pair[..n].iter_mut().zip(&even[a * BLOCK..]).zip(&even[b * BLOCK..]).for_each(|((o, x), y)| *o = x * y);
                        for c in b..p {
                            cubes[at] += dot(&pair[..n], &even[c * BLOCK..][..n]);
                            at += 1;
                        }
                    }
                }
            });
            stopped.map(|()| (cubes, fourth))
        };
        let parts: Vec<_> = (0..self.parts()).into_par_iter().map(one).collect::<Result<_, _>>()?;
        let (mut sums, mut fourth) = (vec![0.0; parts.first().map_or(0, |p| p.0.len())], 0.0);
        for (cubes, more) in &parts {
            sums.iter_mut().zip(cubes).for_each(|(s, c)| *s += c);
            fourth += more;
        }
        // Each comes as often as its three variables can be put in order.
        let (mut all, mut at) = (0.0, 0);
        if full {
            for a in 0..p {
                for b in a..p {
                    for c in b..p {
                        let times = if a == c {
                            1.0
                        } else if a == b || b == c {
                            3.0
                        } else {
                            6.0
                        };
                        all += times * sums[at] * sums[at];
                        at += 1;
                    }
                }
            }
        }
        Ok(Some((all, fourth)))
    }

    /// Which of the data's rows are used, in the order of the scores.
    pub fn used(&self) -> Option<&Rows> {
        self.rows.as_ref().map(|(_, _, rows)| rows)
    }

    /// Takes the answers into memory in a form that is quick to go through
    /// again and again.
    pub(crate) fn stored(&self) -> Stored {
        let k = self.means.len();
        let holes: Vec<usize> = match &self.rows {
            Some((data, variables, rows)) if self.gaps == Gaps::Pairwise => {
                let gone = |v: &usize| (0..rows.len()).any(|place| data.answers(variables[*v]).number(rows.at(place)).is_nan());
                (0..k).into_par_iter().filter(gone).collect()
            }
            _ => Vec::new(),
        };
        // For pairwise deletion there are also the squares, and for each
        // variable with something missing, where it is there.
        let columns = if holes.is_empty() { k } else { 2 * k + holes.len() };
        let one = |part: usize| {
            let mut out: Vec<f32> = Vec::with_capacity(columns * PART);
            let mut row = part * PART;
            self.part(part, |block, n| {
                let at = out.len();
                out.resize(at + columns * BLOCK, 0.0);
                let out = &mut out[at..];
                out.iter_mut().zip(block).for_each(|(o, v)| *o = *v as f32);
                if let Some((data, variables, rows)) = self.rows.as_ref().filter(|_| !holes.is_empty()) {
                    out[k * BLOCK..].iter_mut().zip(block).for_each(|(o, v)| *o = (*v * *v) as f32);
                    for (h, &v) in holes.iter().enumerate() {
                        let answers = data.answers(variables[v]);
                        let there = &mut out[(2 * k + h) * BLOCK..][..n];
                        there.iter_mut().enumerate().for_each(|(i, o)| *o = if answers.number(rows.at(row + i)).is_nan() { 0.0 } else { 1.0 });
                    }
                }
                row += n;
            });
            out
        };
        let values: Vec<f32> = (0..self.parts()).into_par_iter().map(one).collect::<Vec<_>>().concat();
        Stored { rows: self.cases, k, columns, holes, values }
    }
}

/// Mean, standard deviation, and how many answers there are.
fn spread(answers: &Answers, rows: &Rows, gaps: Gaps) -> (f64, f64, usize) {
    let mut block = [0.0; BLOCK];
    let mut each = |give: &mut dyn FnMut(f64)| {
        for from in (0..rows.len()).step_by(BLOCK) {
            let values = &mut block[..(rows.len() - from).min(BLOCK)];
            rows.copy(answers, from, values);
            values.iter().filter(|v| !v.is_nan()).for_each(|v| give(*v));
        }
    };
    let (mut sum, mut found) = (0.0, 0usize);
    each(&mut |v| {
        sum += v;
        found += 1;
    });
    if found == 0 {
        return (f64::NAN, f64::NAN, 0);
    }
    let rough = sum / found as f64;
    let (mut off, mut square) = (0.0, 0.0);
    each(&mut |v| {
        off += v - rough;
        square += (v - rough) * (v - rough);
    });
    let n = found as f64;
    let rest = (square - off * off / n).max(0.0);
    // A mean in the place of a missing answer adds a row, but no spread.
    let over = if gaps == Gaps::Mean { rows.len() } else { found };
    // What is left of a variable that never changes is only noise.
    let varies = rest > 1e-12 * (square + n * rough * rough);
    (rough + off / n, if varies { (rest / (over as f64 - 1.0)).sqrt() } else { 0.0 }, found)
}

/// A construct's score as a sum of standardized answers.
pub(crate) struct Line {
    /// Which variable, and how much of it.
    pub parts: Vec<(usize, f64)>,
    pub shift: f64,
}

pub(crate) trait Number: Copy + Default + Add<Output = Self> + Mul<Output = Self> + AddAssign + Into<f64> {
    fn of(value: f64) -> Self;
}

impl Number for f64 {
    fn of(value: f64) -> Self {
        value
    }
}

impl Number for f32 {
    fn of(value: f64) -> Self {
        value as Self
    }
}

impl Line {
    fn fill<T: Number>(&self, block: &[T], out: &mut [T]) {
        out.fill(T::of(self.shift));
        for &(variable, weight) in &self.parts {
            let weight = T::of(weight);
            out.iter_mut().zip(&block[variable * BLOCK..]).for_each(|(o, x)| *o += weight * *x);
        }
    }
}

/// Works out the constructs' scores and their products in one block of rows.
fn fill<T: Number>(plan: &Plan, lines: &[Line], block: &[T], n: usize, nodes: &mut [T]) {
    for (line, out) in lines.iter().zip(nodes.as_chunks_mut::<BLOCK>().0) {
        line.fill(block, &mut out[..n]);
    }
    let (scores, products) = nodes.split_at_mut(lines.len() * BLOCK);
    for (product, out) in plan.products.iter().zip(products.as_chunks_mut::<BLOCK>().0) {
        out[..n].copy_from_slice(&scores[product.factors[0] * BLOCK..][..n]);
        for factor in &product.factors[1..] {
            out[..n].iter_mut().zip(&scores[factor * BLOCK..]).for_each(|(o, x)| *o = *o * *x);
        }
    }
}

/// Sums over rows, from which means and covariances come.
pub(crate) struct Moments {
    pub rows: f64,
    one: Vec<f64>,
    /// Only the half below the diagonal is filled.
    two: Mat,
}

impl Moments {
    pub fn new(columns: usize) -> Self {
        Self { rows: 0.0, one: vec![0.0; columns], two: Mat::zeros(columns, columns) }
    }

    pub fn clear(&mut self) {
        self.rows = 0.0;
        self.one.fill(0.0);
        (0..self.two.rows).for_each(|i| self.two.row_mut(i).fill(0.0));
    }

    /// Adds a block of rows, each as often as `counts` says.
    pub fn add<T: Number>(&mut self, columns: &[T], n: usize, counts: Option<&[T]>, spare: &mut [T]) {
        self.rows += counts.map_or(n as f64, |c| c[..n].iter().map(|c| (*c).into()).sum());
        for i in 0..self.one.len() {
            let x = &columns[i * BLOCK..][..n];
            let x = match counts {
                Some(counts) => {
                    spare[..n].iter_mut().zip(x).zip(counts).for_each(|((s, x), c)| *s = *x * *c);
                    &spare[..n]
                }
                None => x,
            };
            self.one[i] += total(x);
            for (j, sum) in self.two.row_mut(i)[..=i].iter_mut().enumerate() {
                *sum += dot(x, &columns[j * BLOCK..][..n]);
            }
        }
    }

    fn join(&mut self, other: &Self) {
        self.rows += other.rows;
        self.one.iter_mut().zip(&other.one).for_each(|(a, b)| *a += b);
        for i in 0..self.two.rows {
            self.two.row_mut(i).iter_mut().zip(other.two.row(i)).for_each(|(a, b)| *a += b);
        }
    }

    pub fn means(&self) -> Vec<f64> {
        self.one.iter().map(|s| s / self.rows).collect()
    }

    pub fn covariances(&self) -> Mat {
        let n = self.rows;
        Mat::from_fn(self.one.len(), self.one.len(), |i, j| {
            let (i, j) = (i.max(j), i.min(j));
            (self.two[(i, j)] - self.one[i] * self.one[j] / n) / (n - 1.0)
        })
    }
}

/// Many sums at once keep the processor busy. They are always added up in the
/// same order, so that every computer finds the same.
const LANES: usize = 16;

fn total<T: Number>(x: &[T]) -> f64 {
    let mut sums = [T::default(); LANES];
    let (chunks, rest) = x.as_chunks::<LANES>();
    for x in chunks {
        sums.iter_mut().zip(x).for_each(|(s, x)| *s += *x);
    }
    sums.iter().chain(rest).map(|s| (*s).into()).sum()
}

fn dot<T: Number>(a: &[T], b: &[T]) -> f64 {
    let mut sums = [T::default(); LANES];
    let ((a, a_rest), (b, b_rest)) = (a.as_chunks::<LANES>(), b.as_chunks::<LANES>());
    for (a, b) in a.iter().zip(b) {
        for i in 0..LANES {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().map(|s| (*s).into()).sum::<f64>() + a_rest.iter().zip(b_rest).map(|(a, b)| (*a * *b).into()).sum::<f64>()
}

/// The standardized answers of all rows, for drawing bootstrap samples.
pub(crate) struct Stored {
    pub rows: usize,
    k: usize,
    columns: usize,
    /// Variables with something missing, if pairs of answers are used.
    holes: Vec<usize>,
    /// Block after block, and in each of them column after column.
    values: Vec<f32>,
}

/// What a bootstrap sample is like.
pub(crate) struct Drawn {
    pub means: Vec<f64>,
    pub deviations: Vec<f64>,
    pub covariances: Mat,
    pub correlations: Mat,
}

/// Memory that one sample after another can use.
pub(crate) struct Spare {
    counts: Vec<f32>,
    block: Vec<f32>,
    nodes: Vec<f32>,
    first: Moments,
}

impl Stored {
    /// `nodes` are the constructs and products that are worked out row by row.
    pub fn spare(&self, nodes: usize) -> Spare {
        Spare { counts: vec![0.0; BLOCK], block: vec![0.0; BLOCK], nodes: vec![0.0; nodes * BLOCK], first: Moments::new(self.columns) }
    }

    fn each(&self, counts: &[u8], spare: &mut [f32], mut give: impl FnMut(&[f32], &[f32], usize)) {
        for (block, counts) in self.values.chunks_exact(self.columns * BLOCK).zip(counts.chunks(BLOCK)) {
            spare.iter_mut().zip(counts).for_each(|(s, c)| *s = f32::from(*c));
            give(block, &spare[..counts.len()], counts.len());
        }
    }

    /// How the variables go together in a sample that has each row this often.
    /// `None` if one of them has the same answer in all rows.
    pub fn draw(&self, counts: &[u8], spare: &mut Spare) -> Option<Drawn> {
        let Spare { counts: numbers, block: extra, first: m, .. } = spare;
        m.clear();
        self.each(counts, numbers, |block, counts, n| m.add(block, n, Some(counts), extra));
        let k = self.k;
        if self.holes.is_empty() {
            let covariances = m.covariances();
            let correlations = covariances.correlations()?;
            return Some(Drawn { means: m.means(), deviations: (0..k).map(|i| covariances[(i, i)].sqrt()).collect(), covariances, correlations });
        }
        // Over the rows that have both answers. Column `k + i` has the squares
        // of variable `i`, and those from `2 * k` on say who answered.
        let two = |i: usize, j: usize| m.two[(i.max(j), i.min(j))];
        let hole = |i: usize| self.holes.iter().position(|h| *h == i).map(|h| 2 * k + h);
        let over = |column: usize, other: usize| hole(other).map_or(m.one[column], |h| two(column, h));
        let both = |i: usize, j: usize| match (hole(i), hole(j)) {
            (Some(a), Some(b)) => two(a, b),
            (Some(a), None) | (None, Some(a)) => m.one[a],
            (None, None) => m.rows,
        };
        let spread = |i: usize, j: usize| over(k + i, j) - over(i, j).powi(2) / both(i, j);
        let correlations = Mat::from_fn(k, k, |i, j| if i == j { 1.0 } else { (two(i, j) - over(i, j) * over(j, i) / both(i, j)) / (spread(i, j) * spread(j, i)).sqrt() });
        let deviations: Vec<f64> = (0..k).map(|i| (spread(i, i) / (both(i, i) - 1.0)).sqrt()).collect();
        if !correlations.is_finite() || deviations.iter().any(|d| !(*d > 0.0)) {
            return None;
        }
        let covariances = Mat::from_fn(k, k, |i, j| correlations[(i, j)] * deviations[i] * deviations[j]);
        Some(Drawn { means: (0..k).map(|i| over(i, i) / both(i, i)).collect(), deviations, covariances, correlations })
    }

    /// How constructs and their products go together in such a sample.
    pub fn second(&self, counts: &[u8], plan: &Plan, lines: &[Line], spare: &mut Spare) -> Moments {
        let mut out = Moments::new(plan.nodes());
        let Spare { counts: numbers, block: extra, nodes, .. } = spare;
        self.each(counts, numbers, |block, counts, n| {
            fill(plan, lines, block, n, nodes);
            out.add(nodes, n, Some(counts), extra);
        });
        out
    }
}
