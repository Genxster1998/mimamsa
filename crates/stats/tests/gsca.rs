//! Compares GSCA with what R finds. `scripts/test-gsca` makes the file with the
//! right numbers.

mod common;

use common::{model, right, same, survey};
use mimamsa_data::{Gaps, Progress, Rows};
use mimamsa_model::Model;
use mimamsa_stats::{Bootstrap, Estimate, Part, Plan, Pls, Sample, Scheme, bootstrap, estimate, explained_by};
use serde_json::Value as Json;

fn how() -> Pls {
    Pls { scheme: Scheme::Gsca, stop: 12, ..Pls::default() }
}

fn run(model: &Model) -> (Plan, Sample, Estimate) {
    let (data, plan) = (survey(), Plan::new(model).unwrap());
    let sample = Sample::new(&data, &Rows::All(data.rows), &plan.variables, Gaps::Mean, &Progress::default()).unwrap();
    let found = estimate(&plan, &sample, &how()).unwrap();
    assert!(found.settled);
    (plan, sample, found)
}

fn compare(model: &Model, right: &Json) {
    let (plan, sample, e) = run(model);
    for (c, name) in plan.names.iter().enumerate() {
        for i in 0..plan.items[c].len() {
            same(&format!("weight {i} of {name}"), e.weights[c][i], &right["weights"][name][i], 1e-8);
            if plan.reflective[c] {
                same(&format!("loading {i} of {name}"), e.loadings[c][i], &right["loadings"][name][i], 1e-8);
            }
        }
        for from in &plan.before[c] {
            same(&format!("path to {name}"), e.path(&plan, *from, c), &right["paths"][name][&plan.names[*from]], 1e-8);
        }
    }
    let fit = explained_by(&plan, &e, &sample.correlations, sample.cases).unwrap();
    for (what, v) in
        [("fit", fit.all), ("adjusted", fit.adjusted), ("indicators", fit.indicators), ("constructs", fit.constructs), ("gfi", fit.gfi), ("srmr", fit.srmr), ("numbers", fit.numbers as f64)]
    {
        same(what, v, &right[what], 1e-8);
    }
}

#[test]
fn gsca_is_that_of_its_author() {
    let right = right("gsca.json");
    compare(&model(&[]), &right["reflective"]);
    compare(&model(&["PRICE", "SWITCH"]), &right["mixed"]);
}

/// Products don't shape the weights. They are made from the scores.
#[test]
fn moderators_are_regressions_on_its_scores() {
    let right = &right("gsca.json")["moderated"];
    let mut m = model(&[]);
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    m.moderate("QUAL", "SAT", &["QUAL".into()]).unwrap();
    let (plan, _, e) = run(&m);
    for (to, right) in [(5, &right["loy"]), (3, &right["sat"])] {
        same("intercept", e.intercepts[to], &right["(Intercept)"], 1e-7);
        same("R²", e.r2[to], &right["r2"], 1e-8);
        for (i, from) in plan.before[to].iter().enumerate() {
            let from = plan.node(*from).replace(" × ", ":").replace("QUAL²", "I(QUAL^2)");
            same(&from, e.paths[to][i], &right[&from], 1e-7);
        }
    }
    (0..3).for_each(|i| same("slope", e.slopes[0][i], &right["slopes"][i], 1e-7));
}

/// No other weights explain more.
#[test]
fn its_weights_explain_the_most() {
    let (plan, sample, e) = run(&model(&[]));
    let best = explained_by(&plan, &e, &sample.correlations, sample.cases).unwrap().all;
    for scheme in [Scheme::Path, Scheme::Factor, Scheme::Pca] {
        let other = estimate(&plan, &sample, &Pls { scheme, ..how() }).unwrap();
        let other = explained_by(&plan, &other, &sample.correlations, sample.cases).unwrap().all;
        assert!(other < best && other > best - 0.01, "{scheme:?}: {other} and {best}");
    }
}

#[test]
fn it_can_be_bootstrapped_but_not_corrected() {
    let (plan, sample, e) = run(&model(&[]));
    let settings = Bootstrap { samples: 500, ..Bootstrap::default() };
    let found = bootstrap(&plan, &sample, &how(), &settings, 1, &e, &Progress::default()).unwrap();
    let paths = found.part(Part::Paths).unwrap();
    assert!(found.failed == 0 && paths.iter().all(|t| t.deviation > 0.01 && t.deviation < 0.1 && t.interval[0] < t.original && t.original < t.interval[1]));
    let problem = estimate(&plan, &sample, &Pls { consistent: true, ..how() }).unwrap_err();
    assert!(problem.contains("Choose one"), "{problem}");
}
