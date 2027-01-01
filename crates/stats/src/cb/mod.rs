//! Covariance-based structural equation models: the numbers of a model are
//! chosen so that the covariances it implies come as close as possible to those
//! of the answers. What counts as close depends on the estimator, of which
//! maximum likelihood is the usual one.
//!
//! Conventions are those of lavaan, which SmartPLS follows too: covariances
//! over all rows for maximum likelihood and over one less for least squares,
//! and standard errors from the expected information.

mod again;
mod alike;
mod core;
mod fit;
mod layout;
mod product;
mod results;
mod solve;
mod start;
mod versus;
mod weigh;

use mimamsa_data::Gaps;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use again::bootstrap_cb;
pub use alike::{Alike, Level};
pub use fit::{CbFit, CbFits, Change, Difference, Mardia, Reason, Scaled, Scaling};
pub use layout::{Layout, Number, Role, Spot};
pub use product::{Products, Times};
pub use results::{CbEstimate, CbGroups, Contrast, Effects, Estimated, estimate_cb, estimate_cb_groups, factor_scores};
pub use versus::{Relation, Rivals, Step, compare_cb, invariance};

/// What counts as close, and how sure the results are said to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Estimator {
    /// Maximum likelihood. The usual choice. Supposes that answers are normally distributed.
    #[default]
    Ml,
    /// Maximum likelihood with standard errors and a chi-square (Satorra-Bentler) that allow for answers that aren't normally distributed.
    Mlm,
    /// The same with a chi-square whose mean and variance are adjusted by scaling and shifting it.
    Mlmv,
    /// The same with a chi-square whose mean and variance are adjusted by scaling it and its degrees of freedom (Satterthwaite).
    Mlmvs,
    /// Maximum likelihood with standard errors by Huber and White and a chi-square by Yuan and Bentler. Also allows for answers that aren't normally distributed.
    Mlr,
    /// Generalized least squares. Supposes normally distributed answers, as maximum likelihood does.
    Gls,
    /// Unweighted least squares. Supposes nothing about how answers are distributed. Depends on the units of the indicators.
    Uls,
    /// Diagonally weighted least squares: each covariance counts as much as it is sure.
    Dwls,
    /// Weighted least squares, free of any distribution (ADF). Needs thousands of rows.
    Wls,
}

impl Estimator {
    pub const ALL: [Self; 9] = [Self::Ml, Self::Mlm, Self::Mlmv, Self::Mlmvs, Self::Mlr, Self::Gls, Self::Uls, Self::Dwls, Self::Wls];

    pub fn short(self) -> &'static str {
        match self {
            Self::Ml => "ML",
            Self::Mlm => "MLM",
            Self::Mlmv => "MLMV",
            Self::Mlmvs => "MLMVS",
            Self::Mlr => "MLR",
            Self::Gls => "GLS",
            Self::Uls => "ULS",
            Self::Dwls => "DWLS",
            Self::Wls => "WLS",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ml => "Maximum likelihood (ML)",
            Self::Mlm => "ML, robust: Satorra-Bentler (MLM)",
            Self::Mlmv => "ML, robust: scaled and shifted (MLMV)",
            Self::Mlmvs => "ML, robust: mean and variance adjusted (MLMVS)",
            Self::Mlr => "ML, robust: Yuan-Bentler (MLR)",
            Self::Gls => "Generalized least squares (GLS)",
            Self::Uls => "Unweighted least squares (ULS)",
            Self::Dwls => "Diagonally weighted least squares (DWLS)",
            Self::Wls => "Weighted least squares (WLS, ADF)",
        }
    }

    /// Whether the numbers are those of maximum likelihood.
    pub fn is_likelihood(self) -> bool {
        matches!(self, Self::Ml | Self::Mlm | Self::Mlmv | Self::Mlmvs | Self::Mlr)
    }

    /// Whether chi-square is scaled by how the answers are distributed.
    pub fn is_scaled(self) -> bool {
        !matches!(self, Self::Ml | Self::Gls | Self::Wls)
    }

    /// Whether how the answers vary from row to row matters, and not only
    /// their covariances.
    pub fn needs_rows(self) -> bool {
        !matches!(self, Self::Ml | Self::Gls)
    }
}

/// What gives a construct a scale of its own, as it has none by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    /// The loading of its first indicator is 1. The usual choice.
    #[default]
    Indicator,
    /// Its variance, or what paths leave unexplained of it, is 1.
    Variance,
}

impl Scale {
    pub const ALL: [Self; 2] = [Self::Indicator, Self::Variance];

    pub fn name(self) -> &'static str {
        match self {
            Self::Indicator => "First loading is 1",
            Self::Variance => "Variance is 1",
        }
    }
}

/// Which means are part of the model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Means {
    /// None. The usual choice.
    #[default]
    None,
    /// Each indicator has an intercept. Constructs have a mean of 0.
    Indicators,
    /// Each construct has a mean. Indicators have an intercept of 0. For growth models.
    Constructs,
    /// Both. Constraints have to fix enough of them.
    Both,
}

impl Means {
    pub const ALL: [Self; 4] = [Self::None, Self::Indicators, Self::Constructs, Self::Both];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Indicators => "Intercepts of indicators",
            Self::Constructs => "Means of constructs",
            Self::Both => "Both, as constrained",
        }
    }
}

/// Where the estimation begins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// From what the covariances suggest. The usual choice.
    #[default]
    Data,
    /// Loadings and variances at 1, paths and covariances at 0.
    OneZero,
}

impl Start {
    pub const ALL: [Self; 2] = [Self::Data, Self::OneZero];

    pub fn name(self) -> &'static str {
        match self {
            Self::Data => "From the data",
            Self::OneZero => "Ones and zeros",
        }
    }
}

/// How a covariance-based model is estimated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CbSem {
    /// What counts as close to the data.
    pub estimator: Estimator,
    /// Estimates only how well the indicators measure the constructs (confirmatory factor analysis): paths are left out, and all constructs covary.
    pub measurement_only: bool,
    /// What gives constructs a scale.
    pub scale: Scale,
    /// Lets constructs that no path leads to covary, even where that isn't drawn.
    pub correlate_exogenous: bool,
    /// Lets the indicators of a formative construct covary.
    pub correlate_formative: bool,
    /// How indicators are multiplied, for moderators and quadratic effects.
    pub products: Products,
    /// Multiplies the first indicator of one construct with the first of the other, the second with the second, and so on, and not each with each.
    pub matched_products: bool,
    /// Lets the errors of products covary that have an indicator in common.
    pub correlate_products: bool,
    /// Which means are part of the model.
    pub means: Means,
    /// Where the estimation begins.
    pub start: Start,
    /// The most rounds that the estimation may take.
    #[schemars(range(min = 1, max = 100000))]
    pub iterations: u32,
    /// The estimation stops once the numbers change by less than 10 to the power of minus this, compared with how sure they are.
    #[schemars(range(min = 3, max = 10))]
    pub stop: u32,
    /// Modification indices are listed from this size. 3.84 is significant at 5%.
    #[schemars(range(min = 0.0))]
    pub changes_from: f64,
    /// What to do where answers are missing.
    pub missing: Gaps,
}

impl Default for CbSem {
    fn default() -> Self {
        Self {
            estimator: Estimator::Ml,
            measurement_only: false,
            scale: Scale::Indicator,
            correlate_exogenous: true,
            correlate_formative: true,
            products: Products::DoubleMeanCentering,
            matched_products: false,
            correlate_products: true,
            means: Means::None,
            start: Start::Data,
            iterations: 1000,
            stop: 7,
            changes_from: 3.84,
            missing: Gaps::Mean,
        }
    }
}
