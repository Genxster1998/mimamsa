//! Descriptions, frequencies, crosstabs, correlations and t-tests.

use mimamsa_data::{Data, Progress, Rows, tally};
use mimamsa_report::{About, Counts, Report, correlations_report, crosstab_report, describe_report, frequencies_report, means_report};
use mimamsa_stats::{compare_means, correlate, cross_tabulate, describe};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{ADJUST, Field, Fits, Kind, LEVEL, Procedure, TAILS, level};
use crate::app::Dialog;

pub(crate) use mimamsa_stats::{CompareMeans, Correlate, CrossTabulate, Describe};

impl Procedure for Describe {
    const NAME: &'static str = "summarize_variables";
    const TITLE: &'static str = "Descriptive statistics";
    const ICON: &'static str = "chart-column";
    const ALSO: &'static str = "describe explore mean median quartiles standard deviation skewness kurtosis normality shapiro wilk kolmogorov histogram box plot qq";
    const DIALOG: Dialog = Dialog::SummarizeVariables;
    const HINT: &'static str = "Says where the middle of the answers is, how far they spread, and whether they are normally distributed. In all rows, or for each group.";
    const ABOUT: &'static str = "Describes variables with numbers, in all rows or for each group: mean with its interval, standard deviation, median, quartiles, skewness and kurtosis, tests of a normal distribution (Shapiro–Wilk, Kolmogorov–Smirnov with Lilliefors's correction), histograms, box plots and Q–Q plots. Keeps the results in the project and opens them; `read_results` gives the numbers. For a quick look without keeping anything, use `describe_data`. For how often there is which answer, use `tabulate_values`.";
    const NEXT: &'static [&'static str] = &["compare_means"];
    const FIELDS: &'static [Field] = &[
        Field::new("variables", "Variables", "What is described.", Kind::Variables(Fits::Numbers)),
        Field::new("by", "Groups", "Describes each group of this variable on its own.", Kind::Variable(Fits::Groups, Some("None"))),
        LEVEL.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(describe_report(about, self, &describe(data, rows, self, progress)?))
    }
}

/// The order of the values in a table of frequencies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Order {
    /// From the lowest to the highest, or from A to Z.
    #[default]
    Value,
    /// The most frequent first.
    Count,
}

/// How often there are which values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct Frequencies {
    /// The variables whose values are counted. They can hold numbers or text.
    variables: Vec<String>,
    /// The order of the values.
    #[serde(default)]
    order: Order,
}

/// More different values than this aren't listed.
const VALUES: usize = 200;

impl Procedure for Frequencies {
    const NAME: &'static str = "tabulate_values";
    const TITLE: &'static str = "Frequencies";
    const ICON: &'static str = "list-ordered";
    const ALSO: &'static str = "frequency table counts percent cumulative how often tabulate bar chart";
    const DIALOG: Dialog = Dialog::TabulateValues;
    const HINT: &'static str = "Counts how many rows have which value, with percentages.";
    const ABOUT: &'static str = "Counts how often there is which value of each variable, with percentages of all rows and of those with a value, missing answers, and bar charts. Keeps the results in the project and opens them. For a quick count without keeping anything, use `count_values`. For two variables together, use `cross_tabulate`.";
    const NEXT: &'static [&'static str] = &["cross_tabulate"];
    const FIELDS: &'static [Field] = &[
        Field::new("variables", "Variables", "Whose values are counted.", Kind::Variables(Fits::Any)),
        Field::new("order", "Order", "", Kind::Choice(&[("value", "By value"), ("count", "Most frequent first")])),
    ];

    fn check(&self) -> Result<(), String> {
        if self.variables.is_empty() {
            return Err("Choose at least one variable.".into());
        }
        match self.variables.iter().enumerate().find(|(i, name)| self.variables[..*i].contains(name)) {
            Some((_, name)) => Err(format!("{name} is there twice. Take it out once.")),
            None => Ok(()),
        }
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        progress.begin(self.variables.len() as u64);
        let one = |name: &String| {
            progress.check()?;
            let place = data.find(name)?;
            let known = &data.variables[place];
            let found = tally(data, place, rows, VALUES);
            let answers = data.answers(place);
            let missing = (0..rows.len()).filter(|at| answers.is_missing(rows.at(*at))).count();
            let labels = found.values.iter().map(|v| known.label_of(&v.value).unwrap_or_default().to_string()).collect();
            progress.add(1);
            Ok(Counts { variable: name.clone(), label: known.label.clone(), tally: found, labels, missing })
        };
        let all = self.variables.iter().map(one).collect::<Result<Vec<_>, String>>()?;
        Ok(frequencies_report(about, self.order == Order::Count, rows.len(), &all))
    }
}

impl Procedure for CrossTabulate {
    const NAME: &'static str = "cross_tabulate";
    const TITLE: &'static str = "Crosstabs";
    const ICON: &'static str = "table-2";
    const ALSO: &'static str = "crosstab contingency table chi square fisher exact cramer phi gamma tau odds ratio relative risk kappa mcnemar";
    const DIALOG: Dialog = Dialog::CrossTabulate;
    const HINT: &'static str = "Counts each mix of two variables' values, and tests whether the two have anything to do with each other.";
    const ABOUT: &'static str = "Counts how often each value of one variable comes together with each of another, and tests whether the two have anything to do with each other: percentages, chi² tests, Fisher's exact test, Cramér's V, gamma and tau-b for values with an order, odds ratio and relative risk for two by two, and for variables with the same values Cohen's kappa and McNemar's test. Put what may be the cause into `rows`, and compare the percentages of rows. For means of groups, use `compare_means` or `analyze_variance`.";
    const FIELDS: &'static [Field] = &[
        Field::new("rows", "Rows of the table", "The variable from top to bottom, such as what may be the cause.", Kind::Variable(Fits::Groups, None)),
        Field::new("columns", "Columns of the table", "The variable from left to right, such as the effect.", Kind::Variable(Fits::Groups, None)),
        LEVEL.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(crosstab_report(about, self, &cross_tabulate(data, rows, self, progress)?))
    }
}

impl Procedure for Correlate {
    const NAME: &'static str = "test_correlations";
    const TITLE: &'static str = "Correlations with tests";
    const ICON: &'static str = "chart-scatter";
    const ALSO: &'static str = "correlation pearson spearman kendall tau partial rank p value";
    const DIALOG: Dialog = Dialog::TestCorrelations;
    const HINT: &'static str = "Says how strongly variables go together, and whether that is more than chance. Also with what others explain taken out.";
    const ABOUT: &'static str = "Correlations of variables with p values, intervals and numbers of rows: Pearson, Spearman's rank correlation or Kendall's tau-b, and partial correlations if `beyond` names variables to take into account. P values are adjusted for the number of pairs (Holm) unless `adjust` says otherwise. For a quick look at many variables as a coloured table, use `correlations`.";
    const FIELDS: &'static [Field] = &[
        Field::new("variables", "Variables", "Every two of them are correlated.", Kind::Variables(Fits::Numbers)),
        Field::new(
            "method",
            "Correlation",
            "Pearson for straight lines. Spearman for answers with an order, or with outliers. Kendall for few rows.",
            Kind::Choice(&[("pearson", "Pearson"), ("spearman", "Spearman"), ("kendall", "Kendall")]),
        ),
        Field::new("beyond", "Take into account", "What both share with these is taken out first (partial correlations).", Kind::Others(Fits::Numbers)),
        ADJUST.fine(),
        Field::new("missing", "Missing answers", "", Kind::Choice(&[("pairwise", "Left out pair by pair"), ("listwise", "Rows with any are left out")])).fine(),
        TAILS.fine(),
        LEVEL.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(correlations_report(about, self, &correlate(data, rows, self, progress)?))
    }
}

impl Procedure for CompareMeans {
    const NAME: &'static str = "compare_means";
    const TITLE: &'static str = "T-tests";
    const ICON: &'static str = "scale";
    const ALSO: &'static str = "t-test ttest student welch paired one sample independent mann whitney wilcoxon cohen hedges levene two groups";
    const DIALOG: Dialog = Dialog::CompareMeans;
    const HINT: &'static str = "Tests whether means differ: between two groups, between two measures of the same people, or from a value.";
    const ABOUT: &'static str = "T-tests: whether the means of variables differ between two groups (`against` is groups, with `by`), between two variables of the same rows such as before and after (pairs), or from a value (value). With Welch's and Student's tests, intervals, effect sizes (Cohen's d and Hedges's g), Levene's test, and rank tests for the same question (Mann–Whitney, Wilcoxon). For more than two groups, use `analyze_variance`; for more than two measures of the same rows, `compare_measures`.";
    const NEXT: &'static [&'static str] = &["analyze_variance"];
    const FIELDS: &'static [Field] = &[
        Field::new("against", "Compare", "", Kind::Choice(&[("groups", "Two groups"), ("pairs", "Two variables"), ("value", "With a value")])),
        Field::new("variables", "Variables", "Whose means are compared.", Kind::Variables(Fits::Numbers)),
        Field::new("by", "Groups", "The variable that says which group a row is in.", Kind::Variable(Fits::Groups, None)).when("against", &["groups"]),
        Field::new("first", "First group", "Only needed if there are more than two groups.", Kind::Value("by", "One of the two")).when("against", &["groups"]),
        Field::new("second", "Second group", "The difference is the first group minus this one.", Kind::Value("by", "The other one")).when("against", &["groups"]),
        Field::new("value", "Value", "Such as the middle of the scale.", Kind::Number { from: -1e12, to: 1e12, step: 0.1 }).when("against", &["value"]),
        TAILS.fine(),
        LEVEL.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(means_report(about, self, &compare_means(data, rows, self, progress)?))
    }
}
