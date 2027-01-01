//! Regressions of panel data.

use mimamsa_data::{Data, Progress, Rows};
use mimamsa_report::{About, Report, panel_report};
use mimamsa_stats::regress_panel;

use super::{Field, Fits, Kind, LEVEL, Procedure, TAILS, level};
use crate::app::Dialog;

pub(crate) use mimamsa_stats::RegressPanel;

impl Procedure for RegressPanel {
    const NAME: &'static str = "regress_panel";
    const TITLE: &'static str = "Panel regression";
    const ICON: &'static str = "layers";
    const ALSO: &'static str = "panel longitudinal fixed effects random effects hausman within between pooled first differences clustered xtreg breusch pagan time series cross section";
    const DIALOG: Dialog = Dialog::RegressPanel;
    const HINT: &'static str = "Explains a variable when the same people, companies or countries were seen several times. The data need a row for each of them and each time.";
    const ABOUT: &'static str = "Regression of panel data, where the same units (people, companies, countries) were seen at several times, with one row for each unit and time: fixed effects, also of times, random effects, pooled, between units and first differences. Gives the chosen model in full, all others next to it, standard errors clustered by unit, and the tests that help to choose: F, Breusch–Pagan, Hausman and Wooldridge's test of serial correlation. Start with fixed effects; if Hausman's test isn't significant, random effects are more precise and can tell effects of what never changes.";
    const FIELDS: &'static [Field] = &[
        Field::new("unit", "Units", "Says whom a row is about, such as a company.", Kind::Variable(Fits::Any, None)),
        Field::new("time", "Times", "Says when, such as a year.", Kind::Variable(Fits::Any, None)),
        Field::new("dependent", "Dependent variable", "What is to be explained.", Kind::Variable(Fits::Numbers, None)),
        Field::new("independent", "Independent variables", "What explains it.", Kind::Variables(Fits::Numbers)),
        Field::new("categories", "Categories", "Variables that explain it with groups. Each group is compared with the first one.", Kind::Others(Fits::Groups)),
        Field::new(
            "model",
            "Model",
            "Fixed effects are the safe choice. All others are shown next to it.",
            Kind::Choice(&[
                ("fixed", "Fixed effects"),
                ("fixed_both", "Fixed effects of units and times"),
                ("random", "Random effects"),
                ("pooled", "Pooled"),
                ("between", "Between units"),
                ("differences", "First differences"),
            ]),
        ),
        Field::new("clustered", "Standard errors", "Clustered ones are also right if the rows of a unit resemble each other.", Kind::Either("Usual", "Clustered by unit")).fine(),
        TAILS.fine(),
        LEVEL.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        level(self.level)
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        Ok(panel_report(about, self, &regress_panel(data, rows, self, progress)?))
    }
}
