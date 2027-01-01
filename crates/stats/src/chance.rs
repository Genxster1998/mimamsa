//! Probabilities, and the random numbers that bootstrap samples are drawn with.

/// How likely a normally distributed number is at most this large.
pub fn normal(x: f64) -> f64 {
    0.5 * libm::erfc(-x / std::f64::consts::SQRT_2)
}

/// Below which number this part of all normally distributed ones is.
pub fn normal_quantile(p: f64) -> f64 {
    if !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if p == 0.0 || p == 1.0 {
        return if p == 0.0 { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    // Acklam's approximation, and two steps that make it exact.
    let tail = |q: f64| {
        let q = (-2.0 * q.ln()).sqrt();
        ((((-7.784894002430293e-3 * q - 3.223964580411365e-1) * q - 2.400758277161838) * q - 2.549732539343734) * q + 4.374664141464968) * q + 2.938163982698783
    };
    let under = |q: f64| {
        let q = (-2.0 * q.ln()).sqrt();
        (((7.784695709041462e-3 * q + 3.224671290700398e-1) * q + 2.445134137142996) * q + 3.754408661907416) * q + 1.0
    };
    let mut x = if p < 0.02425 {
        tail(p) / under(p)
    } else if p > 1.0 - 0.02425 {
        -tail(1.0 - p) / under(1.0 - p)
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((-3.969683028665376e1 * r + 2.209460984245205e2) * r - 2.759285104469687e2) * r + 1.38357751867269e2) * r - 3.066479806614716e1) * r + 2.506628277459239) * q
            / (((((-5.447609879822406e1 * r + 1.615858368580409e2) * r - 1.556989798598866e2) * r + 6.680131188771972e1) * r - 1.328068155288572e1) * r + 1.0)
    };
    for _ in 0..2 {
        let density = (-0.5 * x * x).exp() / (2.0 * std::f64::consts::PI).sqrt();
        if density > 0.0 {
            let u = (normal(x) - p) / density;
            x -= u / (1.0 + 0.5 * x * u);
        }
    }
    x
}

/// The part of a beta distribution below `x`.
fn beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 || x >= 1.0 {
        return if x <= 0.0 { 0.0 } else { 1.0 };
    }
    if x > (a + 1.0) / (a + b + 2.0) {
        return 1.0 - beta(b, a, 1.0 - x);
    }
    let front = (libm::lgamma(a + b) - libm::lgamma(a) - libm::lgamma(b) + a * x.ln() + b * (-x).ln_1p()).exp() / a;
    // A continued fraction, worked out from its front (Lentz).
    let never = |v: f64| if v.abs() < 1e-300 { 1e-300 } else { v };
    let mut c = 1.0;
    let mut d = 1.0 / never(1.0 - (a + b) * x / (a + 1.0));
    let mut f = d;
    for m in 1..500 {
        let m = f64::from(m);
        for over in [m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m)), -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0))] {
            d = 1.0 / never(1.0 + over * d);
            c = never(1.0 + over / c);
            f *= c * d;
        }
        if (c * d - 1.0).abs() < 1e-15 {
            break;
        }
    }
    front * f
}

/// How likely a t value is at least this far from zero, in either direction,
/// if there is no effect.
pub fn t_both(t: f64, freedom: f64) -> f64 {
    if t.is_nan() { f64::NAN } else { beta(freedom * 0.5, 0.5, freedom / (freedom + t * t)) }
}

/// How likely an F value is at least this large if there is no effect.
pub fn f_above(f: f64, first: f64, second: f64) -> f64 {
    if f.is_nan() || !(first > 0.0 && second > 0.0) {
        return f64::NAN;
    }
    if f.is_infinite() { 0.0 } else { beta(second * 0.5, first * 0.5, second / (second + first * f.max(0.0))) }
}

/// Below which t value this part of all is, if there is no effect.
pub fn t_quantile(p: f64, freedom: f64) -> f64 {
    if p < 0.5 {
        return -t_quantile(1.0 - p, freedom);
    }
    let above = 2.0 * (1.0 - p);
    let (mut low, mut high) = (0.0, 2.0);
    while t_both(high, freedom) > above && high < 1e12 {
        high *= 2.0;
    }
    for _ in 0..200 {
        let middle = 0.5 * (low + high);
        if middle <= low || middle >= high {
            break;
        }
        if t_both(middle, freedom) > above { low = middle } else { high = middle }
    }
    0.5 * (low + high)
}

/// The part of a gamma distribution with shape `a` above `x`.
fn gamma_above(a: f64, x: f64) -> f64 {
    if !(a > 0.0) || x.is_nan() {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    let front = (a * x.ln() - x - libm::lgamma(a)).exp();
    if x < a + 1.0 {
        // A series for the part below.
        let (mut term, mut sum, mut n) = (1.0 / a, 1.0 / a, a);
        while term > sum * 1e-17 {
            n += 1.0;
            term *= x / n;
            sum += term;
        }
        return 1.0 - front * sum;
    }
    // A continued fraction, worked out from its front (Lentz).
    let mut b = x + 1.0 - a;
    let mut c = 1e300;
    let mut d = 1.0 / b;
    let mut f = d;
    for i in 1..100_000 {
        let i = f64::from(i);
        let over = -i * (i - a);
        b += 2.0;
        d = 1.0 / (over * d + b);
        c = b + over / c;
        f *= c * d;
        if (c * d - 1.0).abs() < 1e-15 {
            break;
        }
    }
    front * f
}

/// How likely a chi² value is at least this large if the model is right.
pub fn chi2_above(chi2: f64, freedom: f64) -> f64 {
    gamma_above(freedom * 0.5, chi2 * 0.5)
}

/// How likely a chi² value is at most this large if the model is off by `far`
/// (the non-central chi² distribution).
pub fn chi2_far(chi2: f64, freedom: f64, far: f64) -> f64 {
    let (a, x, mean) = (freedom * 0.5, chi2 * 0.5, far * 0.5);
    if mean <= 0.0 {
        return 1.0 - chi2_above(chi2, freedom);
    }
    if x <= 0.0 {
        return 0.0;
    }
    // A mixture of chi² distributions, from the most likely one outwards.
    let middle = mean.floor();
    let weight = (middle * mean.ln() - mean - libm::lgamma(middle + 1.0)).exp();
    let below = 1.0 - gamma_above(a + middle, x);
    let step = ((a + middle) * x.ln() - x - libm::lgamma(a + middle + 1.0)).exp();
    let mut sum = weight * below;
    let (mut w, mut b, mut s, mut j) = (weight, below, step, middle);
    while w > 1e-18 {
        b -= s;
        j += 1.0;
        s *= x / (a + j);
        w *= mean / j;
        if b <= 0.0 {
            break;
        }
        sum += w * b;
    }
    let (mut w, mut b, mut s, mut j) = (weight, below, step, middle);
    while j > 0.0 && w > 1e-18 {
        s *= (a + j) / x;
        b += s;
        w *= j / mean;
        j -= 1.0;
        sum += w * b.min(1.0);
    }
    sum.clamp(0.0, 1.0)
}

/// The mean of something that depends on a standard deviation, over all that
/// samples with this many degrees of freedom give if the true one is 1.
fn over_spreads(freedom: f64, of: impl Fn(f64) -> f64) -> f64 {
    if !(freedom > 0.0) {
        return f64::NAN;
    }
    if freedom > 1e10 {
        return of(1.0);
    }
    // In logarithms the density falls off so smoothly on both sides that
    // plain steps give all digits.
    let front = std::f64::consts::LN_2 + freedom * 0.5 * (freedom * 0.5).ln() - libm::lgamma(freedom * 0.5);
    let density = |t: f64| (front + freedom * (t - (2.0 * t).exp() * 0.5)).exp();
    let step = (0.3 / freedom.sqrt()).min(0.1);
    let mut sum = density(0.0) * of(1.0);
    for way in [-step, step] {
        for i in 1..200_000 {
            let t = way * f64::from(i);
            let d = density(t);
            if d * step < 1e-19 {
                break;
            }
            sum += d * of(t.exp());
        }
    }
    sum * step
}

/// How likely the range of this many means, in standard errors, is at least
/// this large if there is no effect (the studentized range of Tukey's test).
pub fn range_above(range: f64, means: usize, freedom: f64) -> f64 {
    if range.is_nan() || means < 2 {
        return f64::NAN;
    }
    if range <= 0.0 {
        return 1.0;
    }
    const STEP: f64 = 0.125;
    let places: Vec<(f64, f64, f64)> = (-72..=72).map(|i| f64::from(i) * STEP).map(|z| (z, (-0.5 * z * z).exp() / std::f64::consts::TAU.sqrt(), normal(z))).collect();
    let (k, power) = (means as f64, means as i32 - 1);
    // How likely the range of normally distributed numbers is at most this.
    let within = |w: f64| k * STEP * places.iter().map(|(z, density, below)| density * (below - normal(z - w)).powi(power)).sum::<f64>();
    over_spreads(freedom, |s| 1.0 - within(range * s)).clamp(0.0, 1.0)
}

/// Which range of this many means is exceeded only this often without an effect.
pub fn range_quantile(above: f64, means: usize, freedom: f64) -> f64 {
    quantile(0.0, |q| range_above(q, means, freedom) > above)
}

/// How likely a t value is at most this large if the effect is `far` standard
/// errors from zero (the non-central t distribution).
pub fn t_far(t: f64, freedom: f64, far: f64) -> f64 {
    over_spreads(freedom, |s| normal(t * s - far)).clamp(0.0, 1.0)
}

/// Above which F value only this part of all is, if there is no effect.
pub fn f_quantile(above: f64, first: f64, second: f64) -> f64 {
    quantile(0.0, |f| f_above(f, first, second) > above)
}

/// The largest number above `low` of which this is true, if it is true of all below.
pub(crate) fn quantile(low: f64, below: impl Fn(f64) -> bool) -> f64 {
    let (mut low, mut step) = (low, 1.0);
    while below(low + step) && step < 1e12 {
        step *= 2.0;
    }
    let mut high = low + step;
    for _ in 0..100 {
        let middle = 0.5 * (low + high);
        if middle <= low || middle >= high || high - low < 1e-13 * high.abs() {
            break;
        }
        if below(middle) { low = middle } else { high = middle }
    }
    0.5 * (low + high)
}

/// Random numbers that are the same for the same seed, in every version of the
/// app and on every computer (xoshiro256++, by Blackman and Vigna).
pub struct Random([u64; 4]);

impl Random {
    /// Every stream of a seed has numbers of its own, so that samples can be
    /// drawn at the same time and in any order.
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut state = seed ^ stream.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(17);
        let mut next = || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let z = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        Self(std::array::from_fn(|_| next()))
    }

    fn next(&mut self) -> u64 {
        let s = &mut self.0;
        let out = s[0].wrapping_add(s[3]).rotate_left(23).wrapping_add(s[0]);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        out
    }

    /// A number from 0 to below 1.
    pub fn part(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A whole number below `n`, each as likely as any other.
    pub fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }

    /// Puts things in an order that is as likely as any other.
    pub fn shuffle<T>(&mut self, all: &mut [T]) {
        for i in (1..all.len()).rev() {
            all.swap(i, self.below(i + 1));
        }
    }

    /// Draws as many rows as there are, each as likely as any other every
    /// time, and says how often each of them came.
    pub fn draw(&mut self, rows: usize, counts: &mut Vec<u8>) {
        counts.clear();
        counts.resize(rows, 0);
        let all = rows as u64;
        // Two rows out of every number.
        for _ in 0..rows / 2 {
            let n = self.next();
            for half in [n & 0xffff_ffff, n >> 32] {
                let c = &mut counts[((half * all) >> 32) as usize];
                *c = c.saturating_add(1);
            }
        }
        if rows % 2 == 1 {
            counts[(((self.next() >> 32) * all) >> 32) as usize] += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-10 * b.abs().max(1.0), "{a} isn't {b}");
    }

    #[test]
    fn probabilities_are_those_of_r() {
        near(normal(1.96), 0.9750021048517795);
        near(normal(-5.0), 2.866515718791939e-7);
        near(normal_quantile(0.975), 1.959963984540054);
        near(normal_quantile(0.001), -3.090232306167813);
        near(normal_quantile(0.5), 0.0);
        near(t_both(2.5, 10.0), 0.03144684423660878);
        near(t_both(-1.2, 499.0), 0.2307087493730744);
        near(t_both(0.0, 7.0), 1.0);
        near(t_quantile(0.975, 9999.0), 1.960201263621357);
        near(t_quantile(0.05, 4.0), -2.13184678632665);
        near(chi2_above(3.0, 2.0), 0.2231301601484298);
        near(chi2_above(50.0, 60.0), 0.8178960840225);
        near(chi2_above(0.0, 1.0), 1.0);
        near(chi2_far(10.0, 5.0, 3.0), 0.7172368464311);
        near(chi2_far(200.0, 160.0, 20.0), 0.8417860508575);
        near(chi2_far(85.3, 24.0, 60.5), 0.540754044954);
        near(chi2_far(10.0, 5.0, 0.0), 1.0 - chi2_above(10.0, 5.0));
        assert!(chi2_far(85.3, 24.0, 5000.0) < 1e-100);
        near(range_above(3.5, 3, 10.0), 0.0771033108386614);
        near(range_above(5.0, 10, 60.0), 0.025284219808255126);
        near(range_above(1.2, 5, 4.0), 0.9021621442252858);
        near(range_above(3.3, 4, f64::INFINITY), 0.09053749725185334);
        // R's qtukey stops before it is exact.
        assert!((range_quantile(0.05, 3, 12.0) - 3.772928959408365).abs() < 1e-7 && (range_quantile(0.05, 2, 3.0) - 4.50065872645358).abs() < 1e-3);
        near(range_above(range_quantile(0.05, 3, 12.0), 3, 12.0), 0.05);
        near(t_far(2.0, 10.0, 1.0), 0.807611562530311);
        near(t_far(-1.0, 5.0, -0.5), 0.33346429731300753);
        near(t_far(3.0, 3.0, -1.0), 0.9962769529984603);
        near(t_far(0.5, 100.0, 1.5), 0.1585041196754115);
        near(f_quantile(0.05, 3.0, 20.0), 3.0983912121407795);
        near(f_quantile(0.5, 10.0, 7.0), 1.030356484197971);
    }

    #[test]
    fn shuffling_is_fair() {
        let mut first = [0usize; 4];
        for stream in 0..8000 {
            let mut all = [0, 1, 2, 3];
            Random::new(5, stream).shuffle(&mut all);
            first[all[0]] += 1;
            all.sort_unstable();
            assert_eq!(all, [0, 1, 2, 3]);
        }
        assert!(first.iter().all(|n| n.abs_diff(2000) < 200), "{first:?}");
        let mut r = Random::new(1, 1);
        let mean = (0..10_000).map(|_| r.part()).sum::<f64>() / 10_000.0;
        assert!((mean - 0.5).abs() < 0.01);
    }

    #[test]
    fn draws_are_fair_and_can_be_repeated() {
        let (mut counts, mut again) = (Vec::new(), Vec::new());
        Random::new(7, 3).draw(1001, &mut counts);
        Random::new(7, 3).draw(1001, &mut again);
        assert_eq!(counts, again);
        assert_eq!(counts.iter().map(|c| usize::from(*c)).sum::<usize>(), 1001);
        Random::new(7, 4).draw(1001, &mut again);
        assert_ne!(counts, again);
        // Every row comes as often as the others, in the long run.
        let mut all = [0usize; 10];
        for stream in 0..20_000 {
            Random::new(1, stream).draw(10, &mut counts);
            all.iter_mut().zip(&counts).for_each(|(a, c)| *a += usize::from(*c));
        }
        assert!(all.iter().all(|n| n.abs_diff(20_000) < 600), "{all:?}");
    }
}
