//! The answers that a method works with when it isn't about a model: those to
//! some variables, in all rows that have every one of them.

use std::ops::Range;
use std::sync::Arc;

use mimamsa_data::{Answers, Data, Progress, Rows, Value};
use rayon::prelude::*;

use crate::matrix::{Cholesky, Mat};

/// How many rows one thread takes at a time. Sums are added up part by part
/// in the same order, so that results don't depend on the number of threads.
const PART: usize = 1 << 15;
/// How many rows are worked on together, so that they fit in fast memory.
const BLOCK: usize = 512;

pub struct Table {
    pub names: Vec<String>,
    /// The answers to each variable that was asked for as numbers.
    pub numbers: Vec<Vec<f64>>,
    /// Those to each that was asked for as categories.
    pub factors: Vec<Factor>,
    /// Which rows they are from.
    pub used: Rows,
    /// How many rows were left out, because something is missing in them.
    pub left_out: usize,
}

/// A variable whose values are groups of rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Factor {
    pub name: String,
    /// What its values are, from the lowest to the highest or from A to Z.
    pub values: Vec<Value>,
    /// What they are called: what they stand for, if that is known.
    pub levels: Vec<String>,
    /// For each row which of them it has.
    pub of: Vec<u32>,
}

impl Table {
    /// Reads variables with these names as numbers, and others as categories.
    pub fn read(data: &Data, rows: &Rows, numbers: &[String], factors: &[String], progress: &Progress) -> Result<Self, String> {
        let places = |names: &[String]| names.iter().map(|name| data.find(name)).collect::<Result<Vec<_>, _>>();
        let (number_places, factor_places) = (places(numbers)?, places(factors)?);
        if let Some(v) = number_places.iter().find(|v| data.columns[**v].is_text()) {
            return Err(format!("{} holds text, and numbers are needed here. Recode it, or choose another variable.", data.variables[*v].name));
        }
        let answers: Vec<Answers> = number_places.iter().chain(&factor_places).map(|v| data.answers(*v)).collect();
        let whole = |place: &usize| {
            let row = rows.at(*place);
            !answers.iter().any(|a| a.is_missing(row))
        };
        let mut used = rows.clone();
        if !(0..rows.len()).into_par_iter().all(|place| whole(&place)) {
            used = Rows::These(Arc::new((0..rows.len()).into_par_iter().filter(whole).map(|place| rows.at(place) as u32).collect()));
        }
        progress.check()?;
        if used.is_empty() {
            return Err("No row has an answer to all of these variables.".into());
        }
        let n = used.len();
        let values = |answers: &Answers| {
            let mut all = vec![0.0; n];
            all.par_chunks_mut(PART).enumerate().for_each(|(part, into)| used.copy(answers, part * PART, into));
            all
        };
        let numbers_of: Vec<Vec<f64>> = answers[..numbers.len()].iter().map(values).collect();
        progress.check()?;
        let factors_of = factor_places.iter().zip(&answers[numbers.len()..]).map(|(v, a)| Factor::read(data, *v, a, &used)).collect::<Result<_, _>>()?;
        Ok(Self { names: numbers.to_vec(), numbers: numbers_of, factors: factors_of, left_out: rows.len() - n, used })
    }

    pub fn rows(&self) -> usize {
        self.used.len()
    }

    /// The row of the data at this place, counted from 1 as people do.
    pub fn row(&self, place: usize) -> usize {
        self.used.at(place) + 1
    }
}

impl Factor {
    fn read(data: &Data, variable: usize, answers: &Answers, used: &Rows) -> Result<Self, String> {
        let known = &data.variables[variable];
        let n = used.len();
        let (values, of): (Vec<Value>, Vec<u32>) = if data.columns[variable].is_text() {
            let words: Vec<i32> = (0..n).into_par_iter().map(|place| answers.word(used.at(place))).collect();
            let mut at = vec![u32::MAX; words.iter().max().map_or(0, |w| *w as usize + 1)];
            let mut first: Vec<(Value, i32)> = Vec::new();
            for (place, word) in words.iter().enumerate() {
                if at[*word as usize] == u32::MAX {
                    at[*word as usize] = 0;
                    first.push((answers.value(used.at(place)).unwrap_or(Value::Text(String::new())), *word));
                }
            }
            first.sort_by_cached_key(|(value, _)| value.exact());
            first.iter().enumerate().for_each(|(i, (_, word))| at[*word as usize] = i as u32);
            (first.into_iter().map(|(value, _)| value).collect(), words.into_iter().map(|w| at[w as usize]).collect())
        } else {
            let all: Vec<f64> = (0..n).into_par_iter().map(|place| answers.number(used.at(place))).collect();
            let mut different = all.clone();
            different.par_sort_unstable_by(f64::total_cmp);
            different.dedup();
            let of = all.into_par_iter().map(|v| different.partition_point(|d| *d < v) as u32).collect();
            (different.into_iter().map(Value::Number).collect(), of)
        };
        let levels = values.iter().map(|v| known.label_of(v).map_or_else(|| v.exact(), str::to_string)).collect();
        Ok(Self { name: known.name.clone(), values, levels, of })
    }

    /// Complains if it has fewer groups than these, or more.
    pub fn with(&self, least: usize, most: usize) -> Result<(), String> {
        let n = self.levels.len();
        if n < least {
            return Err(format!("{} has the same value in all rows that can be used. It needs at least {least} different ones.", self.name));
        }
        if n > most {
            return Err(format!("{} has {} different values, which is too many for groups. At most {most} are possible here.", self.name, mimamsa_data::grouped(n)));
        }
        Ok(())
    }

    /// How many rows each level has.
    pub fn counts(&self) -> Vec<usize> {
        let mut all = vec![0; self.levels.len()];
        self.of.iter().for_each(|l| all[*l as usize] += 1);
        all
    }
}

/// Adds something up over all rows.
pub(crate) fn sums(rows: usize, width: usize, one: impl Fn(Range<usize>, &mut [f64]) + Sync) -> Vec<f64> {
    let part = |part: usize| {
        let mut out = vec![0.0; width];
        one(part * PART..((part + 1) * PART).min(rows), &mut out);
        out
    };
    let parts: Vec<Vec<f64>> = (0..rows.div_ceil(PART)).into_par_iter().map(part).collect();
    let mut all = vec![0.0; width];
    parts.iter().for_each(|p| all.iter_mut().zip(p).for_each(|(a, p)| *a += p));
    all
}

/// The sum of the products. Eight sums at once keep the processor busy.
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (mut sums, n) = ([0.0; 8], a.len().min(b.len()));
    let whole = n - n % 8;
    for (a, b) in a[..whole].as_chunks::<8>().0.iter().zip(b[..whole].as_chunks::<8>().0) {
        for i in 0..8 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum::<f64>() + a[whole..n].iter().zip(&b[whole..n]).map(|(a, b)| a * b).sum::<f64>()
}

pub(crate) fn mean(values: &[f64]) -> f64 {
    sums(values.len(), 1, |rows, out| out[0] = values[rows].iter().sum())[0] / values.len() as f64
}

/// How columns of numbers go together: the sums of their products, about
/// their means or about zero.
#[derive(Clone, Debug)]
pub(crate) struct Cross {
    pub rows: f64,
    /// What was taken away from each column: its mean, or nothing.
    pub centres: Vec<f64>,
    pub products: Mat,
}

/// The best prediction of one column from others.
#[derive(Clone, Debug)]
pub(crate) struct Solved {
    pub b: Vec<f64>,
    /// The inverse of the products of those that predict.
    pub inverse: Mat,
    /// The sum of the squares that is left.
    pub left: f64,
}

impl Cross {
    pub fn new(columns: &[&[f64]], centred: bool) -> Self {
        let n = columns.first().map_or(0, |c| c.len());
        let centres: Vec<f64> = columns.iter().map(|c| if centred { mean(c) } else { 0.0 }).collect();
        let k = columns.len();
        let all = sums(n, k * k, |rows, out| {
            let mut block = vec![0.0; k * BLOCK];
            for from in rows.clone().step_by(BLOCK) {
                let m = (rows.end - from).min(BLOCK);
                for (i, (column, centre)) in columns.iter().zip(&centres).enumerate() {
                    block[i * BLOCK..].iter_mut().zip(&column[from..from + m]).for_each(|(b, v)| *b = v - centre);
                }
                for i in 0..k {
                    for j in 0..=i {
                        out[i * k + j] += dot(&block[i * BLOCK..][..m], &block[j * BLOCK..][..m]);
                    }
                }
            }
        });
        Self { rows: n as f64, centres, products: Mat::from_fn(k, k, |i, j| all[i.max(j) * k + i.min(j)]) }
    }

    /// The same where each row counts this often. About the means of those
    /// rows, if the columns themselves are about theirs.
    pub fn counted(columns: &[&[f64]], counts: &[u8], centred: bool) -> Option<Self> {
        let k = columns.len();
        let (mut block, mut weighed) = (vec![0.0; k * BLOCK], vec![0.0; BLOCK]);
        let (mut products, mut totals, mut n) = (vec![0.0; k * k], vec![0.0; k], 0.0);
        for from in (0..counts.len()).step_by(BLOCK) {
            let m = (counts.len() - from).min(BLOCK);
            let often = &counts[from..from + m];
            n += often.iter().map(|c| f64::from(*c)).sum::<f64>();
            for (i, column) in columns.iter().enumerate() {
                block[i * BLOCK..][..m].copy_from_slice(&column[from..from + m]);
            }
            for i in 0..k {
                weighed.iter_mut().zip(&block[i * BLOCK..][..m]).zip(often).for_each(|((w, v), c)| *w = v * f64::from(*c));
                totals[i] += weighed[..m].iter().sum::<f64>();
                for j in 0..=i {
                    products[i * k + j] += dot(&weighed[..m], &block[j * BLOCK..][..m]);
                }
            }
        }
        if n < 2.0 {
            return None;
        }
        let centres: Vec<f64> = totals.iter().map(|t| if centred { t / n } else { 0.0 }).collect();
        let products = Mat::from_fn(k, k, |i, j| products[i.max(j) * k + i.min(j)] - n * centres[i] * centres[j]);
        Some(Self { rows: n, centres, products })
    }

    /// Predicts one column from others. `None` if some of these are made up of others.
    pub fn solve(&self, on: &[usize], y: usize) -> Option<Solved> {
        let spread: Vec<f64> = on.iter().map(|i| self.products[(*i, *i)].sqrt()).collect();
        if spread.iter().any(|s| !(*s > 0.0)) {
            return None;
        }
        let k = on.len();
        let own = self.products[(y, y)];
        if k == 0 {
            return Some(Solved { b: Vec::new(), inverse: Mat::zeros(0, 0), left: own });
        }
        let halves = Cholesky::new(&Mat::from_fn(k, k, |i, j| self.products[(on[i], on[j])] / (spread[i] * spread[j])))?;
        let with: Vec<f64> = (0..k).map(|i| self.products[(on[i], y)] / spread[i]).collect();
        let b = halves.solve(&with);
        let left = (own - dot(&b, &with)).max(0.0);
        let inverse = halves.inverse();
        Some(Solved { b: b.iter().zip(&spread).map(|(b, s)| b / s).collect(), inverse: Mat::from_fn(k, k, |i, j| inverse[(i, j)] / (spread[i] * spread[j])), left })
    }

    /// The first of these columns that doesn't vary or is made up of those before it.
    pub fn too_much(&self, on: &[usize]) -> Option<usize> {
        (0..on.len()).find(|last| self.solve(&on[..=*last], on[0]).is_none())
    }
}

/// Columns of numbers that explain something: variables as they are, and for
/// each value of a category but the first one a column of ones and zeros.
#[derive(Clone, Debug, Default)]
pub(crate) struct Design {
    pub names: Vec<String>,
    pub columns: Vec<Vec<f64>>,
}

/// Groups that have more values than this can't become columns.
pub(crate) const LEVELS: usize = 50;

impl Design {
    pub fn new(names: &[String], numbers: &[Vec<f64>], factors: &[Factor]) -> Result<Self, String> {
        let mut design = Self { names: names.to_vec(), columns: numbers.to_vec() };
        for factor in factors {
            factor.with(2, LEVELS)?;
            for (at, level) in factor.levels.iter().enumerate().skip(1) {
                design.names.push(format!("{}: {level}", factor.name));
                design.columns.push(factor.of.iter().map(|l| f64::from(u8::from(*l as usize == at))).collect());
            }
        }
        Ok(design)
    }

    pub fn slices(&self) -> Vec<&[f64]> {
        self.columns.iter().map(Vec::as_slice).collect()
    }

    /// Complains about a column that says nothing new. `first` is where these
    /// columns begin among those of `cross`.
    pub fn check(&self, cross: &Cross, first: usize) -> Result<(), String> {
        let on: Vec<usize> = (first..first + self.names.len()).collect();
        match cross.too_much(&on) {
            None => Ok(()),
            Some(at) if !(cross.products[(on[at], on[at])] > 0.0) => Err(format!("{} has the same value in all rows that can be used, so it can't explain anything. Take it out.", self.names[at])),
            Some(at) => Err(format!("{} can be worked out from the variables before it, so its own effect can't be told. Take it out.", self.names[at])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_predicted_from_others() {
        let x: Vec<f64> = (0..1000).map(|i| f64::from(i % 17)).collect();
        let z: Vec<f64> = (0..1000).map(|i| f64::from(i * i % 23)).collect();
        let y: Vec<f64> = x.iter().zip(&z).map(|(x, z)| 3.0 + 2.0 * x - 0.5 * z).collect();
        let cross = Cross::new(&[&x, &z, &y], true);
        let found = cross.solve(&[0, 1], 2).unwrap();
        assert!((found.b[0] - 2.0).abs() < 1e-12 && (found.b[1] + 0.5).abs() < 1e-12 && found.left < 1e-6);
        let twice: Vec<f64> = x.iter().map(|x| 2.0 * x + 1.0).collect();
        let cross = Cross::new(&[&x, &z, &twice, &y], true);
        assert!(cross.solve(&[0, 1, 2], 3).is_none());
        assert_eq!(cross.too_much(&[0, 1, 2]), Some(2));
        // Each row once is the same as all rows.
        let (once, whole) = (Cross::counted(&[&x, &y], &[1; 1000], true).unwrap(), Cross::new(&[&x, &y], true));
        assert!((once.products[(0, 1)] - whole.products[(0, 1)]).abs() < 1e-6 && once.rows == whole.rows);
    }
}
