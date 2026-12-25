//! Correlations and covariances.

use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::data::{Answers, Data, Rows};
use crate::progress::Progress;

/// What to do where answers are missing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Gaps {
    /// For each pair of variables, use all rows that have both answers.
    #[default]
    Pairwise,
    /// Use only the rows in which none of the variables is missing.
    Casewise,
    /// Put the variable's mean in the place of a missing answer.
    Mean,
}

impl Gaps {
    pub const ALL: [Self; 3] = [Self::Pairwise, Self::Casewise, Self::Mean];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pairwise => "Pairwise deletion",
            Self::Casewise => "Casewise deletion",
            Self::Mean => "Mean replacement",
        }
    }
}

/// How variables go together. Each list has one entry for each variable.
#[derive(Clone, Debug, PartialEq)]
pub struct Relations {
    /// NaN where it can't be computed, such as for a variable that never changes.
    pub values: Vec<Vec<f64>>,
    /// How many rows were used. For pairwise deletion, the fewest for any pair.
    pub cases: usize,
}

/// How many rows are worked on together. Their numbers fit in the fast memory
/// that each thread has for itself.
const BLOCK: usize = 1024;
/// How many rows one thread takes at a time. Sums are added up part by part in
/// the same order, so that the result doesn't depend on the number of threads.
const PART: usize = 1 << 16;

/// The sum of the products. Eight sums at once keep the processor busy.
fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut sums = [0.0; 8];
    let (a, b) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (a, b) in a.0.iter().zip(b.0) {
        for i in 0..8 {
            sums[i] += a[i] * b[i];
        }
    }
    let rest: f64 = a.1.iter().zip(b.1).map(|(a, b)| a * b).sum();
    sums.iter().sum::<f64>() + rest
}

/// Sums over some of the rows, for `k` variables. Entry `i * k + j` of a table
/// is for the variables `i` and `j`.
struct Sums {
    rows: f64,
    /// Of each variable, over the rows that have it.
    one: Vec<f64>,
    square: Vec<f64>,
    product: Vec<f64>,
    /// The rows that have both, and over those the first variable and its
    /// square. Only for pairs in which something is missing.
    both: Vec<f64>,
    one_of: Vec<f64>,
    square_of: Vec<f64>,
}

impl Sums {
    fn new(k: usize, pairs: bool) -> Self {
        let table = if pairs { k * k } else { 0 };
        Self { rows: 0.0, one: vec![0.0; k], square: vec![0.0; k], product: vec![0.0; k * k], both: vec![0.0; table], one_of: vec![0.0; table], square_of: vec![0.0; table] }
    }

    fn add(&mut self, other: &Self) {
        self.rows += other.rows;
        for (mine, theirs) in [
            (&mut self.one, &other.one),
            (&mut self.square, &other.square),
            (&mut self.product, &other.product),
            (&mut self.both, &other.both),
            (&mut self.one_of, &other.one_of),
            (&mut self.square_of, &other.square_of),
        ] {
            mine.iter_mut().zip(theirs).for_each(|(a, b)| *a += b);
        }
    }
}

struct Work<'a> {
    answers: Vec<Answers<'a>>,
    rows: &'a Rows,
    gaps: Gaps,
    /// About the mean of each variable. Subtracting it first keeps more digits.
    centre: Vec<f64>,
    /// Whether anything is missing.
    holes: Vec<bool>,
}

impl Work<'_> {
    fn sums(&self, part: usize) -> Sums {
        let k = self.answers.len();
        let pairs = self.gaps == Gaps::Pairwise && self.holes.contains(&true);
        let mut sums = Sums::new(k, pairs);
        let end = self.rows.len().min((part + 1) * PART);
        let (mut x, mut there, mut squares) = (vec![0.0; k * BLOCK], vec![1.0; k * BLOCK], vec![0.0; if pairs { k * BLOCK } else { 0 }]);
        let mut complete = [1.0; BLOCK];
        for from in (part * PART..end).step_by(BLOCK) {
            let n = (end - from).min(BLOCK);
            complete.fill(1.0);
            for (i, answers) in self.answers.iter().enumerate() {
                let x = &mut x[i * BLOCK..][..n];
                self.rows.copy(answers, from, x);
                if !self.holes[i] {
                    x.iter_mut().for_each(|v| *v -= self.centre[i]);
                    continue;
                }
                let there = &mut there[i * BLOCK..][..n];
                for ((v, there), complete) in x.iter_mut().zip(there).zip(&mut complete) {
                    let gone = v.is_nan();
                    *v = if gone { 0.0 } else { *v - self.centre[i] };
                    *there = if gone { 0.0 } else { 1.0 };
                    *complete *= *there;
                }
            }
            let complete = &complete[..n];
            if self.gaps == Gaps::Casewise {
                for x in x.as_chunks_mut::<BLOCK>().0 {
                    x.iter_mut().zip(complete).for_each(|(v, c)| *v *= c);
                }
                sums.rows += complete.iter().sum::<f64>();
            } else {
                sums.rows += n as f64;
            }
            if pairs {
                squares.iter_mut().zip(&x).for_each(|(s, v)| *s = v * v);
            }
            for i in 0..k {
                let a = &x[i * BLOCK..][..n];
                sums.one[i] += a.iter().sum::<f64>();
                sums.square[i] += dot(a, a);
                for j in 0..i {
                    sums.product[i * k + j] += dot(a, &x[j * BLOCK..][..n]);
                }
                if pairs {
                    for j in (0..k).filter(|&j| self.holes[j]) {
                        let mask = &there[j * BLOCK..][..n];
                        sums.both[i * k + j] += dot(&there[i * BLOCK..][..n], mask);
                        sums.one_of[i * k + j] += dot(a, mask);
                        sums.square_of[i * k + j] += dot(&squares[i * BLOCK..][..n], mask);
                    }
                }
            }
        }
        sums
    }
}

/// How these variables, which hold numbers, go together in these rows.
pub fn relations(data: &Data, variables: &[usize], rows: &Rows, gaps: Gaps, covariances: bool, progress: &Progress) -> Result<Relations, String> {
    let k = variables.len();
    let answers: Vec<Answers> = variables.iter().map(|&v| data.answers(v)).collect();
    let parts: Vec<usize> = (0..rows.len().div_ceil(PART)).collect();
    // One round for the means, one for the rest.
    progress.begin(parts.len() as u64 + 1);
    let centre: Vec<(f64, usize)> = answers
        .par_iter()
        .map(|answers| {
            let (mut sum, mut found) = (0.0, 0usize);
            let mut values = [0.0; BLOCK];
            for from in (0..rows.len()).step_by(BLOCK) {
                let values = &mut values[..(rows.len() - from).min(BLOCK)];
                rows.copy(answers, from, values);
                for v in values.iter().filter(|v| !v.is_nan()) {
                    sum += v;
                    found += 1;
                }
            }
            (if found > 0 { sum / found as f64 } else { 0.0 }, found)
        })
        .collect();
    progress.add(1);
    let holes = centre.iter().map(|(_, found)| *found < rows.len()).collect();
    let work = Work { answers, rows, gaps, centre: centre.iter().map(|(mean, _)| *mean).collect(), holes };
    let mut sums = Sums::new(k, gaps == Gaps::Pairwise && work.holes.contains(&true));
    for some in parts.chunks(rayon::current_num_threads() * 2) {
        progress.check()?;
        let done: Vec<Sums> = some.par_iter().map(|&part| work.sums(part)).collect();
        done.iter().for_each(|part| sums.add(part));
        progress.add(some.len() as u64);
    }
    // Mean replacement leaves the mean itself, and so the variance, a tiny bit
    // off from the centre. The sums correct that as well.
    let pairs = !sums.both.is_empty();
    let (mut cases, mut values) = (sums.rows, vec![vec![f64::NAN; k]; k]);
    for (i, j) in (0..k).flat_map(|i| (0..=i).map(move |j| (i, j))) {
        // Over the rows that have both: how many, and the sums of each.
        let of = |a: usize, b: usize| if pairs && work.holes[b] { (sums.one_of[a * k + b], sums.square_of[a * k + b]) } else { (sums.one[a], sums.square[a]) };
        let n = match (pairs && work.holes[i], pairs && work.holes[j]) {
            (_, true) => sums.both[i * k + j],
            (true, false) => sums.both[j * k + i],
            (false, false) => sums.rows,
        };
        cases = cases.min(n);
        if n < 2.0 {
            continue;
        }
        let ((a, aa), (b, bb)) = (of(i, j), of(j, i));
        let ab = if i == j { aa } else { sums.product[i * k + j] };
        let spread = |sum: f64, square: f64| square - sum * sum / n;
        let together = ab - a * b / n;
        let value = if covariances {
            together / (n - 1.0)
        } else {
            let (x, y) = (spread(a, aa), spread(b, bb));
            // What is left of a variable that never changes is only noise.
            let changes = |spread: f64, square: f64| spread > 1e-12 * square.max(f64::MIN_POSITIVE);
            if !changes(x, aa) || !changes(y, bb) {
                f64::NAN
            } else if i == j {
                1.0
            } else {
                (together / (x.sqrt() * y.sqrt())).clamp(-1.0, 1.0)
            }
        };
        (values[i][j], values[j][i]) = (value, value);
    }
    Ok(Relations { values, cases: cases as usize })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{data, numbers};

    const NO: f64 = f64::NAN;

    /// The same by the textbook, one pair at a time.
    fn simply(x: &[f64], y: &[f64], covariance: bool) -> f64 {
        let pairs: Vec<(f64, f64)> = x.iter().zip(y).filter(|(a, b)| !a.is_nan() && !b.is_nan()).map(|(a, b)| (*a, *b)).collect();
        let n = pairs.len() as f64;
        let (mx, my) = (pairs.iter().map(|p| p.0).sum::<f64>() / n, pairs.iter().map(|p| p.1).sum::<f64>() / n);
        let sum = |f: &dyn Fn(f64, f64) -> f64| pairs.iter().map(|(a, b)| f(a - mx, b - my)).sum::<f64>();
        let xy = sum(&|a, b| a * b);
        if covariance { xy / (n - 1.0) } else { xy / (sum(&|a, _| a * a) * sum(&|_, b| b * b)).sqrt() }
    }

    fn columns(rows: usize, gaps: bool) -> Vec<Vec<f64>> {
        let mut dice = 7u64;
        let mut next = move || {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut columns = vec![Vec::new(); 5];
        for _ in 0..rows {
            let common = next();
            for (i, column) in columns.iter_mut().enumerate() {
                let value = 1000.0 * i as f64 + common * i as f64 + next();
                column.push(if gaps && i != 2 && next() < 0.05 * i as f64 { NO } else { value });
            }
        }
        columns
    }

    fn compute(columns: &[Vec<f64>], gaps: Gaps, covariances: bool) -> Relations {
        let names = ["a", "b", "c", "d", "e"];
        let data = data(columns.iter().zip(names).map(|(c, n)| numbers(n, c)).collect());
        relations(&data, &(0..columns.len()).collect::<Vec<_>>(), &Rows::All(data.rows), gaps, covariances, &Progress::default()).unwrap()
    }

    fn agree(found: &Relations, columns: &[Vec<f64>], covariances: bool) {
        for i in 0..columns.len() {
            for j in 0..columns.len() {
                let expected = simply(&columns[i], &columns[j], covariances);
                assert!((found.values[i][j] - expected).abs() < 1e-10, "{i} {j}: {} and not {expected}", found.values[i][j]);
            }
        }
    }

    #[test]
    fn it_agrees_with_the_textbook() {
        // More than one part, and not a whole number of blocks.
        let rows = PART + 1500;
        for covariances in [false, true] {
            let full = columns(rows, false);
            for gaps in Gaps::ALL {
                let found = compute(&full, gaps, covariances);
                assert_eq!(found.cases, rows);
                agree(&found, &full, covariances);
            }
            let holed = columns(rows, true);
            agree(&compute(&holed, Gaps::Pairwise, covariances), &holed, covariances);

            let whole: Vec<usize> = (0..rows).filter(|&r| holed.iter().all(|c| !c[r].is_nan())).collect();
            let kept: Vec<Vec<f64>> = holed.iter().map(|c| whole.iter().map(|&r| c[r]).collect()).collect();
            let found = compute(&holed, Gaps::Casewise, covariances);
            assert_eq!(found.cases, whole.len());
            agree(&found, &kept, covariances);

            let filled: Vec<Vec<f64>> = holed
                .iter()
                .map(|c| {
                    let there: Vec<f64> = c.iter().copied().filter(|v| !v.is_nan()).collect();
                    let mean = there.iter().sum::<f64>() / there.len() as f64;
                    c.iter().map(|v| if v.is_nan() { mean } else { *v }).collect()
                })
                .collect();
            let found = compute(&holed, Gaps::Mean, covariances);
            assert_eq!(found.cases, rows);
            agree(&found, &filled, covariances);
        }
    }

    #[test]
    fn some_pairs_have_no_correlation() {
        let found = compute(&[vec![1.0, 2.0, 3.0, 4.0], vec![0.1, 0.1, 0.1, 0.1], vec![NO, NO, NO, 1.0], vec![2.0, 4.0, 6.0, 8.0]], Gaps::Pairwise, false);
        assert_eq!(found.cases, 1);
        assert!(found.values[0][1].is_nan() && found.values[1][1].is_nan() && found.values[0][2].is_nan() && found.values[2][2].is_nan());
        assert!((found.values[0][3] - 1.0).abs() < 1e-12 && found.values[0][0] == 1.0);
        let stopped = Progress::default();
        stopped.stop();
        assert!(relations(&data(vec![numbers("a", &[1.0, 2.0])]), &[0], &Rows::All(2), Gaps::Mean, false, &stopped).is_err());
    }
}
