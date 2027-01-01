//! Results: calculating models through commands and with the mouse, and what
//! can be done with what comes of it.

use egui::{Event, Key, Modifiers, PointerButton, accesskit::Node, pos2, vec2};
use egui_inspection::protocol::{Request, Response};
use mimamsa::command::Object;
use mimamsa::control::{Answer, Ask, headless::Headless};
use mimamsa::settings::Home;
use serde_json::{Value, json};

struct Run(Headless);

impl Run {
    /// The example with its model in front.
    fn example() -> Self {
        let mut me = Self(Headless::for_person(Home::passing()));
        me.0.resize(vec2(1400.0, 900.0), 1.0);
        me.ask("open_example", json!({}));
        me.ask("open_model", json!({ "model": "Loyalty" }));
        me
    }

    /// A covariance-based copy of it with reflective constructs only.
    fn theory() -> Self {
        let mut me = Self::example();
        me.ask("copy_model", json!({ "name": "Theory", "kind": "cb_sem" }));
        let all: Vec<String> = me.ask("read_model", json!({}))["constructs"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().into()).collect();
        me.ask("change_constructs", json!({ "changes": [{ "constructs": all, "measurement": "reflective" }] }));
        me
    }

    fn try_it(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let arguments: Object = arguments.as_object().cloned().unwrap();
        match self.0.ask(Ask::Command { name: name.into(), arguments }) {
            Answer::Done(done) => Ok(done),
            Answer::Failed(problem) => Err(problem),
            other => panic!("{name}: {other:?}"),
        }
    }

    fn ask(&mut self, name: &str, arguments: Value) -> Value {
        self.try_it(name, arguments).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The same for a command that may take longer.
    fn long(&mut self, name: &str, arguments: Value) -> Value {
        let done = self.ask(name, arguments);
        assert_eq!(done["finished"], true, "{name}: {done}");
        done["result"].clone()
    }

    fn fails(&mut self, name: &str, arguments: Value) -> String {
        self.try_it(name, arguments).expect_err(name)
    }

    /// The number in a table of the results in front, or of others.
    fn number(&mut self, of: Option<&str>, [section, table, row, column]: [&str; 4]) -> f64 {
        let read = self.ask("read_results", json!({ "results": of, "sections": [section], "decimals": 10 }));
        let tables = read["sections"][0]["tables"].as_array().unwrap();
        let table = tables.iter().find(|t| t["title"] == table).unwrap_or_else(|| panic!("{section} has no {table}: {tables:?}"));
        let at = table["columns"].as_array().unwrap().iter().position(|c| c == column).unwrap_or_else(|| panic!("no {column} in {}", table["columns"]));
        let row = table["rows"].as_array().unwrap().iter().find(|r| r["name"] == row).unwrap_or_else(|| panic!("no {row} in {table}"));
        row["cells"][at].as_f64().unwrap_or_else(|| panic!("{row}"))
    }

    fn path(&mut self, name: &str) -> f64 {
        self.number(None, ["Path coefficients", "Path coefficients", name, "Path coefficient"])
    }

    /// Until what was begun with the mouse is done.
    fn wait(&mut self) {
        while !self.0.app.jobs.running.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            self.0.settle();
        }
    }

    fn project(&mut self) -> Value {
        self.ask("app_status", json!({}))["project"].clone()
    }

    /// The names of all results.
    fn results(&mut self) -> Vec<String> {
        self.project()["results"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().into()).collect()
    }

    fn nodes(&mut self) -> Vec<Node> {
        match self.0.ask(Ask::Screen(Request::GetTree)) {
            Answer::Screen(Response::Tree { accesskit: Some(tree), .. }) => tree.nodes.into_iter().map(|(_, n)| n).collect(),
            other => panic!("no tree: {other:?}"),
        }
    }

    /// Presses the last control of this name: that of a pop-up window, if one is open.
    fn press(&mut self, name: &str) {
        let nodes = self.nodes();
        let node = nodes.iter().rfind(|n| [n.label(), n.value()].contains(&Some(name)) && n.bounds().is_some()).unwrap_or_else(|| panic!("nothing is called {name}"));
        let b = node.bounds().unwrap();
        let pos = pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        let press = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.0.person(vec![Event::PointerMoved(pos), press(true), press(false), Event::PointerGone]);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.0.person(vec![Event::ModifiersChanged(modifiers), event(true), event(false), Event::ModifiersChanged(Modifiers::NONE)]);
    }
}

fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} isn't {b}");
}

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
