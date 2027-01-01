//! The answers that a model is calculated from: standardized, with something
//! in the place of missing ones, and how they go together.

use std::ops::{Add, AddAssign, Mul, Range};
use std::sync::Arc;

use mimamsa_data::{Answers, Data, Gaps, Matrix, MatrixKind, Progress, Rows, Value, relations};
use rayon::prelude::*;

use crate::copula::terms;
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
    /// How much each row that is used counts, 1 on average. `None` if all
    /// count the same.
    weights: Option<Vec<f64>>,
}

impl Sample {
    /// Reads the variables with these names in some rows.
    pub fn new(data: &Data, rows: &Rows, names: &[String], gaps: Gaps, progress: &Progress) -> Result<Self, String> {
        Self::weighted(data, rows, names, gaps, None, progress)
    }

    /// The same, with a variable that says how much each row counts. Rows
    /// where it is missing or not above 0 are left out.
    pub fn weighted(data: &Data, rows: &Rows, names: &[String], gaps: Gaps, weight: Option<&str>, progress: &Progress) -> Result<Self, String> {
        let variables = names.iter().map(|name| data.find(name)).collect::<Result<Vec<_>, _>>()?;
        let answers: Vec<Answers> = variables.iter().map(|&v| data.answers(v)).collect();
        let weighing = weight.map(|name| data.find(name)).transpose()?.map(|v| data.answers(v));
        if weighing.is_some() && gaps == Gaps::Pairwise {
            return Err("Rows can't be weighted together with pairwise deletion. Choose mean replacement for missing answers.".into());
        }
        let mut used = rows.clone();
        let whole = |place: &usize| {
            let row = rows.at(*place);
            weighing.as_ref().is_none_or(|w| w.number(row) > 0.0) && (gaps != Gaps::Casewise || answers.iter().all(|a| !a.number(row).is_nan()))
        };
        if (weighing.is_some() || gaps == Gaps::Casewise) && !(0..rows.len()).into_par_iter().all(|place| whole(&place)) {
            used = Rows::These(Arc::new((0..rows.len()).into_par_iter().filter(whole).map(|place| rows.at(place) as u32).collect()));
        }
        let cases = used.len();
        if let Some(name) = weight.filter(|_| cases < 3 && rows.len() >= 3) {
            return Err(format!("Hardly any row has a weight above 0 in {name}. Choose another weighting variable."));
        }
        let weights = weighing.map(|w| {
            let all: Vec<f64> = (0..cases).map(|place| w.number(used.at(place))).collect();
            let mean = all.iter().sum::<f64>() / cases as f64;
            all.into_iter().map(|w| w / mean).collect::<Vec<f64>>()
        });
        if cases < 3 {
            return Err(if rows.len() < 3 {
                "There are too few rows. At least 3 are needed.".into()
            } else {
                "Hardly any row has an answer to everything. Choose mean replacement for missing answers.".into()
            });
        }
        progress.check()?;
        let found: Vec<(f64, f64, usize)> = answers.par_iter().map(|a| spread(a, &used, gaps, weights.as_deref())).collect();
        for ((_, deviation, found), name) in found.iter().zip(names) {
            if *found == 0 {
                return Err(format!("{name} has no answers in these rows."));
            }
            if !(*deviation > 0.0) {
                return Err(format!("{name} has the same answer in all rows, so it can't explain anything. Take it out of the model."));
            }
        }
        let mut correlations = Mat::zeros(0, 0);
        if weights.is_none() {
            let between = relations(data, &variables, &used, gaps, false, progress)?;
            correlations = Mat::from_fn(variables.len(), variables.len(), |i, j| between.values[i][j]);
            if !correlations.is_finite() {
                return Err("Some indicators are never answered by the same people. Choose mean replacement for missing answers.".into());
            }
        }
        let mut sample = Self {
            cases,
            left_out: rows.len() - cases,
            missing: found.iter().map(|(_, _, found)| cases - found).sum(),
            means: found.iter().map(|f| f.0).collect(),
            deviations: found.iter().map(|f| f.1).collect(),
            correlations,
            gaps,
            means_known: true,
            rows: Some((data.clone(), variables, used)),
            weights,
        };
        if sample.weights.is_some() {
            sample.correlations = sample.moments().covariances().correlations().ok_or("With these weights, some indicators don't vary. Choose another weighting variable.")?;
        }
        Ok(sample)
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
            weights: None,
        })
    }

    pub fn has_rows(&self) -> bool {
        self.rows.is_some()
    }

    pub fn has_means(&self) -> bool {
        self.means_known
    }

    /// The two answers to a variable, the lower one first, if nobody gave
    /// another one.
    pub fn two_answers(&self, variable: usize) -> Option<[f64; 2]> {
        let (data, variables, rows) = self.rows.as_ref()?;
        let answers = data.answers(variables[variable]);
        let (mut block, mut found) = ([0.0; BLOCK], [f64::NAN; 2]);
        for from in (0..rows.len()).step_by(BLOCK) {
            let values = &mut block[..(rows.len() - from).min(BLOCK)];
            rows.copy(&answers, from, values);
            for v in values.iter().filter(|v| !v.is_nan()) {
                if !found.contains(v) {
                    *found.iter_mut().find(|f| f.is_nan())? = *v;
                }
            }
        }
        let [a, b] = found;
        (!b.is_nan()).then(|| [a.min(b), a.max(b)])
    }

    /// What an answer to a variable means, if the data says so.
    pub(crate) fn label(&self, variable: usize, answer: f64) -> Option<String> {
        let (data, variables, _) = self.rows.as_ref()?;
        data.variables[variables[variable]].label_of(&Value::Number(answer)).map(str::to_string)
    }

    pub fn is_weighted(&self) -> bool {
        self.weights.is_some()
    }

    /// Hands over the standardized answers of one part of the rows, a block at
    /// a time: all of the first variable, then all of the second, and so on.
    /// Missing ones are 0, which is the mean. Also says which rows they are,
    /// counted among those that are used.
    pub(crate) fn part(&self, part: usize, mut give: impl FnMut(&[f64], Range<usize>)) {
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
            give(&block, from..from + n);
        }
    }

    pub(crate) fn parts(&self) -> usize {
        if self.rows.is_some() { self.cases.div_ceil(PART) } else { 0 }
    }

    /// Adds up something over all rows, part by part in their order.
    pub(crate) fn sums(&self, columns: usize, one: impl Fn(&mut Moments, &[f64], Range<usize>) + Sync) -> Moments {
        let part = |part: usize| {
            let mut out = Moments::new(columns);
            self.part(part, |block, rows| one(&mut out, block, rows));
            out
        };
        let parts: Vec<Moments> = (0..self.parts()).into_par_iter().map(part).collect();
        let mut all = Moments::new(columns);
        parts.iter().for_each(|p| all.join(p));
        all
    }

    /// How the variables themselves go together.
    fn moments(&self) -> Moments {
        self.sums(self.means.len(), |out, block, rows| out.add(block, rows.len(), self.weights.as_ref().map(|w| &w[rows]), &mut [0.0; BLOCK]))
    }

    /// How constructs, their products and copulas go together, in all rows.
    pub(crate) fn second(&self, plan: &Plan, lines: &[Line]) -> Moments {
        if !plan.copulas.is_empty() {
            return whole_columns(plan, self.scores(lines), self.weights.as_deref());
        }
        self.sums(plan.nodes(), |out, block, rows| {
            let mut nodes = vec![0.0; plan.nodes() * BLOCK];
            fill(plan, lines, block, rows.len(), &mut nodes);
            out.add(&nodes, rows.len(), self.weights.as_ref().map(|w| &w[rows]), &mut [0.0; BLOCK]);
        })
    }

    /// The same for constructs and products, in some of the rows.
    pub(crate) fn second_of(&self, plan: &Plan, lines: &[Line], some: &(dyn Fn(usize) -> bool + Sync)) -> Moments {
        self.sums(plan.nodes(), |out, block, rows| {
            let (n, mut nodes) = (rows.len(), vec![0.0; plan.nodes() * BLOCK]);
            fill(plan, lines, block, n, &mut nodes);
            let counts: Vec<f64> = rows.map(|row| f64::from(u8::from(some(row)))).collect();
            out.add(&nodes, n, Some(&counts), &mut [0.0; BLOCK]);
        })
    }

    /// How the variables go together in each of some groups of rows.
    pub(crate) fn grouped(&self, groups: usize, of: &(dyn Fn(usize) -> usize + Sync)) -> Vec<Moments> {
        let k = self.means.len();
        let part = |part: usize| {
            let mut out: Vec<Moments> = (0..groups).map(|_| Moments::new(k)).collect();
            let (mut some, mut spare) = (vec![0.0; k * BLOCK], vec![0.0; BLOCK]);
            self.part(part, |block, rows| {
                let mut order: Vec<(usize, usize)> = rows.enumerate().map(|(i, row)| (of(row), i)).collect();
                order.sort_unstable();
                for same in order.chunk_by(|a, b| a.0 == b.0) {
                    for v in 0..k {
                        some[v * BLOCK..].iter_mut().zip(same).for_each(|(s, (_, i))| *s = block[v * BLOCK + i]);
                    }
                    out[same[0].0].add(&some, same.len(), None, &mut spare);
                }
            });
            out
        };
        let parts: Vec<Vec<Moments>> = (0..self.parts()).into_par_iter().map(part).collect();
        let mut all: Vec<Moments> = (0..groups).map(|_| Moments::new(k)).collect();
        parts.iter().for_each(|p| all.iter_mut().zip(p).for_each(|(a, p)| a.join(p)));
        all
    }

    /// The scores of constructs and their products in each row that is used.
    pub(crate) fn nodes(&self, plan: &Plan, lines: &[Line]) -> Vec<Vec<f64>> {
        with_products(plan, self.scores(lines))
    }

    /// The constructs' scores in each row that is used.
    pub(crate) fn scores(&self, lines: &[Line]) -> Vec<Vec<f64>> {
        let one = |part: usize| {
            let mut out = vec![Vec::with_capacity(PART); lines.len()];
            self.part(part, |block, rows| {
                for (line, out) in lines.iter().zip(&mut out) {
                    let from = out.len();
                    out.resize(from + rows.len(), 0.0);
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
            self.part(part, |block, rows| {
                if stopped.is_err() {
                    return;
                }
                let n = rows.len();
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
            self.part(part, |block, used| {
                let at = out.len();
                out.resize(at + columns * BLOCK, 0.0);
                let out = &mut out[at..];
                out.iter_mut().zip(block).for_each(|(o, v)| *o = *v as f32);
                if let Some((data, variables, rows)) = self.rows.as_ref().filter(|_| !holes.is_empty()) {
                    out[k * BLOCK..].iter_mut().zip(block).for_each(|(o, v)| *o = (*v * *v) as f32);
                    for (h, &v) in holes.iter().enumerate() {
                        let answers = data.answers(variables[v]);
                        let there = &mut out[(2 * k + h) * BLOCK..][..used.len()];
                        there.iter_mut().zip(used.clone()).for_each(|(o, row)| *o = if answers.number(rows.at(row)).is_nan() { 0.0 } else { 1.0 });
                    }
                }
            });
            out
        };
        let values: Vec<f32> = (0..self.parts()).into_par_iter().map(one).collect::<Vec<_>>().concat();
        let weights = self.weights.iter().flatten().map(|w| *w as f32).collect();
        Stored { rows: self.cases, k, columns, holes, values, weights }
    }
}

/// Adds the products of constructs to their scores.
fn with_products(plan: &Plan, mut scores: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
    for product in &plan.products {
        let mut out = scores[product.factors[0]].clone();
        for factor in &product.factors[1..] {
            out.iter_mut().zip(&scores[*factor]).for_each(|(o, x)| *o *= x);
        }
        scores.push(out);
    }
    scores
}

/// How all nodes go together if some of them, the copulas, depend on all rows
/// at once.
fn whole_columns(plan: &Plan, scores: Vec<Vec<f64>>, counts: Option<&[f64]>) -> Moments {
    let copulas = terms(plan, &scores, counts);
    let nodes: Vec<Vec<f64>> = with_products(plan, scores).into_iter().chain(copulas).collect();
    let (mut out, mut block, mut spare) = (Moments::new(nodes.len()), vec![0.0; nodes.len() * BLOCK], vec![0.0; BLOCK]);
    let rows = nodes[0].len();
    for from in (0..rows).step_by(BLOCK) {
        let n = (rows - from).min(BLOCK);
        block.chunks_mut(BLOCK).zip(&nodes).for_each(|(to, node)| to[..n].copy_from_slice(&node[from..from + n]));
        out.add(&block, n, counts.map(|c| &c[from..from + n]), &mut spare);
    }
    out
}

/// Mean, standard deviation, and how many answers there are.
fn spread(answers: &Answers, rows: &Rows, gaps: Gaps, weights: Option<&[f64]>) -> (f64, f64, usize) {
    let mut block = [0.0; BLOCK];
    // Each answer, and how much its row counts.
    let mut each = |give: &mut dyn FnMut(f64, f64)| {
        for from in (0..rows.len()).step_by(BLOCK) {
            let values = &mut block[..(rows.len() - from).min(BLOCK)];
            rows.copy(answers, from, values);
            values.iter().enumerate().filter(|(_, v)| !v.is_nan()).for_each(|(i, v)| give(*v, weights.map_or(1.0, |w| w[from + i])));
        }
    };
    let (mut sum, mut n, mut found) = (0.0, 0.0, 0usize);
    each(&mut |v, w| {
        sum += w * v;
        n += w;
        found += 1;
    });
    if found == 0 {
        return (f64::NAN, f64::NAN, 0);
    }
    let rough = sum / n;
    let (mut off, mut square) = (0.0, 0.0);
    each(&mut |v, w| {
        off += w * (v - rough);
        square += w * (v - rough) * (v - rough);
    });
    let rest = (square - off * off / n).max(0.0);
    // A mean in the place of a missing answer adds a row, but no spread.
    let over = if gaps == Gaps::Mean { rows.len() as f64 } else { n };
    // What is left of a variable that never changes is only noise.
    let varies = rest > 1e-12 * (square + n * rough * rough);
    (rough + off / n, if varies { (rest / (over - 1.0)).sqrt() } else { 0.0 }, found)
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
pub(crate) fn fill<T: Number>(plan: &Plan, lines: &[Line], block: &[T], n: usize, nodes: &mut [T]) {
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
#[derive(Clone)]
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

    /// Adds a single row, or takes it away with a `sign` of -1.
    pub fn row(&mut self, values: &[f64], sign: f64) {
        self.rows += sign;
        for (i, x) in values.iter().enumerate() {
            self.one[i] += sign * x;
            self.two.row_mut(i).iter_mut().zip(&values[..=i]).for_each(|(sum, y)| *sum += sign * x * y);
        }
    }

    /// What is left of these sums without others that are part of them.
    pub fn without(&self, other: &Self) -> Self {
        Self {
            rows: self.rows - other.rows,
            one: self.one.iter().zip(&other.one).map(|(a, b)| a - b).collect(),
            two: Mat::from_fn(self.two.rows, self.two.columns, |i, j| self.two[(i, j)] - other.two[(i, j)]),
        }
    }

    /// The sum of a column's squares.
    pub fn square(&self, column: usize) -> f64 {
        self.two[(column, column)]
    }

    pub fn join(&mut self, other: &Self) {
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

pub(crate) fn dot<T: Number>(a: &[T], b: &[T]) -> f64 {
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
    /// How much each row counts. Empty if all count the same.
    weights: Vec<f32>,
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
        for (at, (block, counts)) in self.values.chunks_exact(self.columns * BLOCK).zip(counts.chunks(BLOCK)).enumerate() {
            spare.iter_mut().zip(counts).for_each(|(s, c)| *s = f32::from(*c));
            if !self.weights.is_empty() {
                spare.iter_mut().zip(&self.weights[at * BLOCK..]).for_each(|(s, w)| *s *= w);
            }
            give(block, &spare[..counts.len()], counts.len());
        }
    }

    /// The scores of all rows, whether they were drawn or not.
    fn scores(&self, lines: &[Line]) -> Vec<Vec<f64>> {
        let one = |line: &Line| {
            let mut out = vec![0.0; self.rows];
            for (out, block) in out.chunks_mut(BLOCK).zip(self.values.chunks_exact(self.columns * BLOCK)) {
                out.fill(line.shift);
                for (variable, weight) in &line.parts {
                    out.iter_mut().zip(&block[variable * BLOCK..]).for_each(|(o, x)| *o += weight * f64::from(*x));
                }
            }
            out
        };
        lines.iter().map(one).collect()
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

    /// How the variables' covariances (and means) vary from row to row,
    /// together, in a sample that has each row this often.
    pub fn varies(&self, counts: &[u8], means: bool, units: &[f64]) -> Mat {
        let (p, mut spare) = (self.k, vec![0.0; BLOCK]);
        // Around the means of this sample.
        let (mut centre, mut n) = (vec![0.0; p], 0.0);
        self.each(counts, &mut spare, |block, counts, _| {
            n += total(counts);
            centre.iter_mut().enumerate().for_each(|(v, c)| *c += dot(&block[v * BLOCK..][..counts.len()], counts));
        });
        centre.iter_mut().for_each(|c| *c /= n);
        let first = if means { p } else { 0 };
        let size = first + p * (p + 1) / 2;
        let (mut all, mut weighed) = (vec![0.0f64; size * BLOCK], vec![0.0f64; BLOCK]);
        let (mut sums, mut two) = (vec![0.0; size], Mat::zeros(size, size));
        self.each(counts, &mut spare, |block, counts, rows| {
            let mut own = vec![0.0f64; p * BLOCK];
            for v in 0..p {
                own[v * BLOCK..].iter_mut().zip(&block[v * BLOCK..][..rows]).for_each(|(o, x)| *o = (f64::from(*x) - centre[v]) * units[v]);
            }
            all[..first * BLOCK].copy_from_slice(&own[..first * BLOCK]);
            let mut at = first;
            for i in 0..p {
                for j in 0..=i {
                    let (x, y) = (&own[i * BLOCK..][..rows], &own[j * BLOCK..][..rows]);
                    all[at * BLOCK..].iter_mut().zip(x).zip(y).for_each(|((o, x), y)| *o = x * y);
                    at += 1;
                }
            }
            for i in 0..size {
                weighed.iter_mut().zip(&all[i * BLOCK..][..rows]).zip(counts).for_each(|((w, x), c)| *w = x * f64::from(*c));
                sums[i] += total(&weighed[..rows]);
                two.row_mut(i)[..=i].iter_mut().enumerate().for_each(|(j, sum)| *sum += dot(&weighed[..rows], &all[j * BLOCK..][..rows]));
            }
        });
        Mat::from_fn(size, size, |i, j| two[(i.max(j), i.min(j))] / n - sums[i] / n * (sums[j] / n))
    }

    /// How constructs, their products and copulas go together in such a sample.
    pub fn second(&self, counts: &[u8], plan: &Plan, lines: &[Line], spare: &mut Spare) -> Moments {
        if !plan.copulas.is_empty() {
            let weight = |row: usize| self.weights.get(row).map_or(1.0, |w| f64::from(*w));
            let counts: Vec<f64> = counts.iter().enumerate().map(|(row, c)| f64::from(*c) * weight(row)).collect();
            return whole_columns(plan, self.scores(lines), Some(&counts));
        }
        let mut out = Moments::new(plan.nodes());
        let Spare { counts: numbers, block: extra, nodes, .. } = spare;
        self.each(counts, numbers, |block, counts, n| {
            fill(plan, lines, block, n, nodes);
            out.add(nodes, n, Some(counts), extra);
        });
        out
    }
}
