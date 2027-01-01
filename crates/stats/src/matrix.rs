//! Small dense matrices: as many rows as a model has indicators at most.

use std::ops::{Index, IndexMut};

use rayon::prelude::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mat {
    pub rows: usize,
    pub columns: usize,
    /// Row after row.
    values: Vec<f64>,
}

impl Index<(usize, usize)> for Mat {
    type Output = f64;

    #[inline]
    fn index(&self, (i, j): (usize, usize)) -> &f64 {
        &self.values[i * self.columns + j]
    }
}

impl IndexMut<(usize, usize)> for Mat {
    #[inline]
    fn index_mut(&mut self, (i, j): (usize, usize)) -> &mut f64 {
        &mut self.values[i * self.columns + j]
    }
}

impl Mat {
    pub fn zeros(rows: usize, columns: usize) -> Self {
        Self { rows, columns, values: vec![0.0; rows * columns] }
    }

    pub fn from_fn(rows: usize, columns: usize, mut of: impl FnMut(usize, usize) -> f64) -> Self {
        let mut values = Vec::with_capacity(rows * columns);
        for i in 0..rows {
            values.extend((0..columns).map(|j| of(i, j)));
        }
        Self { rows, columns, values }
    }

    #[inline]
    pub fn row(&self, i: usize) -> &[f64] {
        &self.values[i * self.columns..][..self.columns]
    }

    #[inline]
    pub fn row_mut(&mut self, i: usize) -> &mut [f64] {
        &mut self.values[i * self.columns..][..self.columns]
    }

    /// All rows, to fill them at the same time.
    pub fn each_row(&mut self) -> rayon::slice::ChunksMut<'_, f64> {
        self.values.par_chunks_mut(self.columns.max(1))
    }

    /// The entries where these rows and these columns meet.
    pub fn pick(&self, rows: &[usize], columns: &[usize]) -> Self {
        Self::from_fn(rows.len(), columns.len(), |i, j| self[(rows[i], columns[j])])
    }

    pub fn turned(&self) -> Self {
        Self::from_fn(self.columns, self.rows, |i, j| self[(j, i)])
    }

    pub fn times(&self, other: &Self) -> Self {
        let mut out = Self::zeros(self.rows, other.columns);
        for i in 0..self.rows {
            for (k, &a) in self.row(i).iter().enumerate() {
                if a != 0.0 {
                    out.row_mut(i).iter_mut().zip(other.row(k)).for_each(|(o, b)| *o += a * b);
                }
            }
        }
        out
    }

    pub fn is_finite(&self) -> bool {
        self.values.iter().all(|v| v.is_finite())
    }

    /// Covariances as correlations. `None` if something doesn't vary.
    pub fn correlations(&self) -> Option<Self> {
        let scale: Vec<f64> = (0..self.rows).map(|i| self[(i, i)].sqrt()).collect();
        if scale.iter().any(|s| !s.is_finite() || *s <= 0.0) {
            return None;
        }
        Some(Self::from_fn(self.rows, self.columns, |i, j| if i == j { 1.0 } else { self[(i, j)] / (scale[i] * scale[j]) }))
    }
}

/// What is left of a variable once those before it are taken out has to be at
/// least this part of it. Below that, it is made up of them.
const LEFT: f64 = 1e-10;

/// A symmetric positive matrix as the product of a triangle with itself.
pub struct Cholesky(Mat);

impl Cholesky {
    /// `None` if a row is made up of others.
    pub fn new(a: &Mat) -> Option<Self> {
        let n = a.rows;
        let mut l = Mat::zeros(n, n);
        for i in 0..n {
            for j in 0..=i {
                let sum: f64 = l.row(i)[..j].iter().zip(&l.row(j)[..j]).map(|(x, y)| x * y).sum();
                let rest = a[(i, j)] - sum;
                if i == j {
                    if !(rest > LEFT * a[(i, i)]) {
                        return None;
                    }
                    l[(i, i)] = rest.sqrt();
                } else {
                    l[(i, j)] = rest / l[(j, j)];
                }
            }
        }
        Some(Self(l))
    }

    /// The first half of solving: `L x = b`.
    pub fn forward(&self, b: &mut [f64]) {
        for i in 0..b.len() {
            let sum: f64 = self.0.row(i)[..i].iter().zip(&*b).map(|(l, x)| l * x).sum();
            b[i] = (b[i] - sum) / self.0[(i, i)];
        }
    }

    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let mut x = b.to_vec();
        self.forward(&mut x);
        for i in (0..x.len()).rev() {
            let sum: f64 = (i + 1..x.len()).map(|k| self.0[(k, i)] * x[k]).sum();
            x[i] = (x[i] - sum) / self.0[(i, i)];
        }
        x
    }

    pub fn inverse(&self) -> Mat {
        let n = self.0.rows;
        let mut out = Mat::zeros(n, n);
        let mut one = vec![0.0; n];
        for i in 0..n {
            one.fill(0.0);
            one[i] = 1.0;
            out.row_mut(i).copy_from_slice(&self.solve(&one));
        }
        out
    }

    pub fn log_determinant(&self) -> f64 {
        2.0 * (0..self.0.rows).map(|i| self.0[(i, i)].ln()).sum::<f64>()
    }

    /// `L⁻¹ A L⁻ᵀ` for a symmetric `A`. Its eigenvalues are those of `A` over
    /// this matrix.
    pub fn over(&self, a: &Mat) -> Mat {
        let half = |m: &Mat| {
            // A row of the result for each row of `m`, which is a column of `mᵀ`.
            let mut out = m.clone();
            (0..m.rows).for_each(|i| self.forward(out.row_mut(i)));
            out.turned()
        };
        half(&half(a))
    }
}

/// The inverse of any square matrix. `None` if it has none.
pub fn inverse(a: &Mat) -> Option<Mat> {
    let n = a.rows;
    let (mut left, mut right) = (a.clone(), Mat::from_fn(n, n, |i, j| if i == j { 1.0 } else { 0.0 }));
    for c in 0..n {
        let best = (c..n).max_by(|x, y| left[(*x, c)].abs().total_cmp(&left[(*y, c)].abs()))?;
        if !(left[(best, c)].abs() > 1e-12) || !left[(best, c)].is_finite() {
            return None;
        }
        for m in [&mut left, &mut right] {
            if best != c {
                (0..n).for_each(|j| m.values.swap(best * n + j, c * n + j));
            }
        }
        let over = 1.0 / left[(c, c)];
        for m in [&mut left, &mut right] {
            m.row_mut(c).iter_mut().for_each(|v| *v *= over);
        }
        for i in (0..n).filter(|i| *i != c) {
            let times = left[(i, c)];
            if times != 0.0 {
                for m in [&mut left, &mut right] {
                    for j in 0..n {
                        let value = m[(c, j)];
                        m[(i, j)] -= times * value;
                    }
                }
            }
        }
    }
    Some(right)
}

/// The eigenvalues of a symmetric matrix in ascending order, and the vectors
/// that belong to them as columns. It is made tridiagonal first and then
/// diagonal (the routines `tred2` and `tql2` of EISPACK).
pub fn eigen(a: &Mat) -> Option<(Vec<f64>, Mat)> {
    let n = a.rows;
    let mut v = a.clone();
    let (mut d, mut e) = (vec![0.0; n], vec![0.0; n]);
    if n == 0 {
        return Some((d, v));
    }
    d.copy_from_slice(v.row(n - 1));
    for i in (1..n).rev() {
        let scale: f64 = d[..i].iter().map(|x| x.abs()).sum();
        let mut h = 0.0;
        if scale == 0.0 {
            e[i] = d[i - 1];
            for j in 0..i {
                d[j] = v[(i - 1, j)];
                v[(i, j)] = 0.0;
                v[(j, i)] = 0.0;
            }
        } else {
            for x in &mut d[..i] {
                *x /= scale;
                h += *x * *x;
            }
            let f = d[i - 1];
            let g = if f > 0.0 { -h.sqrt() } else { h.sqrt() };
            e[i] = scale * g;
            h -= f * g;
            d[i - 1] = f - g;
            e[..i].fill(0.0);
            for j in 0..i {
                let f = d[j];
                v[(j, i)] = f;
                let mut g = e[j] + v[(j, j)] * f;
                for k in j + 1..i {
                    g += v[(k, j)] * d[k];
                    e[k] += v[(k, j)] * f;
                }
                e[j] = g;
            }
            let mut f = 0.0;
            for j in 0..i {
                e[j] /= h;
                f += e[j] * d[j];
            }
            let hh = f / (h + h);
            for j in 0..i {
                e[j] -= hh * d[j];
            }
            for j in 0..i {
                let (f, g) = (d[j], e[j]);
                for k in j..i {
                    v[(k, j)] -= f * e[k] + g * d[k];
                }
                d[j] = v[(i - 1, j)];
                v[(i, j)] = 0.0;
            }
        }
        d[i] = h;
    }
    for i in 0..n - 1 {
        v[(n - 1, i)] = v[(i, i)];
        v[(i, i)] = 1.0;
        let h = d[i + 1];
        if h != 0.0 {
            for k in 0..=i {
                d[k] = v[(k, i + 1)] / h;
            }
            for j in 0..=i {
                let g: f64 = (0..=i).map(|k| v[(k, i + 1)] * v[(k, j)]).sum();
                for k in 0..=i {
                    v[(k, j)] -= g * d[k];
                }
            }
        }
        for k in 0..=i {
            v[(k, i + 1)] = 0.0;
        }
    }
    for j in 0..n {
        d[j] = v[(n - 1, j)];
        v[(n - 1, j)] = 0.0;
    }
    v[(n - 1, n - 1)] = 1.0;

    e.rotate_left(1);
    e[n - 1] = 0.0;
    let (mut f, mut most) = (0.0, 0.0f64);
    for l in 0..n {
        most = most.max(d[l].abs() + e[l].abs());
        let m = (l..n).find(|&m| e[m].abs() <= f64::EPSILON * most)?;
        if m > l {
            let mut tries = 0;
            loop {
                tries += 1;
                if tries > 60 {
                    return None;
                }
                let g = d[l];
                let mut p = (d[l + 1] - g) / (2.0 * e[l]);
                let mut r = p.hypot(1.0);
                if p < 0.0 {
                    r = -r;
                }
                d[l] = e[l] / (p + r);
                d[l + 1] = e[l] * (p + r);
                let dl1 = d[l + 1];
                let h = g - d[l];
                d[l + 2..].iter_mut().for_each(|x| *x -= h);
                f += h;
                p = d[m];
                let (mut c, mut c2, mut c3) = (1.0, 1.0, 1.0);
                let el1 = e[l + 1];
                let (mut s, mut s2) = (0.0, 0.0);
                for i in (l..m).rev() {
                    (c3, c2, s2) = (c2, c, s);
                    let g = c * e[i];
                    let h = c * p;
                    r = p.hypot(e[i]);
                    e[i + 1] = s * r;
                    s = e[i] / r;
                    c = p / r;
                    p = c * d[i] - s * g;
                    d[i + 1] = h + s * (c * g + s * d[i]);
                    for k in 0..n {
                        let h = v[(k, i + 1)];
                        v[(k, i + 1)] = s * v[(k, i)] + c * h;
                        v[(k, i)] = c * v[(k, i)] - s * h;
                    }
                }
                p = -s * s2 * c3 * el1 * e[l] / dl1;
                e[l] = s * p;
                d[l] = c * p;
                if e[l].abs() <= f64::EPSILON * most {
                    break;
                }
            }
        }
        d[l] += f;
        e[l] = 0.0;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| d[*a].total_cmp(&d[*b]));
    Some((order.iter().map(|&i| d[i]).collect(), Mat::from_fn(n, n, |i, j| v[(i, order[j])])))
}

/// A symmetric positive matrix to some power, such as -0.5.
pub fn power(a: &Mat, exponent: f64) -> Option<Mat> {
    let (values, v) = eigen(a)?;
    if values.iter().any(|x| !(*x > LEFT)) {
        return None;
    }
    let scaled = Mat::from_fn(a.rows, a.rows, |i, j| v[(i, j)] * values[j].powf(exponent));
    Some(scaled.times(&v.turned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(n: usize) -> Mat {
        // Correlations that fall off with the distance, and some that are negative.
        // Together they are less than the diagonal, so this is a positive matrix.
        Mat::from_fn(n, n, |i, j| if i == j { 1.0 } else { 0.35f64.powi(i.abs_diff(j) as i32) * if (i + j) % 3 == 0 { -0.5 } else { 0.8 } })
    }

    fn near(a: &Mat, b: &Mat, off: f64) {
        for (i, j) in (0..a.rows).flat_map(|i| (0..a.columns).map(move |j| (i, j))) {
            assert!((a[(i, j)] - b[(i, j)]).abs() < off, "at {i}, {j}: {} and {}", a[(i, j)], b[(i, j)]);
        }
    }

    fn one(n: usize) -> Mat {
        Mat::from_fn(n, n, |i, j| f64::from(i == j))
    }

    #[test]
    fn equations_are_solved() {
        let a = example(9);
        let c = Cholesky::new(&a).unwrap();
        near(&a.times(&c.inverse()), &one(9), 1e-12);
        let x = c.solve(a.row(3));
        assert!(x.iter().enumerate().all(|(i, x)| (x - f64::from(i == 3)).abs() < 1e-12));
        near(&c.over(&a), &one(9), 1e-12);
        let twice = Mat::from_fn(3, 3, |i, j| if i == j || i + j == 1 { 1.0 } else { 0.3 });
        assert!(Cholesky::new(&twice).is_none(), "the second is the same as the first");
        assert!(Cholesky::new(&Mat::from_fn(2, 2, |_, _| f64::NAN)).is_none());
    }

    #[test]
    fn eigenvalues_are_right() {
        for n in [1, 2, 3, 20, 60] {
            let a = example(n);
            let (values, v) = eigen(&a).unwrap();
            near(&v.times(&v.turned()), &one(n), 1e-10);
            near(&Mat::from_fn(n, n, |i, j| v[(i, j)] * values[j]).times(&v.turned()), &a, 1e-10);
            assert!(values.is_sorted());
            let log: f64 = values.iter().map(|x| x.ln()).sum();
            assert!((Cholesky::new(&a).unwrap().log_determinant() - log).abs() < 1e-9);
        }
        assert_eq!(eigen(&one(4)).unwrap().0, [1.0; 4]);
    }

    #[test]
    fn a_root_times_itself_is_the_matrix() {
        let a = example(12);
        let root = power(&a, 0.5).unwrap();
        near(&root.times(&root), &a, 1e-11);
        near(&power(&a, -0.5).unwrap().times(&root), &one(12), 1e-11);
    }
}
