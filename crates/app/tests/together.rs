//! CB-SEM with other estimators, moderators, several groups and a second model,
//! run through commands as AI does, and with the mouse. What it is compared
//! with comes from lavaan and semTools, for the same data.

mod common;

use common::{Run, near};
use serde_json::{Value, json};

const DATA: &str = "Simulated survey";

/// The covariance-based model with two groups of customers and four regions.
fn grouped() -> Run {
    let mut run = Run::theory();
    let all = run.long("list_groups", json!({ "data": DATA }));
    let old: Vec<&str> = all["groups"].as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap()).collect();
    run.ask("delete_groups", json!({ "data": DATA, "groups": old }));
    for (name, variable, value) in [("New", "customer", 1), ("Old", "customer", 2), ("North", "region", 1), ("Ältere", "region", 2), ("East", "region", 3), ("West", "region", 4)] {
        run.long("add_group", json!({ "data": DATA, "name": name, "conditions": [{ "variable": variable, "test": "is", "values": [value] }] }));
    }
    run.ask("open_model", json!({ "model": "Theory" }));
    run
}

fn titles(of: &Value) -> Vec<&str> {
    of["sections"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap()).collect()
}

fn path(run: &mut Run, name: &str, column: &str) -> f64 {
    run.number(None, ["Path coefficients", "Path coefficients", name, column])
}

fn in_group(run: &mut Run, name: &str, group: &str) -> f64 {
    run.number(None, ["Path coefficients", "Path coefficients: each group", name, &format!("Unstandardized ({group})")])
}

fn chi2(run: &mut Run) -> f64 {
    run.number(None, ["Model fit", "Model fit", "Chi-square", "Estimated model"])
}

#[test]
fn every_estimator_can_be_chosen() {
    let mut run = Run::theory();
    for (estimator, fit, value, error) in [("gls", 156.0926, 0.607, 0.057), ("wls", 226.1432, 0.665, 0.045)] {
        run.long("estimate_cbsem", json!({ "estimator": estimator }));
        near(chi2(&mut run), fit, 2e-3);
        near(path(&mut run, "QUAL → TRUST", "Unstandardized"), value, 6e-4);
        near(path(&mut run, "QUAL → TRUST", "Standard error"), error, 6e-4);
    }
    // The scaled ones change errors and chi-square only.
    for (estimator, scaled, error) in [("mlr", 160.3270, 0.055), ("mlm", 159.2631, 0.054)] {
        let done = run.long("estimate_cbsem", json!({ "model": "Theory", "estimator": estimator, "name": estimator }));
        assert_eq!(done["name"], estimator);
        near(path(&mut run, "QUAL → TRUST", "Unstandardized"), 0.604, 6e-4);
        near(path(&mut run, "QUAL → TRUST", "Standard error"), error, 6e-4);
        let fit = run.ask("read_results", json!({ "sections": ["Model fit"], "decimals": 4 }));
        assert!(fit.to_string().contains(&scaled.to_string()), "{estimator}: {fit}");
    }
    for estimator in ["uls", "dwls", "mlmv", "mlmvs"] {
        run.long("estimate_cbsem", json!({ "model": "Theory", "estimator": estimator }));
        near(path(&mut run, "QUAL → TRUST", "Unstandardized"), 0.6, 0.05);
    }
    let settings = run.ask("read_results", json!({ "sections": ["Settings"] }));
    assert!(settings.to_string().contains("MLMVS"), "{settings}");
    let problem = run.fails("estimate_cbsem", json!({ "estimator": "magic" }));
    assert!(problem.contains("magic") && problem.contains("dwls"), "{problem}");
    // They can also be bootstrapped, and are there when the project is opened again.
    run.long("bootstrap_cbsem", json!({ "model": "Theory", "estimator": "uls", "samples": 200, "seed": 3 }));
    let (all, name) = (run.results(), run.project()["name"].clone());
    run.ask("close_project", json!({}));
    run.ask("open_project", json!({ "project": name }));
    assert_eq!(run.results(), all);
}

#[test]
fn a_covariance_based_model_can_be_moderated() {
    let mut run = Run::theory();
    run.ask("add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
    let done = run.long("estimate_cbsem", json!({}));
    assert_eq!(done["method"], "CB-SEM");
    near(chi2(&mut run), 345.569, 1e-3);
    near(run.number(None, ["Model fit", "Size", "Degrees of freedom", "Estimated model"]), 344.0, 0.0);
    near(path(&mut run, "SAT → LOY", "Unstandardized"), 0.429, 6e-4);
    near(path(&mut run, "SAT × SWITCH → LOY", "Unstandardized"), -0.168, 6e-4);
    near(path(&mut run, "SAT × SWITCH → LOY", "Standard error"), 0.041, 6e-4);
    assert!(run.ask("read_results", json!({}))["others"].as_array().unwrap().contains(&json!("Simple slopes")));
    // Only what was asked has a score, and not what was multiplied for it.
    let made = run.long("add_scores_to_data", json!({}));
    assert_eq!(made["variables"].as_array().unwrap().len(), 6, "{made}");
    run.long("bootstrap_cbsem", json!({ "model": "Theory", "samples": 200, "seed": 3 }));
    assert!(run.number(None, ["Path coefficients", "Standardized path coefficients", "SAT × SWITCH → LOY", "P values"]) < 0.05);

    // Three-way interactions are for PLS-SEM.
    run.ask("add_moderators", json!({ "model": "Theory", "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH", "TRUST"] }] }));
    let problem = run.fails("estimate_cbsem", json!({ "model": "Theory" }));
    assert!(problem.contains("SWITCH") && problem.contains("TRUST"), "{problem}");
}

#[test]
fn invariance_is_tested_step_by_step() {
    let mut run = grouped();
    let done = run.long("test_invariance", json!({ "groups": ["New", "Old"], "measurement_only": true }));
    assert_eq!((&done["name"], &done["method"], &done["rows"]), (&json!("Theory, Measurement invariance"), &json!("Measurement invariance"), &json!("New and Old")));
    assert!(done["notes"][0].as_str().unwrap().contains("invariance holds up to strong, with means"), "{}", done["notes"]);
    assert_eq!(titles(&done)[0], "Measurement invariance");
    let of = |run: &mut Run, table: &str, row: &str, column: &str| run.number(None, ["Measurement invariance", table, row, column]);
    for (step, fit, freedom) in [("Configural", 303.2404, 310.0), ("Weak", 318.5618, 324.0), ("Strong", 334.1891, 338.0), ("Strong, with means", 340.5442, 344.0)] {
        near(of(&mut run, "Steps", step, "Chi-square"), fit, 2e-3);
        near(of(&mut run, "Steps", step, "Degrees of freedom"), freedom, 0.0);
    }
    for (step, apart, p) in [("Weak after configural", 15.32133, 0.3565478), ("Strong after weak", 15.627379, 0.3366552), ("Strong, with means after strong", 6.355112, 0.3846075)] {
        near(of(&mut run, "Each step after the one before", step, "Chi-square difference"), apart, 2e-3);
        near(of(&mut run, "Each step after the one before", step, "P values"), p, 1e-4);
    }
    // Without naming a section, what they are about.
    assert_eq!(run.ask("read_results", json!({}))["sections"][0]["title"], "Measurement invariance");

    // A loading may differ all the same.
    let free = json!([{ "kind": "loading", "construct": "SAT", "indicator": "SAT2" }]);
    run.long("test_invariance", json!({ "model": "Theory", "groups": ["New", "Old"], "measurement_only": true, "strict": true, "except": free }));
    near(of(&mut run, "Steps", "Weak", "Chi-square"), 318.555, 2e-3);
    near(of(&mut run, "Steps", "Weak", "Degrees of freedom"), 323.0, 0.0);
    assert!(of(&mut run, "Steps", "Strict, with means", "Degrees of freedom") > 343.0);
    assert!(run.ask("read_results", json!({ "sections": ["Settings"] })).to_string().contains("SAT2"));
    let wrong = json!([{ "kind": "loading", "construct": "SAT", "indicator": "LOY1" }]);
    assert!(run.fails("test_invariance", json!({ "model": "Theory", "groups": ["New", "Old"], "except": wrong })).contains("LOY1"));
}

#[test]
fn groups_are_compared_in_one_model() {
    let mut run = grouped();
    let done = run.long("compare_cbsem_groups", json!({ "groups": ["New", "Old"], "level": "weak" }));
    assert_eq!((&done["name"], &done["method"]), (&json!("Theory, Multigroup CB-SEM"), &json!("Multigroup CB-SEM")));
    near(chi2(&mut run), 327.743, 2e-3);
    near(in_group(&mut run, "SAT → LOY", "New"), 0.257, 6e-4);
    near(in_group(&mut run, "SAT → LOY", "Old"), 0.621, 6e-4);
    let apart = |run: &mut Run, column: &str| run.number(None, ["Path coefficients", "Path coefficients: New less Old", "SAT → LOY", column]);
    near(apart(&mut run, "Difference"), 0.257 - 0.621, 1.2e-3);
    assert!(apart(&mut run, "P values") < 0.001);
    let at_once = |run: &mut Run, column: &str| run.number(None, ["Path coefficients", "All paths at once", "The same in all groups", column]);
    near(at_once(&mut run, "Chi-square difference"), 22.404, 2e-3);
    near(at_once(&mut run, "Degrees of freedom"), 7.0, 0.0);
    near(at_once(&mut run, "P values"), 0.002163, 1e-5);

    // More than two, and paths that are equal.
    let regions = json!(["North", "Ältere", "East", "West"]);
    let done = run.long("compare_cbsem_groups", json!({ "model": "Theory", "groups": regions, "level": "weak" }));
    assert_eq!(done["rows"], "North, Ältere, East and West");
    near(chi2(&mut run), 790.255, 2e-3);
    near(in_group(&mut run, "SAT → LOY", "West"), 0.488, 6e-4);
    let shown = run.ask("open_results", json!({ "section": "Path coefficients", "page": "Path coefficients: Ältere less East" }))["shown"].clone();
    assert_eq!(shown["page"], "Path coefficients: Ältere less East", "{shown}");
    let one = json!([{ "kind": "path", "from": "SAT", "to": "LOY" }]);
    run.long("compare_cbsem_groups", json!({ "model": "Theory", "groups": ["New", "Old"], "level": "weak", "also": one }));
    near(in_group(&mut run, "SAT → LOY", "New"), in_group(&mut run, "SAT → LOY", "Old"), 1e-9);
}

#[test]
fn groups_that_cant_be_compared_say_why() {
    let mut run = grouped();
    for command in ["test_invariance", "compare_cbsem_groups"] {
        let mut fails = |groups: Value| run.fails(command, json!({ "model": "Theory", "groups": groups }));
        let problem = fails(json!(["New", "Nobody"]));
        assert!(problem.contains("no group called Nobody") && problem.contains("Old"), "{problem}");
        assert!(fails(json!(["New", "New"])).contains("different groups"));
        assert!(fails(json!(["New"])).contains("two"));
        let problem = fails(json!(["New", "North"]));
        assert!(problem.contains("in both New and North") && problem.contains("don't overlap"), "{problem}");
        assert!(run.fails(command, json!({ "model": "Loyalty", "groups": ["New", "Old"] })).contains("is a PLS-SEM model"));
    }
    assert!(run.fails("permute_groups", json!({ "model": "Theory", "groups": ["New", "Old"] })).contains("is a CB-SEM model"));
}

#[test]
fn two_models_are_compared_by_their_fit() {
    let mut run = Run::theory();
    run.ask("copy_model", json!({ "name": "Simpler" }));
    run.ask("delete_from_model", json!({ "parts": { "paths": [{ "from": "TRUST", "to": "LOY" }] } }));
    let done = run.long("compare_cbsem_models", json!({ "model": "Theory", "with": "Simpler" }));
    assert_eq!((&done["name"], &done["method"]), (&json!("Theory, Comparison of fit"), &json!("Comparison of fit")));
    assert!(done["notes"][0].as_str().unwrap().contains("Theory is the better model"), "{}", done["notes"]);
    let of = |run: &mut Run, table: &str, row: &str, column: &str| run.number(None, ["Which model fits better", table, row, column]);
    near(of(&mut run, "Chi-square difference test", "Simpler against Theory", "Chi-square difference"), 12.354, 2e-3);
    near(of(&mut run, "Chi-square difference test", "Simpler against Theory", "P values"), 0.00044, 1e-5);
    near(of(&mut run, "Fit of both models", "AIC", "Theory"), 29259.9, 0.05);
    near(of(&mut run, "Fit of both models", "BIC", "Simpler"), 29476.769, 2e-3);

    assert!(run.fails("compare_cbsem_models", json!({ "model": "Theory", "with": "Theory" })).contains("itself"));
    assert!(run.fails("compare_cbsem_models", json!({ "model": "Theory", "with": "Nothing" })).contains("no model called Nothing"));
    assert!(run.fails("compare_cbsem_models", json!({ "model": "Theory", "with": "Loyalty" })).contains("CB-SEM"));
    assert!(run.fails("compare_models", json!({ "model": "Loyalty", "with": "Theory" })).contains("PLS-SEM"));
}

#[test]
fn a_person_goes_from_invariance_to_groups() {
    let mut run = grouped();
    run.press("More calculations");
    run.press("Measurement invariance");
    run.press("Calculate");
    run.wait();
    assert_eq!(run.results(), ["Theory, Measurement invariance"]);
    let shown = run.ask("open_results", json!({}))["shown"].clone();
    assert_eq!(shown["section"], "Measurement invariance", "{shown}");

    // The other window goes on with the same groups.
    run.press("More calculations");
    run.press("Multigroup analysis (MGA)");
    run.press("Equal in all groups");
    run.press("Loadings, intercepts (strong)");
    run.press("Single paths that are equal");
    run.press("QUAL → TRUST");
    run.press("Calculate");
    run.wait();
    assert_eq!(run.results(), ["Theory, Measurement invariance", "Theory, Multigroup CB-SEM"]);
    near(in_group(&mut run, "QUAL → TRUST", "New"), in_group(&mut run, "QUAL → TRUST", "Old"), 1e-9);
    let settings = run.ask("read_results", json!({ "sections": ["Settings"] })).to_string();
    assert!(settings.contains("Loadings and intercepts") && settings.contains("New (265 rows)"), "{settings}");
}
