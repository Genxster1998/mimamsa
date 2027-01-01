//! Principal components of some variables.

use crate::matrix::{Mat, eigen};

#[derive(Clone, Debug, Default)]
pub struct Components {
    /// How much each component explains, in variables. The largest one first.
    pub values: Vec<f64>,
    /// Correlations of the variables (rows) with the components that are kept.
    pub loadings: Mat,
}

impl Components {
    pub fn kept(&self) -> usize {
        self.loadings.columns
    }

    /// What part of a variable the components that are kept explain.
    pub fn explained(&self, variable: usize) -> f64 {
        self.loadings.row(variable).iter().map(|l| l * l).sum()
    }
}

/// From the correlations of some variables. Keeps this many components, or
/// those that explain more than one variable does.
pub fn components(correlations: &Mat, keep: Option<usize>) -> Result<Components, String> {
    let (values, vectors) = eigen(correlations).ok_or("The principal components can't be found.")?;
    // `eigen` has the smallest one first.
    let n = values.len();
    let order: Vec<usize> = (0..n).rev().collect();
    let kept = keep.unwrap_or_else(|| values.iter().filter(|v| **v > 1.0).count()).clamp(1, n);
    let turn = |c: usize| if (0..n).map(|i| vectors[(i, c)]).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
    let loadings = Mat::from_fn(n, kept, |i, c| vectors[(i, order[c])] * values[order[c]].max(0.0).sqrt() * turn(order[c]));
    Ok(Components { values: order.iter().map(|c| values[*c].max(0.0)).collect(), loadings })
}
