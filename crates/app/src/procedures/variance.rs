//! Analyses of variance, of groups and of repeated measures.

use mimamsa_data::{Data, Progress, Rows};
use mimamsa_report::{About, Report, measures_report, variance_report};
use mimamsa_stats::{analyze_variance, compare_measures};

use super::{ADJUST, Field, Fits, Kind, LEVEL, Procedure, level};
use crate::app::Dialog;

pub(crate) use mimamsa_stats::{AnalyzeVariance, CompareMeasures};

impl Procedure for AnalyzeVariance {
    const NAME: &'static str = "analyze_variance";
    const TITLE: &'static str = "Analysis of variance (ANOVA)";
    const ICON: &'static str = "chart-no-axes-column";
    const ALSO: &'static str = "anova ancova factorial two-way tukey games howell bonferroni scheffe post hoc kruskal wallis welch levene eta omega marginal means";
    const DIALOG: Dialog = Dialog::AnalyzeVariance;
    const HINT: &'static str = "Tests whether the means of several groups differ, and which ones do. Also for groups of several kinds at once, and with other variables held constant.";
    const ABOUT: &'static str = "Analysis of variance: whether the mean of a variable differs between the groups of one or more factors, with interactions, and with covariates held constant (ANCOVA). Gives the ANOVA table with eta² and omega², estimated marginal means, comparisons two by two (Tukey, Games–Howell, Holm, Bonferroni, Scheffé), and for one factor also Welch's, Brown–Forsythe's and the Kruskal–Wallis test. If Levene's test says that groups spread unevenly, set `post_hoc` to games_howell. For measures of the same rows, such as before and after, use `compare_measures`.";
    const FIELDS: &'static [Field] = &[
        Field::new("dependent", "Dependent variable", "Whose means are compared.", Kind::Variable(Fits::Numbers, None)),
        Field::new("factors", "Factors", "Variables whose values are the groups.", Kind::Others(Fits::Groups)),
        Field::new("covariates", "Covariates", "Variables with numbers that are held constant.", Kind::Others(Fits::Numbers)),
        Field::new(
            "post_hoc",
            "Comparisons",
            "How groups are compared two by two. Games–Howell if they don't spread alike.",
            Kind::Choice(&[("tukey", "Tukey"), ("games_howell", "Games–Howell"), ("holm", "Holm"), ("bonferroni", "Bonferroni"), ("scheffe", "Scheffé"), ("unadjusted", "Not adjusted (LSD)")]),
        ),
        Field::new("interactions", "Interactions", "Whether the effect of a factor may depend on the others.", Kind::Either("Left out", "Included")).fine(),
        Field::new(
            "squares",
            "Sums of squares",
            "Only matters if groups have different sizes. Type III is what SPSS does.",
            Kind::Choice(&[("third", "Type III"), ("second", "Type II"), ("first", "Type I")]),
        )
        .fine(),
        LEVEL.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(variance_report(about, self, &analyze_variance(data, rows, self, progress)?))
    }
}

impl Procedure for CompareMeasures {
    const NAME: &'static str = "compare_measures";
    const TITLE: &'static str = "Repeated measures";
    const ICON: &'static str = "repeat";
    const ALSO: &'static str = "repeated measures anova mixed within between friedman mauchly sphericity greenhouse geisser before after time";
    const DIALOG: Dialog = Dialog::CompareMeasures;
    const HINT: &'static str = "Tests whether several measures of the same people differ, such as before, after and a year later. And whether they change differently from group to group.";
    const ABOUT: &'static str = "Analysis of variance with repeated measures: whether the means of several variables of the same rows differ, such as the same question asked before, after and a year later, and with `by`, whether they change differently from group to group (mixed ANOVA). Gives p values corrected for sphericity, comparisons two by two, and Friedman's test. The measures have to be on the same scale. For two measures, `compare_means` with pairs says more.";
    const FIELDS: &'static [Field] = &[
        Field::new("variables", "Measures", "The variables with the measures, in their order.", Kind::Variables(Fits::Numbers)),
        Field::new("by", "Groups", "Whether measures change differently in the groups of this variable.", Kind::Variable(Fits::Groups, Some("None"))),
        ADJUST.fine(),
        LEVEL.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(measures_report(about, self, &compare_measures(data, rows, self, progress)?))
    }
}
