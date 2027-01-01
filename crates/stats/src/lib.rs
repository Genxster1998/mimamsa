//! Mimamsa's statistics. Nothing here draws or knows about the app, and results
//! are the same whatever the computer and the number of its processors.

// `!(x > 0.0)` is meant: what isn't a number doesn't pass either.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod blindfold;
mod bootstrap;
mod cb;
mod chance;
mod components;
mod copula;
mod fimix;
mod fit;
mod groups;
mod gsca;
mod ipma;
mod linear;
mod logistic;
mod matrix;
mod necessity;
mod plan;
mod pls;
mod pos;
mod predict;
mod process;
mod sample;
mod table;
mod tetrads;

pub use blindfold::{Filled, blindfold};
pub use bootstrap::{Bootstrap, Bootstrapped, Exact, Interval, Part, Tested, bootstrap};
pub use cb::{
    Alike, CbEstimate, CbFit, CbFits, CbGroups, CbSem, Change, Contrast, Difference, Effects, Estimated, Estimator, Layout, Level, Mardia, Means, Number, Products, Reason, Relation, Rivals, Role,
    Scale, Scaled, Scaling, Spot, Start, Step, Times, bootstrap_cb, compare_cb, estimate_cb, estimate_cb_groups, factor_scores, invariance,
};
pub use chance::normal_quantile;
pub use components::{Components, components};
pub use copula::{Normality, normality};
pub use fimix::{Criteria, Fimix, Mixture, fimix};
pub use fit::{Fit, fit};
pub use groups::{Between, Compared, Invariance, Multigroup, Permutation, Permuted, T, multigroup, permute};
pub use gsca::{Explained, explained_by};
pub use ipma::{Ipma, ipma};
pub use linear::{Checked, Coefficient, Linear, Look, Outlier, Regression, Robust, Tangle, bootstrap_regression, predictions, regress};
pub use logistic::{Logistic, Logit, logistic, probabilities};
pub use matrix::Mat;
pub use necessity::{Ceiling, Condition, Necessities, Necessity, Needed, Scope, Without, necessity};
pub use plan::{Copula, Moderated, Plan, Product, Weights};
pub use pls::{Estimate, Pls, Scheme, Units, estimate, scores};
pub use pos::{Pos, Segments, pos};
pub use predict::{Against, Errors, Foretold, ForetoldScore, Predict, Predictions, Versus, akaike_weights, predict, predict_both};
pub use process::{Added, Equation, Held, Index, Metric, Pair, Probe, Probed, Process, Processed, Slope, Way, mean_scores, process};
pub use sample::Sample;
pub use table::{Factor, Table};
pub use tetrads::{INDICATORS, Tetrad, Tetrads, tetrads};
