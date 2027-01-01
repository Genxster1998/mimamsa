//! How well a PLS-SEM model predicts, and which of two models is the better one.

use mimamsa_data::{count, grouped};
use mimamsa_model::Model;
use mimamsa_stats::{Against, Antecedents, Errors, Estimate, Plan, Pls, Predict, Predictions, Sample, Versus, akaike_weights};

use crate::parts::{About, QUALITY, RESULTS, bars, details, finished, mark, missing, plain, row, section, table};
use crate::pls::Made;
use crate::{Cell, Column, Mark, Marks, Report, Row, Rule, Table};

const LEVEL: f64 = 0.05;

fn settings_of(settings: &Predict, seed: u64, how: &Pls) -> Vec<(&'static str, String)> {
    let mut all = plain(how);
    all.extend([("Predicted from", settings.antecedents.name().into()), ("Folds", settings.folds.to_string()), ("Repetitions", grouped(settings.repeats as usize)), ("Seed", seed.to_string())]);
    all
}

/// Two average losses and the test of whether they are the same.
fn compared(title: &str, names: [&str; 2], rows: impl IntoIterator<Item = (String, Against)>) -> Table {
    let columns = vec![
        Column::new(format!("Average loss, {}", names[0])),
        Column::new(format!("Average loss, {}", names[1])),
        Column::with("Difference", Rule::Below),
        Column::new("T statistics"),
        Column::with("P values", Rule::P(LEVEL)),
    ];
    table(title, "Construct", columns, rows.into_iter().map(|(name, a)| row(name, [a.loss, a.other, a.difference, a.t, a.p])).collect())
}

/// The names of some constructs, and of what comes behind them.
fn with_overall(names: impl IntoIterator<Item = String>) -> impl Iterator<Item = String> {
    names.into_iter().chain(["Overall".into()])
}

/// How well the model predicts the answers of people it wasn't estimated from.
#[allow(clippy::too_many_arguments)]
pub fn predict_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, settings: &Predict, e: &Estimate, p: &Predictions) -> Report {
    let m = Made { plan, model, e };
    let name = |v: usize| plan.variables[v].clone();
    let linear = p.items.iter().any(|i| i.lm.rmse.is_finite());
    let mut sections = Vec::new();

    let causes = match settings.antecedents {
        Antecedents::Earliest => "that no path leads to",
        Antecedents::Direct => "right before its own",
    };
    let mut s = section(
        RESULTS,
        "Indicator predictions",
        &format!(
            "How far off the model is when it predicts answers of people it was not estimated from (PLSpredict). With a Q²predict above 0, it is better than the average answer. Then compare its errors with those of a linear model (LM) that regresses each indicator on all indicators of the constructs {causes}. Use RMSE, or MAE if the errors are far from being evenly spread around zero."
        ),
    );
    let mut columns = vec![Column::with("Q²predict", Rule::Above), Column::new("PLS-SEM RMSE"), Column::new("PLS-SEM MAE")];
    if linear {
        columns.extend(["LM RMSE", "LM MAE"].map(Column::new));
        columns.extend(["PLS-SEM less LM, RMSE", "PLS-SEM less LM, MAE"].map(|t| Column::with(t, Rule::Below)));
    }
    let rows = p.items.iter().map(|i| {
        let lm = if linear { vec![i.lm.rmse, i.lm.mae, i.pls.rmse - i.lm.rmse, i.pls.mae - i.lm.mae] } else { Vec::new() };
        row(name(i.variable), [i.q2, i.pls.rmse, i.pls.mae].into_iter().chain(lm))
    });
    s.tables.push(table("Errors of predictions", "Indicator", columns, rows.collect()));
    if linear {
        let rows = p.constructs.iter().map(|c| {
            let own: Vec<_> = p.items.iter().filter(|i| i.construct == *c).collect();
            let better = own.iter().filter(|i| i.pls.rmse < i.lm.rmse).count();
            let power = if own.iter().all(|i| i.q2 <= 0.0) {
                "None: not better than the average answer"
            } else if better == own.len() {
                "High"
            } else if 2 * better >= own.len() {
                "Medium"
            } else if better > 0 {
                "Low"
            } else {
                "None: the linear model is better"
            };
            Row { name: plan.names[*c].clone(), cells: vec![Cell::number(own.len() as f64), Cell::number(better as f64), Cell::text(power)] }
        });
        let columns = vec![Column::whole("Indicators"), Column::whole("Better than LM (RMSE)"), Column::new("Predictive power")];
        s.tables.push(table("Predictive power", "Construct", columns, rows.collect()));
    }
    let of = |e: Errors| [e.rmse, e.mae, e.mape];
    let mut columns: Vec<Column> = ["PLS-SEM RMSE", "PLS-SEM MAE", "PLS-SEM MAPE (%)", "Average answer RMSE", "Average answer MAE", "Average answer MAPE (%)"].map(Column::new).to_vec();
    if linear {
        columns.extend(["LM RMSE", "LM MAE", "LM MAPE (%)"].map(Column::new));
    }
    let rows = p.items.iter().map(|i| row(name(i.variable), of(i.pls).into_iter().chain(of(i.mean)).chain(if linear { of(i.lm).to_vec() } else { Vec::new() })));
    s.tables.push(table("All errors", "Indicator", columns, rows.collect()));
    s.charts.push(bars("Q²predict", p.items.iter().map(|i| (name(i.variable), i.q2)), None));
    if linear {
        s.charts.push(bars("RMSE of PLS-SEM less that of the linear model", p.items.iter().map(|i| (name(i.variable), i.pls.rmse - i.lm.rmse)), None));
    }
    sections.push(s);

    let mut s = section(RESULTS, "Construct predictions", "How well the scores of the constructs themselves are predicted, in standard deviations.");
    let rows = p.scores.iter().map(|c| row(&plan.names[c.construct], [c.q2, c.rmse, c.mae]));
    s.tables.push(table("Construct predictions", "Construct", vec![Column::with("Q²predict", Rule::Above), Column::new("RMSE"), Column::new("MAE")], rows.collect()));
    s.charts.push(bars("Q²predict", p.scores.iter().map(|c| (plan.names[c.construct].clone(), c.q2)), None));
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Predictive ability test (CVPAT)",
        "Whether the model predicts better than simpler ways by more than chance. The loss is the average squared error. A difference below 0 with a low p value says that the model is better. Being better than the average answer is the least to expect. Being better than the linear model as well shows strong predictive power.",
    );
    let names = || with_overall(p.constructs.iter().map(|c| plan.names[*c].clone()));
    s.tables.push(compared("PLS-SEM against the average answer", ["PLS-SEM", "average answer"], names().zip(p.against_mean.iter().copied())));
    if linear {
        s.tables.push(compared("PLS-SEM against the linear model", ["PLS-SEM", "linear model"], names().zip(p.against_lm.iter().copied())));
    }
    s.charts.push(bars("Loss of PLS-SEM less that of the average answer", names().zip(p.against_mean.iter().map(|a| a.difference)), None));
    if linear {
        s.charts.push(bars("Loss of PLS-SEM less that of the linear model", names().zip(p.against_lm.iter().map(|a| a.difference)), None));
    }
    sections.push(s);
    sections.push(details(about, sample, settings_of(settings, p.seed, how)));

    let mut notes = Vec::new();
    if !linear {
        notes.push("There is no linear model to compare with, as the indicators of the first constructs can't be told apart well enough in every part of the rows.".into());
    }
    if p.repeats < 10 {
        notes.push("With so few repetitions, results change a little from one seed to another. Use 10 or more for what you publish.".into());
    }
    notes.extend(missing(sample));
    let mut of_constructs = vec![f64::NAN; plan.constructs()];
    p.scores.iter().for_each(|c| of_constructs[c.construct] = c.q2);
    let arms = |of: &dyn Fn(usize, usize) -> f64| plan.items.iter().enumerate().flat_map(|(c, items)| items.iter().map(move |v| (c, *v))).map(|(c, v)| of(c, v)).collect::<Vec<_>>();
    let q2 = arms(&|c, v| p.items.iter().find(|i| (i.construct, i.variable) == (c, v)).map_or(f64::NAN, |i| i.q2));
    let marks = Marks {
        constructs: vec![mark("Q²predict", &of_constructs), mark("R-square", &e.r2)],
        paths: vec![Mark { name: "Path coefficients".into(), values: m.on_paths(|f, t| e.path(plan, f, t)), beside: None }],
        indicators: vec![mark("Q²predict", &q2)],
        ..Marks::default()
    };
    finished(about, model, "PLSpredict", notes, marks, sections)
}

/// Which of two models is better. The first one is that of the report.
#[allow(clippy::too_many_arguments)]
pub fn versus_report(about: &About, model: &Model, other: &str, plans: [&Plan; 2], sample: &Sample, how: &Pls, settings: &Predict, both: [&Estimate; 2], v: &Versus) -> Report {
    let m = Made { plan: plans[0], model, e: both[0] };
    let names = [about.model_name.as_str(), other];
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Which model predicts better",
        "The test compares how well both models predict the answers of people they were not estimated from (CVPAT). The loss is the average squared error over the indicators of the constructs that both models explain. A difference below 0 speaks for the first model, and a low p value says that this is more than chance.",
    );
    s.tables.push(compared("Predictive ability test", names, with_overall(v.constructs.iter().cloned()).zip(v.against.iter().copied())));
    s.charts.push(bars("Loss of the first model less that of the second", with_overall(v.constructs.iter().cloned()).zip(v.against.iter().map(|a| a.difference)), None));
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Model selection",
        "The model with the lower BIC is the better one: it explains much with few paths. The Akaike weight says how likely each of the two is the better one, from their BIC.",
    );
    let of = |which: usize, name: &str, of: fn(&Estimate) -> &[f64]| plans[which].names.iter().position(|n| n == name).map_or(f64::NAN, |c| of(both[which])[c]);
    let pair = |name: &str, one: fn(&Estimate) -> &[f64]| [of(0, name, one), of(1, name, one)];
    let columns = |what: &str| names.map(|n| Column::new(format!("{what}, {n}"))).to_vec();
    let rows = v.constructs.iter().map(|c| {
        let bic = pair(c, |e| &e.bic);
        row(c, bic.into_iter().chain(akaike_weights(&bic)))
    });
    s.tables.push(table("BIC", "Construct", columns("BIC").into_iter().chain(columns("Akaike weight")).collect(), rows.collect()));
    let rows = v.constructs.iter().map(|c| row(c, pair(c, |e| &e.r2).into_iter().chain(pair(c, |e| &e.r2_adjusted))));
    s.tables.push(table("R-square", "Construct", columns("R-square").into_iter().chain(columns("adjusted")).collect(), rows.collect()));
    sections.push(s);
    let mut all = settings_of(settings, v.seed, how);
    all.insert(0, ("Compared with", other.to_string()));
    sections.push(details(about, sample, all));

    let mut notes = Vec::new();
    if let Some(a) = v.against.last().filter(|a| a.p.is_finite()) {
        let better = names[usize::from(a.difference > 0.0)];
        notes.push(if a.p <= LEVEL {
            format!("{better} predicts better, by more than chance.")
        } else {
            "Neither model predicts better by more than chance. Look at the BIC in Model selection, and choose the simpler one if that doesn't decide either.".into()
        });
    }
    notes.push(format!("Compared by {} that both models explain: {}.", count(v.constructs.len(), "construct", "constructs"), mimamsa_data::listed(&v.constructs)));
    notes.extend(missing(sample));
    let marks = Marks {
        constructs: vec![mark("R-square", &both[0].r2), mark("BIC", &both[0].bic)],
        paths: vec![Mark { name: "Path coefficients".into(), values: m.on_paths(|f, t| both[0].path(plans[0], f, t)), beside: None }],
        ..Marks::default()
    };
    finished(about, model, "Model comparison", notes, marks, sections)
}
