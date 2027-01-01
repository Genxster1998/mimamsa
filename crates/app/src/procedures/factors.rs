//! Factor analysis and reliability.

use mimamsa_data::{Data, Progress, Rows, Scale, Variable};
use mimamsa_report::{About, Report, factors_report, reliability_report};
use mimamsa_stats::{Extraction, check_reliability, factor_values, find_factors};

use super::{Field, Fits, Kind, LEVEL, Made, Procedure, level};
use crate::app::Dialog;

pub(crate) use mimamsa_stats::{CheckReliability, FindFactors};

impl Procedure for FindFactors {
    const NAME: &'static str = "find_factors";
    const TITLE: &'static str = "Factor analysis";
    const ICON: &'static str = "shapes";
    const ALSO: &'static str = "exploratory factor analysis efa pca principal components axis maximum likelihood varimax promax oblimin rotation kmo bartlett parallel scree loadings";
    const DIALOG: Dialog = Dialog::FindFactors;
    const HINT: &'static str = "Finds the few things that many variables have in common, and which variable belongs to which of them.";
    const ABOUT: &'static str = "Exploratory factor analysis (EFA) or principal components (PCA): finds out how many factors some variables have in common (parallel analysis with random data), and which variable loads on which. With rotation, KMO, Bartlett's test, communalities, fit for maximum likelihood, and score weights. `add_scores_to_data` then saves the score of each row on each factor. To test factors that you already expect, draw a measurement model instead and use `estimate_cbsem`.";
    const ADDS: &'static str = "Add scores to the data";
    const NEXT: &'static [&'static str] = &["check_reliability"];
    const FIELDS: &'static [Field] = &[
        Field::new("variables", "Variables", "At least three for each factor that you expect.", Kind::Variables(Fits::Numbers)),
        Field::new(
            "extraction",
            "Method",
            "Principal axis suits most surveys. Maximum likelihood adds a test. Components only sum variables up.",
            Kind::Choice(&[("principal_axis", "Principal axis"), ("maximum_likelihood", "Maximum likelihood"), ("components", "Principal components")]),
        ),
        Field::new(
            "rotation",
            "Rotation",
            "Oblimin and promax let factors go together, as they mostly do.",
            Kind::Choice(&[("oblimin", "Direct oblimin"), ("promax", "Promax"), ("varimax", "Varimax"), ("quartimax", "Quartimax"), ("none", "None")]),
        ),
        Field::new(
            "keep",
            "Number of factors",
            "Parallel analysis keeps those that explain more than in random data.",
            Kind::Choice(&[("parallel", "Parallel analysis"), ("kaiser", "Eigenvalues above 1"), ("fixed", "This many")]),
        ),
        Field::new("number", "How many", "", Kind::Whole { from: 1, to: 50, step: 1.0 }).when("keep", &["fixed"]),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(factors_report(about, self, &find_factors(data, rows, self, progress)?))
    }

    fn make(&self, data: &Data, rows: &Rows, progress: &Progress) -> Result<Made, String> {
        let (used, scores) = factor_values(data, rows, self, progress)?;
        let one = if self.extraction == Extraction::Components { "Component" } else { "Factor" };
        let named = |(i, values)| {
            let label = format!(
                "Scores on {} {} of {}",
                one.to_lowercase(),
                i + 1,
                if self.variables.len() > 4 { format!("{} variables", self.variables.len()) } else { mimamsa_data::listed(&self.variables) }
            );
            (Variable { label, scale: Scale::Metric, ..Variable::new(format!("{one} {}", i + 1)) }, values)
        };
        Ok((used, scores.into_iter().enumerate().map(named).collect()))
    }
}

impl Procedure for CheckReliability {
    const NAME: &'static str = "check_reliability";
    const TITLE: &'static str = "Reliability";
    const ICON: &'static str = "ruler";
    const ALSO: &'static str = "cronbach alpha mcdonald omega guttman split half item total internal consistency icc intraclass correlation raters agreement scale";
    const DIALOG: Dialog = Dialog::CheckReliability;
    const HINT: &'static str = "Says whether some questions measure the same thing, so that their sum or mean can be one scale. Also how far raters agree.";
    const ABOUT: &'static str = "Whether some variables measure the same thing, so that their sum or mean can be used as one scale: Cronbach's alpha with its interval, McDonald's omega, Guttman's lambda 2, split half, how well each variable fits the others, and alpha without it. If the variables are ratings of the same things by several raters, the intraclass correlations (ICC) say how far these agree. Questions that were asked the other way round have to be reversed first (`reverse_variables`). `combine_variables` makes a scale of them.";
    const FIELDS: &'static [Field] = &[Field::new("variables", "Variables", "The questions of one scale.", Kind::Variables(Fits::Numbers)), LEVEL.fine()];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(reliability_report(about, self, &check_reliability(data, rows, self, progress)?))
    }
}
