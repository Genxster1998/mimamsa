//! The methods that work on data without a model, run through commands as AI
//! does, and with their windows.

mod common;

use common::{Run, near};
use serde_json::{Value, json};

/// The example with its data in front.
fn survey() -> Run {
    let mut run = Run::example();
    run.ask("open_data", json!({ "data": "Simulated survey" }));
    run
}

/// Waits for a job that takes longer than one answer.
fn patient(run: &mut Run, name: &str, arguments: Value) -> Value {
    let mut done = run.ask(name, arguments);
    while done["finished"] == false {
        done = run.ask("wait_for_job", json!({ "job": done["job"] }));
    }
    done["result"].clone()
}

/// The names of the variables that were added to the data.
fn added(run: &mut Run) -> Vec<String> {
    let made = run.long("add_scores_to_data", json!({}));
    made["variables"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap().into()).collect()
}

/// How many rows the regression in front used.
fn used(run: &mut Run) -> f64 {
    1.0 + run.number(None, ["Model summary", "ANOVA", "Total", "Degrees of freedom"])
}

fn shown(run: &mut Run) -> Vec<String> {
    run.nodes().iter().flat_map(|n| [n.label(), n.value()]).flatten().map(String::from).collect()
}

/// The right numbers are those of R's `lm`.
#[test]
fn a_regression_is_calculated_from_data() {
    let mut run = survey();
    let how = json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "categories": ["region"] });
    let done = run.long("regress", how.clone());
    assert_eq!((&done["name"], &done["method"], &done["model"], &done["data"]), (&json!("Linear regression of LOY1"), &json!("Linear regression"), &Value::Null, &json!("Simulated survey")));
    assert_eq!(done["model_changed"], false);
    near(run.number(None, ["Coefficients", "Coefficients", "SAT1", "Coefficient"]), 0.36844028335, 1e-8);
    near(run.number(None, ["Coefficients", "Coefficients", "SAT1", "Standard error"]), 0.04392808509, 1e-8);

    // The very same again only brings up what is there, and other settings make new ones.
    run.ask("open_data", json!({ "data": "Simulated survey" }));
    run.long("regress", how);
    assert_eq!(run.results(), ["Linear regression of LOY1"]);
    // With results in front, their data is meant.
    let robust = run.long("regress", json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "errors": "hc3" }));
    assert_eq!(robust["name"], "Linear regression of LOY1 2");
    assert!(run.fails("regress", json!({ "dependent": "LOY1" })).starts_with("Choose"));
    assert!(run.fails("regress", json!({ "dependent": "LOY1", "independent": ["LOY1"] })).contains("LOY1"));
    assert!(run.fails("regress", json!({ "dependent": "LOY1", "independent": ["Nothing"] })).contains("Nothing"));
    assert!(run.fails("regress", json!({ "dependent": "LOY1", "independent": ["SAT1"], "level": 2.0 })).contains("level"));
    assert!(run.fails("regress", json!({ "dependent": "LOY1", "independent": ["SAT1"], "colour": 1 })).contains("colour"));
}

#[test]
fn groups_and_filters_choose_the_rows() {
    let mut run = survey();
    run.long("make_groups", json!({ "variables": ["customer"] }));
    let groups = run.long("list_groups", json!({}));
    let one = groups["groups"].as_array().unwrap().iter().find(|g| g["name"].as_str().unwrap().starts_with("customer")).unwrap()["name"].clone();
    run.long("regress", json!({ "dependent": "LOY1", "independent": ["SAT1"], "group": one }));
    let group = used(&mut run);
    let all = run.long("regress", json!({ "data": "Simulated survey", "dependent": "LOY1", "independent": ["SAT1"] }));
    assert_eq!(all["rows"], Value::Null, "{all}");
    let all = used(&mut run);
    assert!(group > 100.0 && group < all, "{group} of {all}");
    run.ask("open_data", json!({ "data": "Simulated survey" }));
    run.long("filter_data", json!({ "conditions": [{ "variable": "age", "test": "at_least", "values": [40] }] }));
    let some = run.long("regress", json!({ "dependent": "LOY1", "independent": ["SAT1"], "filtered": true }));
    assert!(some["rows"].as_str().unwrap().contains("age"), "{some}");
    let some = used(&mut run);
    assert!(some > 100.0 && some < all, "{some} of {all}");
}

#[test]
fn a_regression_becomes_a_model() {
    let mut run = survey();
    run.long("regress", json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "categories": ["region"], "copulas": ["SAT1"] }));
    let all = ["Coefficients", "Coefficients", "SAT1", "Coefficient"];
    let (ours, east) = (run.number(None, all), run.number(None, ["Coefficients", "Coefficients", "region: East", "Coefficient"]));
    let made = run.long("make_model_of_regression", json!({}));
    let dummies = made["variables"].as_array().unwrap().len();
    assert_eq!((&made["model"]["name"], dummies), (&json!("Model of LOY1"), 3), "{made}");
    assert_eq!(made["model"]["problems"], json!([]), "{made}");
    assert_eq!(made["model"]["paths"].as_array().unwrap().len(), 5, "{made}");

    // Regressions of this model are the very same one.
    run.long("analyze_paths", json!({ "metric": "unstandardized", "samples": 100, "seed": 1 }));
    near(run.number(None, ["Coefficients", "LOY1", "SAT1", "Coefficient"]), ours, 1e-9);
    near(run.number(None, ["Coefficients", "LOY1", "region: East", "Coefficient"]), east, 1e-9);

    // The dummy variables are used again, and CB-SEM has no copulas.
    let other = run.long("make_model_of_regression", json!({ "results": "Linear regression of LOY1", "kind": "cb_sem", "name": "With CB-SEM" }));
    assert_eq!((&other["variables"], &other["model"]["problems"]), (&json!([]), &json!([])), "{other}");
    assert!(other["lost"].as_str().unwrap().contains("Gaussian copula"), "{other}");
    run.long("estimate_cbsem", json!({}));
    assert!(run.fails("make_model_of_regression", json!({})).contains("Only a linear regression"));

    // One step back takes the model, and another one its variables with the first.
    run.ask("undo", json!({}));
    run.ask("undo", json!({}));
    let gone = run.fails("read_data", json!({ "data": "Simulated survey", "variables": [made["variables"][0]] }));
    assert!(gone.contains("no variable"), "{gone}");
    assert!(run.fails("read_model", json!({ "model": "Model of LOY1" })).contains("no model"));
}

#[test]
fn what_a_regression_predicts_becomes_variables() {
    let mut run = survey();
    run.long("regress", json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "categories": ["region"] }));
    assert_eq!(added(&mut run), ["LOY1 predicted", "LOY1 residual"]);
    assert_eq!(run.project()["undo"], "Add predictions");
    let read = run.ask("read_data", json!({ "variables": ["LOY1 predicted", "LOY1 residual"], "rows": 2 }));
    near(read["rows"][0]["values"][0].as_f64().unwrap(), 6.175668342, 1e-6);
    near(read["rows"][1]["values"][1].as_f64().unwrap(), -0.4838594293, 1e-6);

    run.long("regress_logistic", json!({ "dependent": "customer", "independent": ["SAT1", "age"] }));
    near(run.number(None, ["Coefficients", "Coefficients", "SAT1", "Coefficient"]), 0.068724081895, 1e-8);
    assert_eq!(added(&mut run), ["customer probability"]);
    let read = run.ask("read_data", json!({ "variables": ["customer probability"], "rows": 1 }));
    near(read["rows"][0]["values"][0].as_f64().unwrap(), 0.4997621714, 1e-6);
}

#[test]
fn a_bootstrap_and_necessary_conditions_repeat_with_a_seed() {
    let mut run = survey();
    let how = json!({ "dependent": "LOY1", "independent": ["SAT1"], "samples": 500, "seed": 3 });
    let done = patient(&mut run, "bootstrap_regression", how.clone());
    assert_eq!(done["method"], "Regression bootstrapping", "{done}");
    patient(&mut run, "bootstrap_regression", how);
    assert_eq!(run.results().len(), 1);
    assert!(run.fails("add_scores_to_data", json!({})).contains("nothing that could be added"));

    let how = json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "permutations": 200, "seed": 3 });
    let done = patient(&mut run, "find_necessary_conditions", how);
    assert_eq!(done["name"], "Necessary conditions for LOY1");
    let d = run.number(None, ["Effect sizes", "Effect sizes, CE-FDH", "SAT1", "Effect size d"]);
    assert!((0.0..1.0).contains(&d), "{d}");
    assert!(run.fails("find_necessary_conditions", json!({ "dependent": "LOY1" })).contains("condition"));
}

/// Results that have no model don't show one, and can't be a picture of one.
/// A regression shows its variables with their coefficients.
#[test]
fn results_without_a_model_are_shown_exported_and_kept() {
    let mut run = survey();
    let folder = run.0.app.projects_folder().with_file_name("Files");
    std::fs::create_dir_all(&folder).unwrap();
    let at = |name: &str| folder.join(name).display().to_string();
    patient(&mut run, "find_necessary_conditions", json!({ "dependent": "LOY1", "independent": ["SAT1"], "permutations": 0 }));
    assert!(run.fails("open_results", json!({ "section": "Model" })).contains("no model"));
    run.ask("open_results", json!({ "section": "Bottlenecks" }));
    assert!(run.fails("export_results", json!({ "path": at("needed.png") })).contains("no model"));
    run.long("export_results", json!({ "path": at("needed.html") }));
    let page = std::fs::read_to_string(at("needed.html")).unwrap();
    assert!(page.contains("Necessary conditions for LOY1") && !page.contains("#model"));
    run.long("export_results", json!({ "path": at("needed.xlsx") }));

    run.long("regress", json!({ "data": "Simulated survey", "dependent": "LOY1", "independent": ["SAT1"] }));
    run.ask("open_results", json!({ "section": "Model" }));
    run.long("export_results", json!({ "path": at("regression.png") }));
    run.long("export_results", json!({ "path": at("regression.html") }));
    assert!(std::fs::read_to_string(at("regression.html")).unwrap().contains("#model"));

    // A project with them opens again.
    let name = run.project()["name"].clone();
    run.ask("close_project", json!({}));
    run.ask("open_project", json!({ "project": name }));
    run.ask("open_results", json!({ "results": "Linear regression of LOY1" }));
    assert!(run.number(None, ["Coefficients", "Coefficients", "SAT1", "Coefficient"]) > 0.0);
    // So do results whose data is gone.
    run.ask("delete_data", json!({ "data": "Simulated survey" }));
    run.ask("open_results", json!({ "results": "Linear regression of LOY1" }));
    assert!(run.number(None, ["Coefficients", "Coefficients", "SAT1", "Coefficient"]) > 0.0);
}

/// A person fills in the window, and it comes up again as it was left.
#[test]
fn a_window_fills_in_the_command() {
    let mut run = survey();
    run.ask("open_data", json!({ "data": "Simulated survey", "page": "variables" }));
    run.ask("select_variables", json!({ "variables": ["SAT1", "TRUST1"] }));
    run.ask("open_dialog", json!({ "dialog": "regress" }));
    run.press("Calculate");
    assert!(run.results().is_empty(), "there is nothing to explain yet");
    run.choose("Dependent variable", "LOY1");
    run.press("Calculate");
    run.wait();
    assert_eq!(run.results(), ["Linear regression of LOY1"]);
    near(run.number(None, ["Coefficients", "Coefficients", "SAT1", "Coefficient"]), 0.37, 0.05);
    assert_eq!(run.ask("app_status", json!({}))["dialogs"], json!([]));

    // Another method takes over what this one was told.
    run.ask("open_dialog", json!({ "dialog": "bootstrap_regression" }));
    let seen = shown(&mut run);
    assert!(seen.iter().any(|t| t == "LOY1") && seen.iter().any(|t| t.contains("2 chosen") || t == "SAT1"), "{seen:?}");
}

/// Older versions can open a project that has none of this.
#[test]
fn projects_say_which_version_they_need() {
    let mut run = survey();
    let file = std::path::Path::new(run.project()["folder"].as_str().unwrap()).join("project.json");
    let format = || serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap()["format"].as_u64().unwrap();
    assert!(format() < 7);
    run.long("regress", json!({ "dependent": "LOY1", "independent": ["SAT1"] }));
    assert_eq!(format(), 7);
    run.long("regress", json!({ "dependent": "LOY1", "independent": ["SAT1"], "copulas": ["SAT1"] }));
    assert_eq!(format(), 8);
}

#[test]
fn a_regression_can_have_copulas() {
    let mut run = survey();
    let how = json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "copulas": ["SAT1"] });
    let done = run.long("regress", how);
    assert!(done.to_string().contains("Endogeneity") && done.to_string().contains("Take those of a bootstrap"), "{done}");
    assert!(!done.to_string().contains("HC3") && !done.to_string().contains("nearly the same"), "{done}");
    let copula = run.number(None, ["Endogeneity", "Gaussian copulas", "SAT1", "Copula"]);
    near(run.number(None, ["Coefficients", "Coefficients", "GC (SAT1)", "Coefficient"]), copula, 1e-12);
    let how = json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "copulas": ["SAT1"], "samples": 200, "seed": 3 });
    let done = patient(&mut run, "bootstrap_regression", how);
    assert_eq!(done["method"], "Regression bootstrapping", "{done}");
    near(run.number(None, ["Coefficients", "Coefficients", "GC (SAT1)", "Original sample (O)"]), copula, 1e-12);
    assert!(run.fails("regress", json!({ "dependent": "LOY1", "independent": ["SAT1"], "copulas": ["age"] })).contains("among the independent variables"));
}
