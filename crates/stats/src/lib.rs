//! Mimamsa's statistics. Nothing here draws or knows about the app, and results
//! are the same whatever the computer and the number of its processors.

// `!(x > 0.0)` is meant: what isn't a number doesn't pass either.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod bootstrap;
mod cb;
mod chance;
mod fit;
mod matrix;
mod plan;
mod pls;
mod sample;

pub use bootstrap::{Bootstrap, Bootstrapped, Exact, Interval, Part, Tested, bootstrap};
pub use cb::{CbEstimate, CbFit, CbSem, Change, Effects, Estimated, Layout, Mardia, Means, Number, Reason, Role, Scale, Spot, Start, bootstrap_cb, estimate_cb, factor_scores};
pub use fit::{Fit, fit};
pub use matrix::Mat;
pub use plan::{Moderated, Plan, Product, Weights};
pub use pls::{Estimate, Pls, Scheme, Units, estimate, scores};
pub use sample::Sample;
