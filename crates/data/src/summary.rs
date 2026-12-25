//! Describes the answers to a variable: their mean, their spread, and whether
//! they look normally distributed.

use rayon::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use crate::column::Column;
use crate::data::{Answers, Data, Rows};
use crate::progress::Progress;
use crate::variable::Value;

/// What the answers to one variable are like. For text, only the counts are known.
#[derive(Clone, Debug, Default, PartialEq, Serialize, JsonSchema)]
pub struct Summary {
    /// How many rows have an answer.
    pub answers: usize,
    /// How many rows have none.
    pub missing: usize,
    /// How many different answers there are.
    pub different: usize,
    pub mean: Option<f64>,
    pub median: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// The standard deviation.
    pub deviation: Option<f64>,
    /// The excess kurtosis: 0 for a normal distribution, more if there are more answers far from the mean.
    pub kurtosis: Option<f64>,
    /// Above 0 if the longer tail is on the high side, below 0 if it is on the low side.
    pub skewness: Option<f64>,
    /// The p value of the Cramér–von Mises test. Below 0.05, the answers are not normally distributed.
    pub normality: Option<f64>,
    /// A value so far from all others that it may stand for a missing answer, such as -99.
    pub suspicious: Option<f64>,
}

/// The answers in ascending order, equal ones together.
enum Runs {
    Counted(Vec<(f64, u64)>),
    Sorted(Vec<f64>),
}

impl Runs {
    fn new(answers: &Answers, rows: &Rows) -> Self {
        match (answers.column, rows) {
            // With few possible values, counting is quicker than sorting.
            (Column::I8(_) | Column::I16(_), _) => {
                const LOW: i32 = i16::MIN as i32;
                let count = |part: usize| {
                    let mut counts = vec![0u64; 1 << 16];
                    each_part(answers, rows, part, |values| {
                        for v in values.iter().filter(|v| !v.is_nan()) {
                            counts[(*v as i32 - LOW) as usize] += 1;
                        }
                    });
                    counts
                };
                let add = |mut a: Vec<u64>, b: Vec<u64>| {
                    a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                    a
                };
                let counts = (0..parts(rows)).into_par_iter().map(count).reduce(|| vec![0; 1 << 16], add);
                Self::Counted((LOW..).zip(counts).filter(|(_, n)| *n > 0).map(|(v, n)| (f64::from(v), n)).collect())
            }
            _ => {
                let part = |part: usize| {
                    let mut found = Vec::with_capacity(PART);
                    each_part(answers, rows, part, |values| found.extend(values.iter().filter(|v| !v.is_nan()).map(|v| v + 0.0)));
                    found
                };
                let mut all = (0..parts(rows)).into_par_iter().map(part).collect::<Vec<_>>().concat();
                all.par_sort_unstable_by(f64::total_cmp);
                Self::Sorted(all)
            }
        }
    }

    /// Hands over each different answer and how often it was given.
    fn each(&self, mut give: impl FnMut(f64, u64)) {
        match self {
            Self::Counted(runs) => runs.iter().for_each(|&(value, count)| give(value, count)),
            Self::Sorted(values) => values.chunk_by(|a, b| a == b).for_each(|run| give(run[0], run.len() as u64)),
        }
    }
}

/// How many rows one thread takes at a time.
const PART: usize = 1 << 16;

fn parts(rows: &Rows) -> usize {
    rows.len().div_ceil(PART)
}

/// Hands over the numbers of one part of the rows, a few at a time.
fn each_part(answers: &Answers, rows: &Rows, part: usize, mut give: impl FnMut(&[f64])) {
    let mut values = [0.0; 1024];
    let end = rows.len().min((part + 1) * PART);
    for from in (part * PART..end).step_by(values.len()) {
        let values = &mut values[..(end - from).min(1024)];
        rows.copy(answers, from, values);
        give(values);
    }
}

/// Describes one variable.
pub fn describe(data: &Data, variable: usize, rows: &Rows) -> Summary {
    let answers = data.answers(variable);
    if let Column::Text(_, words) = answers.column {
        let mut seen = vec![false; arrow_array::Array::len(words)];
        let mut missing = 0;
        for place in 0..rows.len() {
            match usize::try_from(answers.word(rows.at(place))) {
                Ok(word) => seen[word] = true,
                Err(_) => missing += 1,
            }
        }
        return Summary { answers: rows.len() - missing, missing, different: seen.iter().filter(|s| **s).count(), ..Summary::default() };
    }
    let runs = Runs::new(&answers, rows);
    let mut s = numbers(&runs);
    s.missing = rows.len() - s.answers;
    s
}

fn numbers(runs: &Runs) -> Summary {
    let (mut n, mut sum, mut different, mut min, mut max) = (0u64, 0.0, 0, f64::NAN, f64::NAN);
    // The highest but one and the lowest but one, to see how far the ends are from the rest.
    let (mut second, mut last) = (f64::NAN, f64::NAN);
    runs.each(|v, count| {
        match different {
            0 => min = v,
            1 => second = v,
            _ => {}
        }
        (last, max) = (max, v);
        different += 1;
        n += count;
        sum += v * count as f64;
    });
    if n == 0 {
        return Summary::default();
    }
    let all = n as f64;
    let rough = sum / all;
    let (mut rest, mut before, mut middle) = (0.0, 0u64, [f64::NAN; 2]);
    let halves = [(n - 1) / 2, n / 2];
    runs.each(|v, count| {
        rest += (v - rough) * count as f64;
        for (half, middle) in halves.iter().zip(&mut middle) {
            if (before..before + count).contains(half) {
                *middle = v;
            }
        }
        before += count;
    });
    let mean = rough + rest / all;
    let (mut two, mut three, mut four) = (0.0, 0.0, 0.0);
    runs.each(|v, count| {
        let (d, count) = (v - mean, count as f64);
        two += count * d * d;
        three += count * d * d * d;
        four += count * d * d * d * d;
    });
    let some = |v: f64| Some(v).filter(|v| v.is_finite());
    let deviation = if n > 1 { some((two / (all - 1.0)).sqrt()) } else { None };
    let spread = deviation.filter(|d| *d > 0.0);
    // The same formulas as Excel's SKEW and KURT.
    let skewness = spread.filter(|_| n > 2).and_then(|d| some(all / ((all - 1.0) * (all - 2.0)) * three / d.powi(3)));
    let kurtosis =
        spread.filter(|_| n > 3).and_then(|d| some(all * (all + 1.0) / ((all - 1.0) * (all - 2.0) * (all - 3.0)) * four / d.powi(4) - 3.0 * (all - 1.0).powi(2) / ((all - 2.0) * (all - 3.0))));
    let normality = spread.filter(|_| n > 7).map(|d| cramer_von_mises(runs, all, mean, d));
    Summary {
        answers: n as usize,
        missing: 0,
        different,
        mean: some(mean),
        median: some(middle[0] / 2.0 + middle[1] / 2.0),
        min: some(min),
        max: some(max),
        deviation,
        kurtosis,
        skewness,
        normality,
        suspicious: if different < 3 { None } else { marker(min, second, last, max) },
    }
}

/// The p value of the Cramér–von Mises test for a normal distribution, as in R's
/// package nortest (Thode 2002; Stephens 1986).
fn cramer_von_mises(runs: &Runs, n: f64, mean: f64, deviation: f64) -> f64 {
    let (mut before, mut sum) = (0.0, 0.0);
    runs.each(|v, count| {
        let count = count as f64;
        let p = 0.5 * libm::erfc(-(v - mean) / deviation / std::f64::consts::SQRT_2);
        // Equal answers take several places in a row. This adds up all of them.
        let place = (2.0 * before + count) / (2.0 * n);
        sum += count * (p - place).powi(2) + count * (count * count - 1.0) / (12.0 * n * n);
        before += count;
    });
    let w = (1.0 / (12.0 * n) + sum) * (1.0 + 0.5 / n);
    if w < 0.0275 {
        1.0 - (-13.953 + 775.5 * w - 12_542.61 * w * w).exp()
    } else if w < 0.051 {
        1.0 - (-5.903 + 179.546 * w - 1515.29 * w * w).exp()
    } else if w < 0.092 {
        (0.886 - 31.62 * w + 10.897 * w * w).exp()
    } else if w < 1.1 {
        (1.111 - 34.242 * w + 12.832 * w * w).exp()
    } else {
        7.37e-10
    }
}

/// The lowest or highest value, if it looks like one of the usual marks for a
/// missing answer: far from the others, or below 0 where they aren't.
fn marker(min: f64, second: f64, last: f64, max: f64) -> Option<f64> {
    if [-1.0, -2.0, -8.0, -9.0, -77.0, -88.0, -99.0, -999.0, -9999.0].contains(&min) && second >= 0.0 {
        Some(min)
    } else if [99.0, 999.0, 9999.0, 99_999.0].contains(&max) && last * 5.0 < max {
        Some(max)
    } else {
        None
    }
}

/// Describes several variables.
pub fn describe_all(data: &Data, variables: &[usize], rows: &Rows, progress: &Progress) -> Result<Vec<Summary>, String> {
    progress.begin(variables.len() as u64);
    variables
        .par_iter()
        .map(|&v| {
            progress.check()?;
            let summary = describe(data, v, rows);
            progress.add(1);
            Ok(summary)
        })
        .collect()
}

/// The different answers to a variable.
#[derive(Clone, Debug, Default, PartialEq, Serialize, JsonSchema)]
pub struct Tally {
    /// Each answer and how often it was given, from the lowest to the highest, or from A to Z.
    pub values: Vec<Counted>,
    /// How many different answers there are, also those that are left out here.
    pub different: usize,
}

/// An answer and how often it was given.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Counted {
    pub value: Value,
    pub count: usize,
}

/// Counts the different answers. If there are more than `most`, only the most
/// frequent are given.
pub fn tally(data: &Data, variable: usize, rows: &Rows, most: usize) -> Tally {
    let answers = data.answers(variable);
    let mut counted: Vec<(Value, usize)> = Vec::new();
    if let Column::Text(_, words) = answers.column {
        let mut counts = vec![0usize; arrow_array::Array::len(words)];
        for place in 0..rows.len() {
            if let Ok(word) = usize::try_from(answers.word(rows.at(place))) {
                counts[word] += 1;
            }
        }
        counted = counts.into_iter().enumerate().filter(|(_, n)| *n > 0).map(|(word, n)| (Value::Text(words.value(word).into()), n)).collect();
        counted.par_sort_by_cached_key(|(v, _)| v.exact().to_lowercase());
    } else {
        Runs::new(&answers, rows).each(|v, n| counted.push((Value::Number(v), n as usize)));
    }
    let different = counted.len();
    if different > most {
        let mut counts: Vec<usize> = counted.iter().map(|(_, n)| *n).collect();
        counts.sort_unstable_by(|a, b| b.cmp(a));
        let least = counts[most.max(1) - 1];
        counted.retain(|(_, n)| *n >= least);
        counted.truncate(most);
    }
    Tally { values: counted.into_iter().map(|(value, count)| Counted { value, count }).collect(), different }
}

/// How a variable's numbers are spread: how many fall into each of some
/// equally wide steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Spread {
    /// Where the first step starts.
    pub from: f64,
    /// How wide each step is.
    pub step: f64,
    /// The last step also counts the number it ends with.
    pub counts: Vec<usize>,
}

/// Counts the numbers in at most this many steps, which start at round
/// numbers. None if there are no numbers.
pub fn spread(data: &Data, variable: usize, rows: &Rows, most: usize) -> Option<Spread> {
    const CHUNK: usize = 1 << 16;
    let answers = data.answers(variable);
    if answers.column.is_text() {
        return None;
    }
    let chunk = |n: usize, buffer: &mut Vec<f64>| {
        let from = n * CHUNK;
        buffer.resize(CHUNK.min(rows.len() - from), 0.0);
        rows.copy(&answers, from, buffer);
        buffer.retain(|v| !v.is_nan());
    };
    let chunks = rows.len().div_ceil(CHUNK);
    let (min, max, whole) = (0..chunks)
        .into_par_iter()
        .map_init(Vec::new, |buffer, n| {
            chunk(n, buffer);
            buffer.iter().fold((f64::INFINITY, f64::NEG_INFINITY, true), |(min, max, whole), v| (min.min(*v), max.max(*v), whole && v.fract() == 0.0))
        })
        .reduce(|| (f64::INFINITY, f64::NEG_INFINITY, true), |a, b| (a.0.min(b.0), a.1.max(b.1), a.2 && b.2));
    if min > max || !(max - min).is_finite() {
        return None;
    }
    let most = most.max(2) as f64;
    // Rounded up to 1, 2 or 5 times a power of ten.
    let rough = ((max - min) / (most - 1.0)).max(if whole { 1.0 } else { min.abs().max(max.abs()) * 1e-12 });
    let ten = if rough > 0.0 { 10f64.powf(rough.log10().floor()) } else { 1.0 };
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|s| s * ten).find(|s| *s >= rough * (1.0 - 1e-9)).unwrap_or(1.0);
    let from = (min / step + 1e-9).floor() * step;
    let place = |v: f64| ((v - from) / step + 1e-9).floor() as usize;
    let steps = place(max) + 1;
    let counts = (0..chunks)
        .into_par_iter()
        .map_init(Vec::new, |buffer, n| {
            chunk(n, buffer);
            let mut counts = vec![0usize; steps];
            buffer.iter().for_each(|v| counts[place(*v).min(steps - 1)] += 1);
            counts
        })
        .reduce(|| vec![0; steps], |a, b| a.iter().zip(&b).map(|(a, b)| a + b).collect());
    Some(Spread { from, step, counts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{data, numbers, texts};

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() <= 1e-9 * b.abs().max(1.0))
    }

    #[test]
    fn numbers_are_described() {
        // The expected numbers are R's.
        let values = [2.0, 4.5, 4.5, 7.0, 1.0, 9.0, 3.0, 6.5, 5.0, 40.0];
        let mut shuffled: Vec<f64> = values.to_vec();
        shuffled.extend([f64::NAN, -99.0]);
        let mut data = data(vec![numbers("a", &shuffled)]);
        data.variables[0].missing = vec![Value::Number(-99.0)];
        let s = describe(&data, 0, &Rows::All(12));
        assert_eq!((s.answers, s.missing, s.different), (10, 2, 9));
        assert_eq!((s.min, s.max, s.median), (Some(1.0), Some(40.0), Some(4.75)));
        assert!(close(s.mean, 8.25) && close(s.deviation, 11.407_234_546_549_834), "{s:?}");
        assert!(close(s.skewness, 2.908_964_231_115_105) && close(s.kurtosis, 8.830_798_168_904_131) && close(s.normality, 5.939_975_041_098_326e-5), "{s:?}");
        let few = describe(&data, 0, &Rows::These(std::sync::Arc::new(vec![0, 0, 11])));
        assert_eq!((few.answers, few.missing, few.mean, few.deviation, few.skewness, few.normality), (2, 1, Some(2.0), Some(0.0), None, None));
        let none = describe(&data, 0, &Rows::These(std::sync::Arc::new(vec![10])));
        assert_eq!(none, Summary { missing: 1, ..Summary::default() });
    }

    #[test]
    fn counting_and_sorting_agree() {
        let mut dice = 1u64;
        let mut next = || {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            dice
        };
        let whole: Vec<f64> = (0..200_000).map(|_| (next() % 50 + next() % 50) as f64).collect();
        let scaled: Vec<f64> = whole.iter().map(|v| v + 0.5).collect();
        let data = data(vec![numbers("whole", &whole), numbers("half", &scaled)]);
        assert!(matches!((&data.columns[0], &data.columns[1]), (Column::I8(_), Column::F64(_))));
        let all = describe_all(&data, &[0, 1], &Rows::All(200_000), &Progress::default()).unwrap();
        let (a, b) = (&all[0], &all[1]);
        assert!(close(b.mean, a.mean.unwrap() + 0.5) && close(b.median, a.median.unwrap() + 0.5));
        for (a, b) in [(a.deviation, b.deviation), (a.skewness, b.skewness), (a.kurtosis, b.kurtosis), (a.normality, b.normality)] {
            assert!(close(a, b.unwrap()), "{a:?} {b:?}");
        }
        assert_eq!((a.different, a.answers), (b.different, b.answers));
    }

    #[test]
    fn marks_for_missing_answers_are_noticed() {
        let suspicious = |values: &[f64]| describe(&data(vec![numbers("a", values)]), 0, &Rows::All(values.len())).suspicious;
        assert_eq!(suspicious(&[1.0, 2.0, 7.0, -99.0]), Some(-99.0));
        assert_eq!(suspicious(&[1.0, 2.0, 7.0, 99.0]), Some(99.0));
        assert_eq!(suspicious(&[0.0, 5.0, -1.0]), Some(-1.0));
        assert_eq!(suspicious(&[18.0, 54.0, 71.0, 99.0]), None, "an age");
        assert_eq!(suspicious(&[-3.0, -1.0, 0.0, 2.0]), None, "a scale from -3 to 3");
        assert_eq!(suspicious(&[-1.0, 1.0]), None, "a variable with two values");
    }

    #[test]
    fn numbers_fall_into_round_steps() {
        let spread = |values: &[f64], most| super::spread(&data(vec![numbers("a", values)]), 0, &Rows::All(values.len()), most);
        let ages: Vec<f64> = (18..=80).map(f64::from).collect();
        let s = spread(&ages, 20).unwrap();
        assert_eq!((s.from, s.step, s.counts.len(), s.counts[0], s.counts[1]), (15.0, 5.0, 14, 2, 5));
        assert_eq!(s.counts.iter().sum::<usize>(), 63);
        // 0.3 / 0.1 is a little less than 3 for a computer.
        let tenths: Vec<f64> = (0..10).map(|i| f64::from(i) / 10.0).collect();
        assert_eq!(spread(&tenths, 11), Some(Spread { from: 0.0, step: 0.1, counts: vec![1; 10] }));
        assert_eq!(spread(&[1.0, 2.0, 2.0, 4.0, f64::NAN], 20), Some(Spread { from: 1.0, step: 1.0, counts: vec![1, 2, 0, 1] }));
        assert_eq!(spread(&[-7.5], 20).unwrap().counts, [1]);
        assert_eq!(spread(&[1e300, -1e300], 20).unwrap().counts.iter().sum::<usize>(), 2);
        assert_eq!(spread(&[f64::NAN], 20), None);
        assert_eq!(super::spread(&data(vec![texts("t", &["a"])]), 0, &Rows::All(1), 20), None);
        for most in 2..40 {
            for (low, high) in [(0.0, 1.0), (-3.7, 12.2), (0.001, 0.0011), (99.0, 1e7)] {
                let s = spread(&[low, high], most).unwrap();
                assert!(s.counts.len() <= most + 1 && s.counts.iter().sum::<usize>() == 2 && s.from <= low + 1e-9 * high.abs(), "{most} {low} {high}: {s:?}");
            }
        }
    }

    #[test]
    fn answers_are_counted() {
        let data = data(vec![texts("t", &["b", "a", "", "b", "C"]), numbers("n", &[3.0, 1.0, 3.0, f64::NAN, 2.0])]);
        let all = Rows::All(5);
        let pairs = |t: Tally| t.values.into_iter().map(|c| (c.value.to_string(), c.count)).collect::<Vec<_>>();
        assert_eq!(pairs(tally(&data, 0, &all, 10)), [("a".into(), 1), ("b".into(), 2), ("C".into(), 1)]);
        assert_eq!(pairs(tally(&data, 1, &all, 10)), [("1".into(), 1), ("2".into(), 1), ("3".into(), 2)]);
        let one = tally(&data, 1, &all, 1);
        assert_eq!((one.different, pairs(one)), (3, vec![("3".into(), 2)]));
        let s = describe(&data, 0, &all);
        assert_eq!((s.answers, s.missing, s.different, s.mean), (4, 1, 3, None));
    }
}
