//! Linear regression, its bootstrap, and logistic regression.

use mimamsa_data::{Data, Progress, Rows, Scale, Variable};
use mimamsa_report::{About, Report, logistic_report, regression_bootstrap_report, regression_report};
use mimamsa_stats::{Bootstrap, Interval, bootstrap_regression, logistic, predictions, probabilities, regress};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Field, Fits, Kind, LEVEL, Made, Procedure, SEED, TAILS, level, seeded};
use crate::app::Dialog;

pub(crate) use mimamsa_stats::{Logistic, Regression};

const DEPENDENT: Field = Field::new("dependent", "Dependent variable", "What is to be explained.", Kind::Variable(Fits::Numbers, None));
const INDEPENDENT: Field = Field::new("independent", "Independent variables", "What explains it.", Kind::Variables(Fits::Numbers));
const CATEGORIES: Field = Field::new("categories", "Categories", "Variables that explain it with groups, such as a region. Each group is compared with the first one.", Kind::Others(Fits::Groups));
const COPULAS: Field = Field::new(
    "copulas",
    "Gaussian copulas",
    "For independent variables that share causes with the dependent one which the regression lacks (endogeneity). Only for variables that aren't normally distributed.",
    Kind::Among("independent"),
)
.fine();
const INTERCEPT: Field = Field::new("intercept", "Intercept", "Leave it out only if everything has to go through zero.", Kind::Either("Left out", "Included")).fine();

/// The lowest and highest possible answers that are known of these variables.
fn ranges(data: &Data, names: &[String]) -> Vec<(String, [f64; 2])> {
    let of = |v: &Variable| Some((v.name.clone(), [v.min?, v.max?]));
    data.variables.iter().filter(|v| names.contains(&v.name)).filter_map(of).collect()
}

fn named(name: String, label: String) -> Variable {
    Variable { label, scale: Scale::Metric, ..Variable::new(name) }
}

impl Procedure for Regression {
    const NAME: &'static str = "regress";
    const TITLE: &'static str = "Linear regression";
    const ICON: &'static str = "chart-line";
    const ALSO: &'static str = "ols multiple regression least squares predict coefficients beta robust hc3 residuals dummy";
    const DIALOG: Dialog = Dialog::Regress;
    const HINT: &'static str = "Explains a variable by others: how much it changes with each of them while the others stay the same.";
    const ABOUT: &'static str = "Explains one variable by others with a linear regression (OLS): coefficients with standard errors, p values and intervals, standardized coefficients, R², ANOVA, collinearity, tests and charts of the residuals, outliers, and an importance-performance map if the possible answers of the variables are set. Variables with groups, such as a region, go into `categories`. If the residuals spread unevenly, which the results say, use robust standard errors with `errors`. For an outcome with two values, use `regress_logistic`. Keeps the results in the project and opens them; `read_results` gives the numbers. `add_scores_to_data` then saves predictions and residuals.";
    const ADDS: &'static str = "Add predictions and residuals to the data";
    const NEXT: &'static [&'static str] = &["bootstrap_regression"];
    const FIELDS: &'static [Field] = &[
        DEPENDENT,
        INDEPENDENT,
        CATEGORIES,
        Field::new(
            "errors",
            "Standard errors",
            "Robust ones are also right if the residuals spread unevenly. HC3 is the best choice for most samples.",
            Kind::Choice(&[("usual", "Usual"), ("hc0", "Robust (HC0)"), ("hc1", "Robust (HC1)"), ("hc2", "Robust (HC2)"), ("hc3", "Robust (HC3)"), ("hc4", "Robust (HC4)")]),
        ),
        TAILS.fine(),
        LEVEL.fine(),
        COPULAS,
        INTERCEPT,
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        let (found, used) = regress(data, rows, self, progress)?;
        Ok(regression_report(about, self, &found, &used, &ranges(data, &self.independent)))
    }

    fn make(&self, data: &Data, rows: &Rows, progress: &Progress) -> Result<Made, String> {
        let (table, [predicted, left]) = predictions(data, rows, self, progress)?;
        let y = &self.dependent;
        Ok((
            table.used,
            vec![(named(format!("{y} predicted"), format!("What a regression predicts for {y}")), predicted), (named(format!("{y} residual"), format!("What a regression leaves of {y}")), left)],
        ))
    }
}

/// A linear regression that is calculated again with many samples.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct BootstrapRegression {
    /// The variable that is explained.
    dependent: String,
    /// The variables that explain it, as numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    independent: Vec<String>,
    /// Variables that explain it and whose values are groups, such as a region. Each value is compared with the first one, so no dummy variables are needed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    categories: Vec<String>,
    /// Those of `independent` that get a Gaussian copula, because something that the regression lacks may be behind both them and the dependent variable (endogeneity). Only works for variables that are not normally distributed. If the copula, called GC, is significant, the coefficient without it was distorted. If it isn't, leave it out again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    copulas: Vec<String>,
    /// Whether it has an intercept. Nearly always right.
    #[serde(default = "yes")]
    intercept: bool,
    /// How many samples are drawn. 10,000 for final results.
    #[serde(default = "samples")]
    #[schemars(range(min = 100, max = 100000))]
    samples: u32,
    /// How confidence intervals come from the samples.
    #[serde(default)]
    interval: Interval,
    /// Tests in one direction only. For when theory says whether an effect is positive or negative.
    #[serde(default)]
    one_tailed: bool,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    level: f64,
    /// The same seed draws the same samples. Left out, a new one is chosen and noted in the results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seed: Option<u64>,
}

fn yes() -> bool {
    true
}

fn samples() -> u32 {
    Bootstrap::default().samples
}

fn five_percent() -> f64 {
    0.05
}

impl Default for BootstrapRegression {
    fn default() -> Self {
        let Bootstrap { samples, interval, one_tailed, level, .. } = Bootstrap::default();
        Self { dependent: String::new(), independent: Vec::new(), categories: Vec::new(), copulas: Vec::new(), intercept: true, samples, interval, one_tailed, level, seed: None }
    }
}

impl BootstrapRegression {
    fn regression(&self) -> Regression {
        let Self { dependent, independent, categories, copulas, intercept, one_tailed, level, .. } = self.clone();
        Regression { dependent, independent, categories, copulas, intercept, one_tailed, level, ..Regression::default() }
    }
}

impl Procedure for BootstrapRegression {
    const NAME: &'static str = "bootstrap_regression";
    const TITLE: &'static str = "Regression bootstrapping";
    const ICON: &'static str = "dices";
    const ALSO: &'static str = "linear regression confidence intervals resampling significance";
    const DIALOG: Dialog = Dialog::BootstrapRegression;
    const HINT: &'static str = "Calculates a linear regression again with many samples of the rows. Its p values and intervals don't suppose that residuals are normally distributed.";
    const ABOUT: &'static str = "Tests a linear regression without supposing anything about how its residuals are distributed: calculates it again with many samples drawn from the rows, which gives standard errors, t and p values, and confidence intervals for the coefficients, standardized coefficients and R². `regress` gives everything else about a regression.";
    const LONG: bool = true;
    const NEXT: &'static [&'static str] = &["regress"];
    const FIELDS: &'static [Field] = &[
        DEPENDENT,
        INDEPENDENT,
        CATEGORIES,
        Field::new("samples", "Samples", "10,000 for what you publish. With fewer, results change a little from one seed to another.", Kind::Whole { from: 100, to: 100_000, step: 1000.0 }),
        Field::new(
            "interval",
            "Confidence intervals",
            "Percentile is the usual choice. Studentized takes about 50 times as long.",
            Kind::Choice(&[("percentile", "Percentile"), ("studentized", "Studentized"), ("bias_corrected", "Bias-corrected (BCa)")]),
        ),
        TAILS,
        LEVEL,
        SEED.fine(),
        COPULAS,
        INTERCEPT,
    ];

    fn check(&self) -> Result<(), String> {
        self.regression().complete()?;
        level(self.level)?;
        if (100..=100_000).contains(&self.samples) { Ok(()) } else { Err("Draw between 100 and 100,000 samples.".into()) }
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        let how = self.regression();
        let Self { samples, interval, one_tailed, level, seed, .. } = *self;
        let settings = Bootstrap { samples, interval, one_tailed, level, seed, ..Bootstrap::default() };
        let (found, tested) = bootstrap_regression(data, rows, &how, &settings, seeded(seed), progress)?;
        Ok(regression_bootstrap_report(about, &how, &settings, &found, &tested))
    }
}

impl Procedure for Logistic {
    const NAME: &'static str = "regress_logistic";
    const TITLE: &'static str = "Logistic regression";
    const ICON: &'static str = "toggle-right";
    const ALSO: &'static str = "logit binary outcome odds ratio classification roc auc probability";
    const DIALOG: Dialog = Dialog::RegressLogistic;
    const HINT: &'static str = "Explains which of two outcomes happens, such as whether somebody buys, and how likely that is.";
    const ABOUT: &'static str = "Explains an outcome with two values, such as bought or not, by other variables: coefficients with Wald tests, odds ratios, several counterparts of R², how often it predicts the right outcome, and the ROC curve with its area (AUC). `focal` says which value is explained. Variables with groups, such as a region, go into `categories`. Keeps the results in the project and opens them; `read_results` gives the numbers. `add_scores_to_data` then saves the probability of each row.";
    const ADDS: &'static str = "Add probabilities to the data";
    const FIELDS: &'static [Field] = &[
        Field::new("dependent", "Dependent variable", "An outcome with two values.", Kind::Variable(Fits::Groups, None)),
        Field::new("focal", "Value that is explained", "Coefficients say what makes this value more likely.", Kind::Value("dependent", "The higher one")),
        INDEPENDENT,
        CATEGORIES,
        Field::new("cutoff", "Cutoff", "From this probability on, a row is counted as having the value.", Kind::Number { from: 0.01, to: 0.99, step: 0.05 }),
        TAILS.fine(),
        LEVEL.fine(),
        Field::new("iterations", "Most iterations", "It usually needs fewer than 10.", Kind::Whole { from: 1, to: 10_000, step: 10.0 }).fine(),
        Field::new("stop", "Stop at a change below", "It stops once the log-likelihood changes by less than this.", Kind::Power(1, 12)).fine(),
        INTERCEPT,
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)?;
        if !(0.01..=0.99).contains(&self.cutoff) {
            return Err("The cutoff has to be between 0.01 and 0.99.".into());
        }
        if !(1..=10_000).contains(&self.iterations) {
            return Err("The most iterations have to be between 1 and 10,000.".into());
        }
        if (1..=12).contains(&self.stop) { Ok(()) } else { Err("The stop criterion has to be between 1 and 12.".into()) }
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        let (found, _) = logistic(data, rows, self, progress)?;
        Ok(logistic_report(about, self, &found))
    }

    fn make(&self, data: &Data, rows: &Rows, progress: &Progress) -> Result<Made, String> {
        let (table, all) = probabilities(data, rows, self, progress)?;
        let y = &self.dependent;
        Ok((table.used, vec![(named(format!("{y} probability"), format!("What a logistic regression predicts for {y}")), all)]))
    }
}
