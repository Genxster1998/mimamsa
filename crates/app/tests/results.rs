//! Results: calculating models through commands and with the mouse, and what
//! can be done with what comes of it.

mod common;

use common::{Run, near};
use egui::{Event, Key, Modifiers};
use serde_json::{Value, json};

/// What seminr gives for the same data and model.
#[test]
fn a_model_is_calculated_and_read() {
    let mut run = Run::example();
    let done = run.long("estimate_pls", json!({}));
    assert_eq!((&done["name"], &done["method"], &done["model"], &done["model_changed"]), (&json!("Loyalty, PLS-SEM"), &json!("PLS-SEM"), &json!("Loyalty"), &json!(false)));
    assert!(done["notes"][0].as_str().unwrap().contains("46 missing answers"), "{}", done["notes"]);
    for (path, value) in [("QUAL → TRUST", 0.492), ("QUAL → SAT", 0.329), ("PRICE → SAT", 0.270), ("TRUST → SAT", 0.315), ("SAT → LOY", 0.401), ("TRUST → LOY", 0.190), ("SWITCH → LOY", 0.303)]
    {
        near(run.path(path), value, 0.0006);
    }
    // Without sections, the most important ones.
    let read = run.ask("read_results", json!({ "decimals": 3 }));
    let titles: Vec<&str> = read["sections"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Path coefficients", "R-square", "Reliability and validity"]);
    assert_eq!(read["sections"][1]["tables"][0]["rows"][0], json!({ "name": "TRUST", "cells": [0.242, 0.24] }));
    assert!(read["others"].as_array().unwrap().contains(&json!("Model fit")));
    assert!(run.fails("read_results", json!({ "sections": ["R squared"] })).contains("R-square"), "says what there is");

    let status = run.project();
    assert_eq!((&status["open_results"], &status["open_model"], &status["results"][0]["model"]), (&json!("Loyalty, PLS-SEM"), &Value::Null, &json!("Loyalty")));
    assert_eq!(run.ask("app_status", json!({}))["view"], "results");
}

#[test]
fn settings_change_what_comes_out() {
    let mut run = Run::example();
    let done = run.long("estimate_pls", json!({ "consistent": true, "name": "Corrected" }));
    assert_eq!((&done["name"], &done["method"]), (&json!("Corrected"), &json!("Consistent PLS-SEM")));
    near(run.path("QUAL → TRUST"), 0.573, 0.0006);
    // The model behind the results in front is meant.
    run.long("estimate_pls", json!({ "missing": "casewise", "scheme": "factor" }));
    near(run.number(None, ["Path coefficients", "Path coefficients", "QUAL → TRUST", "Path coefficient"]), 0.49, 0.03);
    let problem = run.fails("estimate_pls", json!({ "scheme": "centroid" }));
    assert!(problem.contains("centroid") && problem.contains("factor"), "{problem}");
    assert!(run.fails("estimate_pls", json!({ "stop": 40 })).contains("between 1 and 12"));
    assert!(run.fails("estimate_pls", json!({ "group": "Nobody" })).contains("Nobody"));
    assert!(run.fails("estimate_pls", json!({ "name": "Corrected" })).contains("Corrected"));

    // Only some rows.
    let groups = run.long("list_groups", json!({ "data": "Simulated survey" }));
    let (group, rows) = (groups["groups"][0]["name"].as_str().unwrap().to_string(), groups["groups"][0]["rows"].as_u64().unwrap());
    let done = run.long("estimate_pls", json!({ "group": group }));
    assert_eq!(done["rows"], group);
    let settings = run.ask("read_results", json!({ "sections": ["Settings"] }));
    assert!(settings.to_string().contains(&format!("\"{rows}\"")) || settings.to_string().contains(&format!("{rows}.0")), "{settings}");
}

#[test]
fn indicators_can_start_with_other_weights() {
    let mut run = Run::example();
    let start = |construct: &str, indicator: &str, weight: f64| json!({ "construct": construct, "indicator": indicator, "weight": weight });
    run.long("estimate_pls", json!({}));
    let usual = run.path("SAT → LOY");
    // Loyalty is turned around, so that more of it means less.
    let turned = json!([start("LOY", "LOY1", -1.0), start("LOY", "LOY2", 0.0), start("LOY", "LOY3", 0.0), start("LOY", "LOY4", 0.0)]);
    run.long("estimate_pls", json!({ "starting_weights": turned }));
    near(run.path("SAT → LOY"), -usual, 1e-6);
    let settings = run.ask("read_results", json!({ "sections": ["Settings"] })).to_string();
    assert!(settings.contains("-1 for LOY1; 0 for LOY2, LOY3, LOY4; 1 for all others"), "{settings}");
    let fails = |run: &mut Run, weights: Value| run.fails("estimate_pls", json!({ "starting_weights": weights }));
    assert!(fails(&mut run, json!([start("Happiness", "LOY1", 1.0)])).contains("no construct Happiness"));
    assert!(fails(&mut run, json!([start("LOY", "SAT1", 1.0)])).contains("LOY has no indicator SAT1"));
    let nothing = json!([start("SAT", "SAT1", 0.0), start("SAT", "SAT2", 0.0), start("SAT", "SAT3", 0.0)]);
    assert!(fails(&mut run, nothing).contains("At least one indicator of SAT"));
}

#[test]
fn bootstrapping_can_be_repeated_exactly() {
    let mut run = Run::example();
    let how = json!({ "samples": 500, "seed": 7 });
    let done = run.long("bootstrap_pls", how.clone());
    assert_eq!(done["name"], "Loyalty, Bootstrapping");
    let at = |column| ["Path coefficients", "Path coefficients", "SAT → LOY", column];
    let (t, p, low) = (run.number(None, at("T statistics (|O/STDEV|)")), run.number(None, at("P values")), run.number(None, at("2.5%")));
    assert!(t > 5.0 && p < 0.001 && low > 0.25 && low < 0.401, "{t} {p} {low}");
    // The same again brings up what is there.
    run.long("estimate_pls", json!({}));
    assert_eq!(run.long("bootstrap_pls", how.clone())["name"], "Loyalty, Bootstrapping");
    assert_eq!(run.results(), ["Loyalty, Bootstrapping", "Loyalty, PLS-SEM"]);
    // Unless it is to have another name.
    let mut named = how;
    named["name"] = json!("Once more");
    run.long("bootstrap_pls", named);
    near(run.number(Some("Once more"), at("T statistics (|O/STDEV|)")), t, 1e-9);
    // Without a seed, the one that was chosen is noted.
    run.long("bootstrap_pls", json!({ "samples": 200, "complete": true, "interval": "bias_corrected", "one_tailed": true, "level": 0.1 }));
    let read = run.ask("read_results", json!({ "sections": ["Settings", "R-square", "Model fit"] }));
    assert!(read["sections"][0].to_string().contains("Seed"), "{read}");
    assert!(run.fails("bootstrap_pls", json!({ "samples": 5 })).contains("samples"));
    assert!(run.fails("bootstrap_pls", json!({ "level": 5 })).contains("0.5"));
}

#[test]
fn results_are_kept_apart_from_what_is_drawn() {
    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    run.ask("rename_results", json!({ "new_name": "First look" }));
    run.ask("open_model", json!({ "model": "Loyalty" }));
    run.ask("delete_from_model", json!({ "parts": { "paths": [{ "from": "PRICE", "to": "SAT" }] } }));
    assert_eq!(run.ask("open_results", json!({ "results": "First look" }))["model_changed"], true);
    near(run.path("PRICE → SAT"), 0.270, 0.0006);
    // Moving something changes nothing.
    run.ask("undo", json!({}));
    run.ask("place_in_model", json!({ "model": "Loyalty", "constructs": [{ "construct": "SAT", "x": 500, "y": 300 }] }));
    assert_eq!(run.ask("open_results", json!({ "results": "First look" }))["model_changed"], false);
    // Taking everything back keeps the results.
    while run.try_it("undo", json!({})).is_ok() {}
    assert_eq!(run.results().len(), 1);

    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    run.ask("delete_results", json!({ "results": ["Loyalty, PLS-SEM"] }));
    assert_eq!((run.results().len(), run.project()["open_results"].clone()), (0, Value::Null));
    run.ask("undo", json!({}));
    near(run.number(Some("Loyalty, PLS-SEM"), ["R-square", "R-square", "LOY", "R-square"]), 0.351, 0.0006);
    // They are there when the project is opened again.
    let name = run.project()["name"].clone();
    run.ask("close_project", json!({}));
    run.ask("open_project", json!({ "project": name }));
    assert_eq!(run.results(), ["Loyalty, PLS-SEM"]);
    run.ask("open_results", json!({ "results": "Loyalty, PLS-SEM", "section": "r-square", "page": "charts" }));
    near(run.path("SAT → LOY"), 0.401, 0.0006);
}

#[test]
fn tables_are_copied_by_name() {
    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    // Nothing is in front of the window yet but the model with its numbers.
    assert!(run.fails("copy_table", json!({})).contains("Say which section"));
    run.ask("set_decimals", json!({ "decimals": 2 }));
    let answer = run.ask("copy_table", json!({ "section": "r-square" }));
    assert_eq!((&answer["section"], &answer["table"]), (&json!("R-square"), &json!("R-square")));
    let kept = run.0.app.clipboard.kept().unwrap().clone();
    assert!(kept.text.lines().any(|l| l.starts_with("LOY\t0.35")) && kept.html.contains(">0.35</td>"), "{}", kept.text);
    assert_eq!(answer["rows"], kept.text.lines().count() - 1);
    assert!(run.fails("copy_table", json!({ "section": "R-square", "table": "Nothing" })).contains("It has: R-square"));
    // The one that is shown.
    run.ask("open_results", json!({ "section": "Path coefficients" }));
    assert_eq!(run.ask("copy_table", json!({}))["section"], "Path coefficients");
    run.ask("open_results", json!({ "section": "R-square", "page": "charts" }));
    assert!(run.fails("copy_table", json!({})).contains("no table"));
}

#[test]
fn tables_are_sorted_and_filtered_by_name() {
    let mut run = Run::example();
    run.long("bootstrap_pls", json!({ "samples": 200, "seed": 1 }));
    let names = |answer: &Value| -> Vec<String> { answer.as_str().unwrap().lines().skip(1).map(|l| l.split('\t').next().unwrap().into()).collect() };
    let copy = |run: &mut Run| {
        run.ask("copy_table", json!({}));
        json!(run.0.app.clipboard.kept().unwrap().text)
    };
    let all = run.ask("arrange_table", json!({ "section": "Path coefficients", "sort_by": [{ "column": "t statistics (|o/stdev|)", "descending": true }] }));
    assert_eq!((&all["table"], &all["rows"]), (&json!("Path coefficients"), &all["of_rows"]));
    assert_eq!(all["arrangement"]["sort_by"][0]["column"], "T statistics (|O/STDEV|)", "written as the table does");
    let read = run.ask("read_results", json!({ "sections": ["Path coefficients"] }))["sections"][0]["tables"][0].clone();
    let t = read["columns"].as_array().unwrap().iter().position(|c| c == "T statistics (|O/STDEV|)").unwrap();
    let mut rows: Vec<(String, f64)> = read["rows"].as_array().unwrap().iter().map(|r| (r["name"].as_str().unwrap().into(), r["cells"][t].as_f64().unwrap())).collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    let shown = copy(&mut run);
    assert_eq!(names(&shown), rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>(), "what is copied is what is shown");

    // What is left out stays as it is.
    let some = run.ask("arrange_table", json!({ "containing": "→ loy", "limits": [{ "column": "P values", "test": "good" }], "hidden_columns": ["T statistics (|O/STDEV|)"] }));
    assert!(some["rows"].as_u64() < some["of_rows"].as_u64() && some["rows"].as_u64() > Some(0), "{some}");
    assert!(!some["columns"].as_array().unwrap().contains(&json!("T statistics (|O/STDEV|)")));
    let shown = copy(&mut run);
    assert!(names(&shown).iter().all(|n| n.ends_with("→ LOY")), "{shown}");
    let status = run.ask("open_results", json!({}));
    assert_eq!(status["shown"]["arranged"]["containing"], "→ loy");
    assert_eq!(run.ask("read_results", json!({ "sections": ["Path coefficients"] }))["sections"][0]["tables"][0], read, "nothing is lost");

    // Files have all of it, unless the window's view is asked for.
    let folder = std::env::temp_dir().join(format!("mimamsa-arranged-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut file = |name: &str, arranged: bool| {
        let path = folder.join(name);
        run.long("export_results", json!({ "path": path.display().to_string(), "arranged": arranged }));
        std::fs::read_to_string(path).unwrap().matches("<tr").count()
    };
    let (whole, less) = (file("whole.html", false), file("less.html", true));
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(whole - less, (some["of_rows"].as_u64().unwrap() - some["rows"].as_u64().unwrap()) as usize);

    assert!(run.fails("arrange_table", json!({ "hidden_columns": ["Size"] })).contains("It has: "));
    assert!(run.fails("arrange_table", json!({ "section": "R-square", "table": "Nothing" })).contains("It has: "));
    // Calculated again, it is still seen in the same way.
    run.long("bootstrap_pls", json!({ "samples": 300, "seed": 1 }));
    assert_eq!(run.ask("open_results", json!({}))["shown"]["arranged"]["containing"], "→ loy");
    let none = run.ask("arrange_table", json!({ "sort_by": [], "containing": "", "limits": [], "hidden_columns": [] }));
    assert_eq!(none["rows"], none["of_rows"]);
    assert_eq!(run.ask("open_results", json!({}))["shown"]["arranged"], Value::Null);
}

#[test]
fn results_stand_side_by_side() {
    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    assert!(run.fails("compare_results", json!({ "results": ["Loyalty, PLS-SEM"] })).contains("two or more"));
    assert!(run.fails("open_dialog", json!({ "dialog": "compare_results" })).contains("something else"));
    let before = run.path("SAT → LOY");
    run.ask("copy_model", json!({ "model": "Loyalty", "name": "Without price" }));
    run.ask("delete_from_model", json!({ "parts": { "constructs": ["PRICE"] } }));
    run.long("estimate_pls", json!({}));
    let after = run.path("SAT → LOY");
    let done = run.long("compare_results", json!({ "results": ["Loyalty, PLS-SEM", "Without price, PLS-SEM"] }));
    assert_eq!((&done["name"], &done["method"], &done["model_changed"]), (&json!("Comparison of Loyalty and Without price"), &json!("Comparison"), &json!(false)));
    assert_eq!(done["notes"][0], "Differences are Without price minus Loyalty.");
    let cell = |run: &mut Run, column: &str| run.number(None, ["Path coefficients", "Path coefficients", "SAT → LOY", column]);
    assert_eq!((cell(&mut run, "Path coefficient (Loyalty)"), cell(&mut run, "Path coefficient (Without price)")), (before, after));
    near(cell(&mut run, "Difference"), after - before, 1e-9);
    // Each of them is there by itself, too, with its model.
    let one = run.ask("open_results", json!({ "group": "Without price", "section": "Model" }));
    assert_eq!(one["shown"]["section"], "Model");
    assert!(run.fails("add_scores_to_data", json!({})).contains("side by side"));

    // The same again is there already, and a comparison isn't compared.
    let again = run.long("compare_results", json!({ "results": ["Loyalty, PLS-SEM", "Without price, PLS-SEM"] }));
    assert_eq!((&again["name"], run.results().len()), (&done["name"], 3));
    assert!(run.fails("compare_results", json!({ "results": ["Loyalty, PLS-SEM", "Comparison of Loyalty and Without price"] })).contains("comparison itself"));
    // It stays as it is without what it was made of.
    run.ask("delete_results", json!({ "results": ["Loyalty, PLS-SEM"] }));
    let name = run.project()["name"].clone();
    run.ask("close_project", json!({}));
    run.ask("open_project", json!({ "project": name }));
    run.ask("open_results", json!({ "results": "Comparison of Loyalty and Without price" }));
    near(cell(&mut run, "Path coefficient (Loyalty)"), before, 1e-9);
}

#[test]
fn what_cant_be_calculated_says_why() {
    let mut run = Run::example();
    run.ask("copy_model", json!({ "name": "Theory", "kind": "cb_sem" }));
    assert!(run.fails("estimate_pls", json!({})).contains("CB-SEM"));
    run.ask("open_model", json!({ "model": "Loyalty" }));
    run.ask("add_constructs", json!({ "constructs": [{ "name": "Alone" }] }));
    assert!(run.fails("bootstrap_pls", json!({})).contains("Alone"));
    run.ask("close_model", json!({}));
    assert!(run.fails("read_results", json!({})).contains("No results are open"));
    assert!(run.fails("delete_results", json!({ "results": ["Nothing"] })).contains("Nothing"));
    assert!(run.fails("delete_results", json!({ "results": [] })).contains("Say which"));
}

/// What lavaan gives for the same data and model, which has the same paths but
/// reflective constructs only.
#[test]
fn a_covariance_based_model_is_calculated_and_read() {
    let mut run = Run::theory();
    let done = run.long("estimate_cbsem", json!({}));
    assert_eq!((&done["name"], &done["method"], &done["model_changed"]), (&json!("Theory, CB-SEM"), &json!("CB-SEM"), &json!(false)));
    near(run.number(None, ["Model fit", "Model fit", "Chi-square", "Estimated model"]), 159.603, 0.001);
    near(run.number(None, ["Model fit", "Size", "Degrees of freedom", "Estimated model"]), 160.0, 0.0);
    near(run.number(None, ["Path coefficients", "Path coefficients", "QUAL → TRUST", "Standardized"]), 0.564, 0.001);
    let read = run.ask("read_results", json!({}));
    let titles: Vec<&str> = read["sections"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Model fit", "Path coefficients", "R-square", "Reliability and validity"]);

    // Measurement alone is a factor analysis.
    let cfa = run.long("estimate_cbsem", json!({ "measurement_only": true, "means": "indicators" }));
    assert_eq!((&cfa["name"], &cfa["method"]), (&json!("Theory, CFA"), &json!("CFA")));
    near(run.number(None, ["Model fit", "Model fit", "Chi-square", "Estimated model"]), 154.962, 0.001);
    let read = run.ask("read_results", json!({}));
    assert_eq!(read["sections"][1]["title"], "Outer loadings");

    // Each method is for its own kind of model.
    assert!(run.fails("estimate_pls", json!({})).contains("CB-SEM"));
    assert!(run.fails("estimate_cbsem", json!({ "stop": 1 })).contains("between 3 and 10"));
    assert!(run.fails("estimate_cbsem", json!({ "scale": "metres" })).contains("variance"));
    assert!(run.fails("open_dialog", json!({ "dialog": "estimate_pls" })).contains("CB-SEM"));
    run.ask("open_model", json!({ "model": "Loyalty" }));
    assert!(run.fails("bootstrap_cbsem", json!({ "samples": 200 })).contains("PLS-SEM"));
}

#[test]
fn constraints_change_the_results() {
    let mut run = Run::theory();
    let path = |from: &str, to: &str| json!({ "kind": "path", "from": from, "to": to });
    let model =
        run.ask("constrain_model", json!({ "constraints": [{ "of": path("TRUST", "LOY"), "fixed": 0 }, { "of": path("QUAL", "SAT"), "label": "a" }, { "of": path("PRICE", "SAT"), "label": "a" }] }));
    assert_eq!(model["constraints"].as_array().unwrap().len(), 3);
    run.ask("add_covariances", json!({ "error_covariances": [{ "a": "TRUST3", "b": "SWITCH1" }] }));
    run.long("estimate_cbsem", json!({}));
    near(run.number(None, ["Path coefficients", "Path coefficients", "TRUST → LOY", "Unstandardized"]), 0.0, 0.0);
    let raw = |run: &mut Run, name| run.number(None, ["Path coefficients", "Path coefficients", name, "Unstandardized"]);
    let (a, b) = (raw(&mut run, "QUAL → SAT"), raw(&mut run, "PRICE → SAT"));
    near(a, b, 1e-9);
    near(run.number(None, ["Model fit", "Size", "Degrees of freedom", "Estimated model"]), 161.0, 0.0);
    // The fixed path would like to be estimated.
    assert!(run.number(None, ["Modification indices", "Fixed numbers", "TRUST → LOY", "Modification index"]) > 3.84);

    // Laying something down is a change to the model, and a step to undo.
    run.ask("open_model", json!({ "model": "Theory" }));
    let model = run.ask("constrain_model", json!({ "release": [path("TRUST", "LOY")] }));
    assert_eq!(model["constraints"].as_array().unwrap().len(), 2);
    assert_eq!(run.project()["undo"], "Release TRUST → LOY");
    assert!(run.fails("constrain_model", json!({ "release": [path("TRUST", "LOY")] })).contains("Nothing is laid down"));
    assert!(run.fails("constrain_model", json!({})).contains("Say which"));
    assert!(run.fails("constrain_model", json!({ "constraints": [{ "of": path("LOY", "TRUST"), "fixed": 1 }] })).contains("no path from LOY to TRUST"));
    assert_eq!(run.ask("open_results", json!({ "results": "Theory, CB-SEM" }))["model_changed"], true);
    // They are there when the project is opened again.
    let name = run.project()["name"].clone();
    run.ask("close_project", json!({}));
    run.ask("open_project", json!({ "project": name }));
    let model = run.ask("read_model", json!({ "model": "Theory" }));
    assert_eq!((model["constraints"].as_array().unwrap().len(), model["error_covariances"].as_array().unwrap().len()), (2, 1));
}

#[test]
fn covariance_based_bootstrapping_can_be_repeated_exactly() {
    let mut run = Run::theory();
    let how = json!({ "samples": 300, "seed": 7, "complete": true });
    let done = run.long("bootstrap_cbsem", how.clone());
    assert_eq!((&done["name"], &done["method"]), (&json!("Theory, CB-SEM bootstrapping"), &json!("CB-SEM bootstrapping")));
    let at = ["Path coefficients", "Standardized path coefficients", "SAT → LOY", "P values"];
    assert!(run.number(None, at) < 0.01);
    assert!(run.number(None, ["Model fit", "Chi-square", "Chi-square", "P values"]) > 0.3);
    assert_eq!(run.long("bootstrap_cbsem", how)["name"], "Theory, CB-SEM bootstrapping");
    assert_eq!(run.results().len(), 1, "the same again brings up what is there");
}

#[test]
fn factor_scores_become_variables() {
    let mut run = Run::theory();
    run.long("estimate_cbsem", json!({}));
    let made = run.long("add_scores_to_data", json!({}));
    let names: Vec<&str> = made["variables"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 6);
    let related = run.long("correlations", json!({ "variables": ["QUAL", "QUAL1"] }));
    assert!(related.to_string().contains("0.8") || related.to_string().contains("0.9"), "{related}");
}

#[test]
fn a_person_calculates_a_covariance_based_model() {
    let mut run = Run::theory();
    run.press("Calculate the model");
    run.press("Model: Measurement only (CFA)");
    run.press("Calculate");
    run.wait();
    assert_eq!(run.results(), ["Theory, CFA"]);
    // The results in front stand for their model, and the window remembers how.
    run.key(Key::R, Modifiers::COMMAND);
    run.press("Model: Whole model");
    run.press("Calculate");
    run.wait();
    assert_eq!(run.results(), ["Theory, CFA", "Theory, CB-SEM"]);

    // Something is laid down in the sidebar.
    run.ask("open_model", json!({ "model": "Theory" }));
    run.press("Path from TRUST to LOY");
    run.press("TRUST → LOY is");
    run.press("Fixed to");
    let laid_down = |run: &mut Run| run.ask("read_model", json!({}))["constraints"].clone();
    assert_eq!(laid_down(&mut run), json!([{ "of": { "kind": "path", "from": "TRUST", "to": "LOY" }, "fixed": 0.0 }]));
    run.press("Value of TRUST → LOY");
    run.key(Key::A, Modifiers::COMMAND);
    run.0.person(vec![Event::Text("0.25".into())]);
    run.key(Key::Enter, Modifiers::NONE);
    assert_eq!(laid_down(&mut run)[0]["fixed"], 0.25);
    run.press("TRUST → LOY is");
    run.press("As usual");
    assert_eq!(laid_down(&mut run), json!([]));
}

#[test]
fn results_become_files() {
    let mut run = Run::example();
    run.ask("add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
    run.long("estimate_pls", json!({}));
    let folder = run.0.app.projects_folder().with_file_name("Files");
    std::fs::create_dir_all(&folder).unwrap();
    for (ending, starts) in [("xlsx", &b"PK"[..]), ("html", b"<!doctype html>"), ("png", b"\x89PNG"), ("svg", b"<svg"), ("pdf", b"%PDF")] {
        let path = folder.join(format!("Loyalty.{ending}"));
        let done = run.long("export_results", json!({ "path": path }));
        assert_eq!(done["path"], path.display().to_string());
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 2000 && bytes.to_ascii_lowercase().starts_with(&starts.to_ascii_lowercase()), "{ending}: {} bytes", bytes.len());
        assert!(run.fails("export_results", json!({ "path": path })).contains("already"));
        run.long("export_results", json!({ "path": path, "replace": true }));
    }
    assert!(run.fails("export_results", json!({ "path": folder.join("x.docx") })).contains(".xlsx"));
}

#[test]
fn scores_become_variables() {
    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    let made = run.long("add_scores_to_data", json!({}));
    let names: Vec<&str> = made["variables"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 6);
    assert!(names.contains(&"SAT") && names.contains(&"LOY"), "{names:?}");
    let status = run.project();
    assert_eq!((&status["open_data"], &status["undo"]), (&json!("Simulated survey"), &json!("Add scores of constructs")));
    // Simple regression on one predictor gives the path again.
    let related = run.long("correlations", json!({ "variables": ["QUAL", "TRUST"] }));
    assert!(related.to_string().contains("0.49"), "{related}");
    // A second time, they get other names.
    run.ask("open_results", json!({ "results": "Loyalty, PLS-SEM" }));
    let again = run.long("add_scores_to_data", json!({}));
    assert!(again["variables"].as_array().unwrap().iter().any(|v| v["name"] == "SAT score"), "{again}");
}

#[test]
fn a_matrix_is_enough() {
    let mut run = Run::example();
    let folder = run.0.app.projects_folder().with_file_name("Files");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("matrix.csv");
    std::fs::write(&file, "cor,A1,A2,B1,B2,#mean,#stddev,#cases\nA1,1,,,,3,1,250\nA2,0.6,1,,,5,2,250\nB1,0.3,0.35,1,,4,1.5,250\nB2,0.28,0.3,0.7,1,4,1.5,250\n").unwrap();
    run.long("import_data", json!({ "path": file }));
    run.ask("create_model", json!({ "name": "Two", "from_names": true }));
    run.ask("add_paths", json!({ "paths": [{ "from": "A", "to": "B" }] }));
    run.long("estimate_pls", json!({}));
    let path = run.path("A → B");
    assert!(path > 0.3 && path < 0.5, "{path}");
    assert!(run.fails("bootstrap_pls", json!({ "samples": 200 })).contains("rows"), "there is nothing to draw from");
    assert!(run.fails("add_scores_to_data", json!({})).contains("rows"));
}

#[test]
fn a_person_calculates_and_looks_around() {
    let mut run = Run::example();
    run.press("Calculate the model");
    run.press("Calculate");
    assert_eq!(run.results(), ["Loyalty, PLS-SEM"]);
    let shown = |run: &mut Run| run.ask("open_results", json!({}))["shown"].clone();
    assert_eq!(shown(&mut run)["section"], "Model");
    run.press("R-square");
    assert_eq!(shown(&mut run)["section"], "R-square");
    run.press("Page: Charts");
    assert_eq!(shown(&mut run)["page"], "Charts");
    run.press("More decimals");
    assert_eq!(run.ask("app_status", json!({}))["decimals"], 4);

    // Its keys open the window with the settings of these results.
    run.key(Key::R, Modifiers::COMMAND | Modifiers::SHIFT);
    run.press("Results: All");
    run.press("Calculate");
    run.wait();
    assert_eq!(run.results(), ["Loyalty, PLS-SEM", "Loyalty, Bootstrapping"]);
    assert_eq!(shown(&mut run)["section"], "Model", "the other method has other sections");
    let chosen = run.ask("choose_numbers", json!({ "paths": "P values", "constructs": null }));
    assert_eq!((&chosen["shown"]["numbers"][1]["shown"], &chosen["shown"]["numbers"][0]["shown"]), (&json!("P values"), &Value::Null));
    assert!(run.fails("choose_numbers", json!({ "paths": "Magic" })).contains("P values"));
    run.press("Show the whole model");
    run.press("Delete these results");
    assert_eq!(run.results(), ["Loyalty, PLS-SEM"]);
}

#[test]
fn gsca_finds_other_weights() {
    let mut run = Run::example();
    let done = run.long("estimate_pls", json!({ "scheme": "gsca" }));
    assert_eq!((&done["name"], &done["method"]), (&json!("Loyalty, GSCA"), &json!("GSCA")));
    near(run.number(None, ["Model fit", "Model fit", "FIT", "Value"]), 0.612503773831526, 1e-6);
    let weight = run.number(None, ["Outer weights", "Outer weights", "QUAL1 ← QUAL", "Outer weight"]);
    near(weight, 0.278932649807106, 1e-5);
    let tested = run.long("bootstrap_pls", json!({ "scheme": "gsca", "samples": 200, "seed": 1, "complete": true }));
    assert_eq!(tested["method"], "GSCA bootstrapping");
    near(run.number(None, ["Outer weights", "Outer weights", "QUAL1 ← QUAL", "Original sample (O)"]), weight, 1e-6);
    // It is found again as it was made, in the window too.
    run.ask("open_dialog", json!({ "dialog": "bootstrap_pls" }));
    assert!(run.fails("estimate_pls", json!({ "model": "Loyalty", "scheme": "gsca", "consistent": true })).contains("Choose one of the two"));
}
