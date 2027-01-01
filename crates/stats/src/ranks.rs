//! Tests that only look at the order of answers, so that they don't need them
//! to be normally distributed.

use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{chi2_above, normal};
use crate::linear::Checked;
use crate::table::sums;

/// Up to how many rows a group can have for exact p values. Above, they are
/// the same as those from the normal distribution.
const EXACT: usize = 50;

/// The place of each value in their order, from 1 on. Equal ones share the
/// mean of their places. Also how much there is of them: the sum of t³ - t
/// over all sets of t equal values.
pub(crate) fn ranks(values: &[f64]) -> (Vec<f64>, f64) {
    let mut order: Vec<(f64, u32)> = values.iter().copied().zip(0..).collect();
    order.par_sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let (mut all, mut ties, mut from) = (vec![0.0; values.len()], 0.0, 0usize);
    for run in order.chunk_by(|a, b| a.0 == b.0) {
        let t = run.len() as f64;
        run.iter().for_each(|(_, place)| all[*place as usize] = from as f64 + (t + 1.0) / 2.0);
        ties += t * t * t - t;
        from += run.len();
    }
    (all, ties)
}

/// How p values make up for many tests at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Adjust {
    /// Not at all.
    None,
    /// Holm's method. As safe as Bonferroni's, and finds more.
    #[default]
    Holm,
    /// Each p value times the number of tests.
    Bonferroni,
}

impl Adjust {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Holm => "Holm",
            Self::Bonferroni => "Bonferroni",
        }
    }

    pub fn adjust(self, p: &[f64]) -> Vec<f64> {
        let known: Vec<usize> = (0..p.len()).filter(|i| p[*i].is_finite()).collect();
        let m = known.len();
        let mut out = p.to_vec();
        match self {
            Self::None => {}
            Self::Bonferroni => known.iter().for_each(|i| out[*i] = (p[*i] * m as f64).min(1.0)),
            Self::Holm => {
                let mut order = known;
                order.sort_by(|a, b| p[*a].total_cmp(&p[*b]));
                let mut most = 0.0f64;
                for (rank, i) in order.into_iter().enumerate() {
                    most = most.max(p[i] * (m - rank) as f64).min(1.0);
                    out[i] = most;
                }
            }
        }
        out
    }
}

/// A test with ranks of two groups, or of pairs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ranked {
    /// Mann and Whitney's U of the first group, or Wilcoxon's sum of the ranks of positive differences.
    pub value: f64,
    pub z: f64,
    pub p: f64,
    /// Without the help of the normal distribution. Only for few rows without equal values.
    pub exact: Option<f64>,
    /// From -1 to 1: how much more often the first is larger than the second, than smaller (the rank-biserial correlation).
    pub effect: f64,
    /// The mean ranks of both groups. For pairs, those of positive and negative differences.
    pub means: [f64; 2],
}

/// From ways to get each value, how likely this one or one that is as far out is.
fn both(ways: &[f64], value: usize) -> f64 {
    let all: f64 = ways.iter().sum();
    let (low, high): (f64, f64) = (ways[..=value].iter().sum(), ways[value..].iter().sum());
    (2.0 * low.min(high) / all).min(1.0)
}

/// Whether values of the first group tend to be larger than those of the second (Mann and Whitney).
pub fn mann_whitney(a: &[f64], b: &[f64]) -> Option<Ranked> {
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 {
        return None;
    }
    let (all, ties) = ranks(&[a, b].concat());
    let total = (n + m) as f64;
    let first: f64 = all[..n].iter().sum();
    let (n1, n2) = (n as f64, m as f64);
    let value = first - n1 * (n1 + 1.0) / 2.0;
    let spread = (n1 * n2 / 12.0 * (total + 1.0 - ties / (total * (total - 1.0)))).sqrt();
    let z = if spread > 0.0 { (value - n1 * n2 / 2.0) / spread } else { 0.0 };
    let exact = (ties == 0.0 && n < EXACT && m < EXACT).then(|| {
        // In how many ways the first group can take its ranks so that they add
        // up to each sum. One rank after the other is given to it, or isn't.
        let (most, least) = (n * (n + 2 * m + 1) / 2, n * (n + 1) / 2);
        let mut ways = vec![vec![0.0; most + 1]; n + 1];
        ways[0][0] = 1.0;
        for rank in 1..=n + m {
            for taken in (1..=rank.min(n)).rev() {
                let (fewer, now) = ways.split_at_mut(taken);
                now[0][rank..].iter_mut().zip(&fewer[taken - 1]).for_each(|(now, before)| *now += before);
            }
        }
        both(&ways[n][least..], value as usize)
    });
    let second: f64 = all[n..].iter().sum();
    Some(Ranked { value, z, p: 2.0 * normal(-z.abs()), exact, effect: 2.0 * value / (n1 * n2) - 1.0, means: [first / n1, second / n2] })
}

/// Whether differences tend to be above zero (Wilcoxon's signed ranks).
pub fn signed_ranks(differences: &[f64]) -> Option<Ranked> {
    let all: Vec<f64> = differences.iter().copied().filter(|d| *d != 0.0).collect();
    let n = all.len();
    if n == 0 {
        return None;
    }
    let (ranks, ties) = ranks(&all.iter().map(|d| d.abs()).collect::<Vec<_>>());
    let (mut up, mut down, mut ups) = (0.0, 0.0, 0usize);
    for (d, r) in all.iter().zip(&ranks) {
        if *d > 0.0 {
            up += r;
            ups += 1;
        } else {
            down += r;
        }
    }
    let m = n as f64;
    let spread = (m * (m + 1.0) * (2.0 * m + 1.0) / 24.0 - ties / 48.0).sqrt();
    let z = (up - m * (m + 1.0) / 4.0) / spread;
    let exact = (ties == 0.0 && n == differences.len() && n < EXACT).then(|| {
        let mut ways = vec![0.0; n * (n + 1) / 2 + 1];
        ways[0] = 1.0;
        for i in 1..=n {
            for v in (i..ways.len()).rev() {
                ways[v] += ways[v - i];
            }
        }
        both(&ways, up as usize)
    });
    let part = |sum: f64, n: usize| if n == 0 { 0.0 } else { sum / n as f64 };
    Some(Ranked { value: up, z, p: 2.0 * normal(-z.abs()), exact, effect: (up - down) / (up + down), means: [part(up, ups), part(down, n - ups)] })
}

/// Two groups, or two measures, that were compared with each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apart {
    pub pair: [usize; 2],
    /// By how much the mean ranks differ.
    pub difference: f64,
    pub z: f64,
    pub p: f64,
    /// After what makes up for many tests.
    pub adjusted: f64,
}

/// A test with ranks of several groups, or of several measures of the same rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub test: Checked,
    /// From 0 to 1, how large the effect is: epsilon² of groups, and Kendall's W of measures.
    pub effect: f64,
    pub means: Vec<f64>,
    pub pairs: Vec<Apart>,
}

fn pairs(k: usize) -> impl Iterator<Item = [usize; 2]> {
    (0..k).flat_map(move |a| (a + 1..k).map(move |b| [a, b]))
}

fn apart(means: &[f64], spread: impl Fn(usize, usize) -> f64, adjust: Adjust) -> Vec<Apart> {
    let mut all: Vec<Apart> = pairs(means.len())
        .map(|pair| {
            let [a, b] = pair;
            let difference = means[a] - means[b];
            let z = difference / spread(a, b);
            let p = 2.0 * normal(-z.abs());
            Apart { pair, difference, z, p, adjusted: p }
        })
        .collect();
    let adjusted = adjust.adjust(&all.iter().map(|a| a.p).collect::<Vec<_>>());
    all.iter_mut().zip(adjusted).for_each(|(a, p)| a.adjusted = p);
    all
}

/// Whether some of these groups have larger values than others (Kruskal and
/// Wallis), and which ones (Dunn). `of` says for each value its group.
pub fn kruskal_wallis(values: &[f64], of: &[u32], groups: usize, adjust: Adjust) -> Option<Order> {
    let (ranks, ties) = ranks(values);
    let n = values.len() as f64;
    let sums = sums(values.len(), 2 * groups, |rows, out| {
        for place in rows {
            out[of[place] as usize] += ranks[place];
            out[groups + of[place] as usize] += 1.0;
        }
    });
    let (sum, size) = sums.split_at(groups);
    let equal = 1.0 - ties / (n * n * n - n);
    if groups < 2 || size.contains(&0.0) || !(equal > 0.0) {
        return None;
    }
    let value = (12.0 / (n * (n + 1.0)) * sum.iter().zip(size).map(|(s, m)| s * s / m).sum::<f64>() - 3.0 * (n + 1.0)) / equal;
    let free = (groups - 1) as f64;
    let means: Vec<f64> = sum.iter().zip(size).map(|(s, m)| s / m).collect();
    let all = n * (n + 1.0) / 12.0 - ties / (12.0 * (n - 1.0));
    let pairs = apart(&means, |a, b| (all * (1.0 / size[a] + 1.0 / size[b])).sqrt(), adjust);
    Some(Order { test: Checked { value, freedom: [free, 0.0], p: chi2_above(value, free) }, effect: value / (n - 1.0), means, pairs })
}

/// Whether some of these measures are larger than others in the same rows
/// (Friedman), and which ones (Dunn).
pub fn friedman(columns: &[&[f64]], adjust: Adjust) -> Option<Order> {
    let (k, n) = (columns.len(), columns.first().map_or(0, |c| c.len()));
    if k < 2 || n < 2 {
        return None;
    }
    let all = sums(n, k + 1, |rows, out| {
        let mut one: Vec<(f64, usize)> = Vec::with_capacity(k);
        for place in rows {
            one.clear();
            one.extend(columns.iter().enumerate().map(|(i, c)| (c[place], i)));
            one.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut from = 0;
            for run in one.chunk_by(|a, b| a.0 == b.0) {
                let t = run.len() as f64;
                run.iter().for_each(|(_, i)| out[*i] += from as f64 + (t + 1.0) / 2.0);
                out[k] += t * t * t - t;
                from += run.len();
            }
        }
    });
    let (rows, m, ties) = (n as f64, k as f64, all[k]);
    let middle = rows * (m + 1.0) / 2.0;
    let under = rows * m * (m + 1.0) - ties / (m - 1.0);
    if !(under > 0.0) {
        return None;
    }
    let value = 12.0 * all[..k].iter().map(|r| (r - middle).powi(2)).sum::<f64>() / under;
    let means: Vec<f64> = all[..k].iter().map(|r| r / rows).collect();
    let pairs = apart(&means, |_, _| (m * (m + 1.0) / (6.0 * rows)).sqrt(), adjust);
    Some(Order { test: Checked { value, freedom: [m - 1.0, 0.0], p: chi2_above(value, m - 1.0) }, effect: value / (rows * (m - 1.0)), means, pairs })
}

/// How far two variables put rows into the same order (Kendall's tau-b), and
/// how many standard errors that is from nothing.
pub fn kendall(x: &[f64], y: &[f64]) -> Option<(f64, f64)> {
    let n = x.len();
    if n < 3 {
        return None;
    }
    let mut all: Vec<(f64, f64)> = x.iter().copied().zip(y.iter().copied()).collect();
    all.par_sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    /// What the sets of equal values add up to, in the three ways that the variance needs.
    #[derive(Default)]
    struct Ties([f64; 4]);
    impl Ties {
        fn add(&mut self, t: usize) {
            let t = t as f64;
            let now = [t * (t - 1.0) / 2.0, t * (t - 1.0), t * (t - 1.0) * (2.0 * t + 5.0), t * (t - 1.0) * (t - 2.0)];
            self.0.iter_mut().zip(now).for_each(|(a, b)| *a += b);
        }
    }
    let (mut same_x, mut same_y, mut same) = (Ties::default(), Ties::default(), Ties::default());
    all.chunk_by(|a, b| a.0 == b.0).for_each(|run| same_x.add(run.len()));
    all.chunk_by(|a, b| a == b).for_each(|run| same.add(run.len()));
    // Each swap that sorting by the other variable needs is a pair in the wrong order (Knight).
    let mut ys: Vec<f64> = all.into_iter().map(|(_, y)| y).collect();
    let mut room = ys.clone();
    let swaps = swaps(&mut ys, &mut room) as f64;
    ys.chunk_by(|a, b| a == b).for_each(|run| same_y.add(run.len()));
    let m = n as f64;
    let whole = m * (m - 1.0) / 2.0;
    let score = whole - same_x.0[0] - same_y.0[0] + same.0[0] - 2.0 * swaps;
    let under = (whole - same_x.0[0]) * (whole - same_y.0[0]);
    if !(under > 0.0) {
        return None;
    }
    let (a, b) = (same_x.0, same_y.0);
    let variance = (m * (m - 1.0) * (2.0 * m + 5.0) - a[2] - b[2]) / 18.0 + a[1] * b[1] / (2.0 * m * (m - 1.0)) + a[3] * b[3] / (9.0 * m * (m - 1.0) * (m - 2.0));
    Some((score / under.sqrt(), score / variance.sqrt()))
}

/// Sorts, and says how many neighbours had to be swapped for it.
fn swaps(all: &mut [f64], room: &mut [f64]) -> u64 {
    let n = all.len();
    if n <= 24 {
        let mut count = 0;
        for i in 1..n {
            let (value, mut at) = (all[i], i);
            while at > 0 && all[at - 1] > value {
                all[at] = all[at - 1];
                at -= 1;
                count += 1;
            }
            all[at] = value;
        }
        return count;
    }
    let middle = n / 2;
    let (left, right) = all.split_at_mut(middle);
    let (room_left, room_right) = room.split_at_mut(middle);
    let (a, b) = if n > 1 << 14 { rayon::join(|| swaps(left, room_left), || swaps(right, room_right)) } else { (swaps(left, room_left), swaps(right, room_right)) };
    room.copy_from_slice(all);
    let (left, right) = room.split_at(middle);
    let (mut i, mut j, mut count) = (0, 0, a + b);
    for to in all.iter_mut() {
        if j == right.len() || (i < left.len() && left[i] <= right[j]) {
            *to = left[i];
            i += 1;
        } else {
            *to = right[j];
            j += 1;
            count += (left.len() - i) as u64;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_tests_make_p_values_larger() {
        let p = [0.01, 0.04, f64::NAN, 0.03];
        assert_eq!(Adjust::None.adjust(&p)[..2], [0.01, 0.04]);
        let near = |a: &[f64], b: [f64; 4]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-12 || (a.is_nan() && b.is_nan())), "{a:?}");
        near(&Adjust::Bonferroni.adjust(&p), [0.03, 0.12, f64::NAN, 0.09]);
        near(&Adjust::Holm.adjust(&p), [0.03, 0.06, f64::NAN, 0.06]);
    }

    #[test]
    fn exact_p_values_are_those_of_r() {
        let near = |a: Option<f64>, b: f64| assert!((a.unwrap() - b).abs() < 1e-12, "{a:?} isn't {b}");
        near(mann_whitney(&[1.1, 2.3, 9.7, 4.2, 8.8, 7.1], &[3.3, 5.6, 0.4, 2.2, 6.5, 1.7, 2.9]).unwrap().exact, 0.234265734265734);
        near(signed_ranks(&[1.1, -2.3, 9.7, 4.2, -0.8, 7.1, 3.3, -5.6, 0.4, 2.2]).unwrap().exact, 0.232421875);
        let many = |from: i32, by: i32, over: i32, add: f64| (1..=from).map(|i| f64::from(i * by % over) + add).collect::<Vec<_>>();
        near(mann_whitney(&many(45, 37, 101, 0.5), &many(49, 53, 103, 0.0)).unwrap().exact, 0.587420985393488);
        assert_eq!(mann_whitney(&[1.0, 2.0], &[2.0, 3.0]).unwrap().exact, None, "equal values have no exact p value");
    }

    #[test]
    fn swaps_are_counted() {
        // By hand, and for more values than are sorted in one go.
        let values: Vec<f64> = (0..3000).map(|i| f64::from(i * 7919 % 1009)).collect();
        let slow = (0..values.len()).map(|i| values[i + 1..].iter().filter(|v| **v < values[i]).count() as u64).sum::<u64>();
        let (mut sorted, mut room) = (values.clone(), values);
        assert_eq!(swaps(&mut sorted, &mut room), slow);
        assert!(sorted.is_sorted());
    }
}
