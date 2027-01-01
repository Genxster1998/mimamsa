//! Necessary condition analysis.

use mimamsa_data::{Data, Progress, Rows};
use mimamsa_report::{About, Report, necessity_report};
use mimamsa_stats::necessity;

use super::{Field, Fits, Kind, LEVEL, Procedure, SEED, seeded};
use crate::app::Dialog;

pub(crate) use mimamsa_stats::Necessity;

impl Procedure for Necessity {
    const NAME: &'static str = "find_necessary_conditions";
    const TITLE: &'static str = "Necessary conditions (NCA)";
    const ICON: &'static str = "key-round";
    const ALSO: &'static str = "necessary condition analysis nca ceiling line bottleneck ce-fdh cr-fdh esse must-have";
    const DIALOG: Dialog = Dialog::FindNecessaryConditions;
    const HINT: &'static str = "Finds what an outcome can't do without. A necessary condition has to be there: more of something else doesn't make up for it.";
    const ABOUT: &'static str = "Finds out which conditions an outcome can't do without (necessary condition analysis, NCA): effect sizes with CE-FDH and CR-FDH ceiling lines and p values from a permutation test, bottleneck tables that say how much of each condition is needed for a level of the outcome, and how sensitive that is to extreme rows (NCA-ESSE). A regression says what raises an outcome on average; this says what it must have. To use it with constructs of a PLS-SEM model, first save their scores with `add_scores_to_data`, and then give these here. Needs theory: an empty corner alone doesn't make a condition necessary.";
    const LONG: bool = true;
    const FIELDS: &'static [Field] = &[
        Field::new("dependent", "Outcome", "What can't be high without the conditions.", Kind::Variable(Fits::Numbers, None)),
        Field::new("independent", "Conditions", "What may be necessary for it.", Kind::Variables(Fits::Numbers)),
        Field::new("permutations", "Permutations", "How often the outcome is shuffled for the p values. 10,000 for what you publish, 0 for none.", Kind::Whole { from: 0, to: 100_000, step: 1000.0 }),
        Field::new("steps", "Steps of the bottleneck tables", "10 gives steps of 10% of the outcome.", Kind::Whole { from: 2, to: 100, step: 5.0 }),
        Field::new(
            "scope",
            "Scope",
            "Which values there could be. Possible answers are set for each variable of the data.",
            Kind::Choice(&[("observed", "Answers that were given"), ("possible", "Possible answers")]),
        )
        .fine(),
        LEVEL.fine(),
        SEED.fine(),
    ];

    fn check(&self) -> Result<(), String> {
        self.complete()?;
        if !(0.001..=0.5).contains(&self.level) {
            return Err("The significance level has to be between 0.001 and 0.5.".into());
        }
        if !(2..=100).contains(&self.steps) {
            return Err("The outcome can have from 2 to 100 steps.".into());
        }
        if self.permutations <= 100_000 { Ok(()) } else { Err("There can be up to 100,000 permutations.".into()) }
    }

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String> {
        let found = necessity(data, rows, self, seeded(self.seed), progress)?;
        Ok(necessity_report(about, self, &found))
    }
}
