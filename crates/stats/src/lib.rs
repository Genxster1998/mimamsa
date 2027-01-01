//! Mimamsa's statistics. Nothing here draws or knows about the app, and results
//! are the same whatever the computer and the number of its processors.

// `!(x > 0.0)` is meant: what isn't a number doesn't pass either.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod anova;
mod blindfold;
mod bootstrap;
mod cb;
mod chance;
mod components;
mod copula;
mod correlate;
mod crosstab;
mod describe;
mod factors;
mod fimix;
mod fit;
mod groups;
mod gsca;
mod hold;
mod ipma;
mod linear;
mod logistic;
mod matrix;
mod means;
mod necessity;
mod panel;
mod plan;
mod pls;
mod pos;
mod predict;
mod process;
mod ranks;
mod reliability;
mod repeated;
mod sample;
mod table;
mod tetrads;

pub use anova::{AnalyzeVariance, Cell, Distance, Distances, Effect, Marginal, Margins, PostHoc, Squares, Variances, analyze_variance};
pub use blindfold::{Filled, blindfold};
pub use bootstrap::{Bootstrap, Bootstrapped, Exact, Interval, Part, Tested, bootstrap};
pub use cb::{
    Alike, CbEstimate, CbFit, CbFits, CbGroups, CbSem, Change, Contrast, Difference, Effects, Estimated, Estimator, Layout, Level, Mardia, Means, Number, Products, Reason, Relation, Rivals, Role,
    Scale, Scaled, Scaling, Spot, Start, Step, Times, bootstrap_cb, compare_cb, estimate_cb, estimate_cb_groups, factor_scores, invariance,
};
pub use chance::normal_quantile;
pub use components::{Components, components};
pub use copula::{Normality, normality};
pub use correlate::{Correlate, Correlated, Correlation, Correlations, Lacking, correlate};
pub use crosstab::{Agreed, CrossTabulate, Crossed, Fourfold, Strength, cross_tabulate};
pub use describe::{Describe, Described, Descriptions, Shape, Spreading, describe};
pub use factors::{Extraction, FactorFit, Factors, FindFactors, Keep, RANDOM, Rotation, factor_values, find_factors};
pub use fimix::{Criteria, Fimix, Mixture, fimix};
pub use fit::{Fit, fit};
pub use groups::{Between, Compared, Invariance, Multigroup, Permutation, Permuted, T, multigroup, permute};
pub use gsca::{Explained, explained_by};
pub use hold::{Hold, USUAL};
pub use ipma::{Ipma, ipma};
pub use linear::{Checked, Coefficient, Endogenous, Linear, Look, Outlier, Regression, Robust, Tangle, bootstrap_regression, predictions, regress};
pub use logistic::{Logistic, Logit, logistic, probabilities};
pub use matrix::Mat;
pub use means::{CompareMeans, CompareWith, MeansCompared, MeansTested, Side, Size, Tried, compare_means};
pub use necessity::{Ceiling, Condition, Necessities, Necessity, Needed, Scope, Without, necessity};
pub use panel::{Panel, PanelFit, PanelModel, RegressPanel, Time, Varies, regress_panel};
pub use plan::{Conditional, Copula, Focal, Indexed, Moderated, Plan, Product, Weights};
pub use pls::{Estimate, Pls, Scheme, StartingWeight, Units, estimate, scores};
pub use pos::{Pos, Segments, pos};
pub use predict::{Against, Antecedents, Errors, Foretold, ForetoldScore, Predict, Predictions, Versus, akaike_weights, predict, predict_both};
pub use process::{Added, Equation, Held, Index, Metric, Pair, Probe, Probed, Process, Processed, Slope, Way, mean_scores, process};
pub use ranks::{Adjust, Apart, Order, Ranked};
pub use reliability::{Agreement, CheckReliability, Item, Reliability, check_reliability};
pub use repeated::{CompareMeasures, Measured, Measures, Moved, Share, compare_measures};
pub use sample::Sample;
pub use table::{Factor, Table};
pub use tetrads::{INDICATORS, Tetrad, Tetrads, tetrads};
