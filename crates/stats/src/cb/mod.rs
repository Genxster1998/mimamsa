//! Covariance-based structural equation models, estimated by maximum
//! likelihood: the numbers of a model are chosen so that the covariances it
//! implies come as close as possible to those of the answers.
//!
//! Conventions are those of lavaan, which SmartPLS follows too: covariances
//! over all rows (not one less), and standard errors from the expected
//! information.

mod again;
mod fit;
mod layout;
mod results;
mod solve;
mod start;

use mimamsa_data::Gaps;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use again::bootstrap_cb;
pub use fit::{CbFit, Change, Mardia, Reason};
pub use layout::{Layout, Number, Role, Spot};
pub use results::{CbEstimate, Effects, Estimated, estimate_cb, factor_scores};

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
    /// Estimates only how well the indicators measure the constructs (confirmatory factor analysis): paths are left out, and all constructs covary.
    pub measurement_only: bool,
    /// What gives constructs a scale.
    pub scale: Scale,
    /// Lets constructs that no path leads to covary, even where that isn't drawn.
    pub correlate_exogenous: bool,
    /// Lets the indicators of a formative construct covary.
    pub correlate_formative: bool,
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
            measurement_only: false,
            scale: Scale::Indicator,
            correlate_exogenous: true,
            correlate_formative: true,
            means: Means::None,
            start: Start::Data,
            iterations: 1000,
            stop: 7,
            changes_from: 3.84,
            missing: Gaps::Mean,
        }
    }
}
