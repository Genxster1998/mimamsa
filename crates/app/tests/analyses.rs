//! The methods that build on PLS-SEM, run through commands as AI does.

mod common;

use common::{Run, near};
use serde_json::{Value, json};

/// The example with two groups of customers.
fn grouped() -> Run {
    let mut run = Run::example();
    let all: Vec<String> = groups(&mut run);
    run.ask("delete_groups", json!({ "groups": all }));
    run.long("make_groups", json!({ "variables": ["customer"] }));
    run
}

fn groups(run: &mut Run) -> Vec<String> {
    let all = run.long("list_groups", json!({}));
    all["groups"].as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap().into()).collect()
}

fn titles(of: &Value) -> Vec<&str> {
    of["sections"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap()).collect()
}

/// Waits for a job that takes longer than one answer.
fn patient(run: &mut Run, name: &str, arguments: Value) -> Value {
    let mut done = run.ask(name, arguments);
    while done["finished"] == false {
        done = run.ask("wait_for_job", json!({ "job": done["job"] }));
    }
    done["result"].clone()
}

#[test]
fn predictions_are_tested() {
    let mut run = Run::example();
    let done = patient(&mut run, "predict_pls", json!({ "repeats": 2, "seed": 5 }));
    assert_eq!((&done["name"], &done["method"]), (&json!("Loyalty, PLSpredict"), &json!("PLSpredict")));
    assert_eq!(titles(&done)[..3], ["Indicator predictions", "Construct predictions", "Predictive ability test (CVPAT)"]);
    let q2 = run.number(None, ["Indicator predictions", "Errors of predictions", "SAT1", "Q²predict"]);
    assert!(q2 > 0.05 && q2 < 0.6, "{q2}");
    // The same seed again only brings up what is there.
    patient(&mut run, "predict_pls", json!({ "repeats": 2, "seed": 5 }));
    assert_eq!(run.results().len(), 1);
    // More is known about loyalty from satisfaction itself than from what leads to that.
    let of = |run: &mut Run| run.number(None, ["Construct predictions", "Construct predictions", "LOY", "Q²predict"]);
    let earliest = of(&mut run);
    patient(&mut run, "predict_pls", json!({ "repeats": 2, "seed": 5, "antecedents": "direct" }));
    assert!(of(&mut run) > earliest + 0.05, "{earliest}");
    let settings = run.ask("read_results", json!({ "sections": ["Settings"] })).to_string();
    assert!(settings.contains("Direct antecedents") && run.results().len() == 2, "{settings}");
    // What is read without naming a section is what such results are about.
    let read = run.ask("read_results", json!({}));
    assert_eq!(read["sections"][0]["title"], "Indicator predictions", "{read}");

    // Another model of the same data, with one path less.
    run.ask("open_model", json!({ "model": "Loyalty" }));
    run.ask("copy_model", json!({ "name": "Simpler" }));
    run.ask("delete_from_model", json!({ "parts": { "paths": [{ "from": "TRUST", "to": "LOY" }] } }));
    let done = patient(&mut run, "compare_models", json!({ "model": "Loyalty", "with": "Simpler", "repeats": 2, "seed": 5 }));
    assert_eq!(done["name"], "Loyalty, Model comparison");
    let bic = |run: &mut Run, name: &str| run.number(None, ["Model selection", "BIC", "LOY", name]);
    near(bic(&mut run, "Akaike weight, Loyalty") + bic(&mut run, "Akaike weight, Simpler"), 1.0, 1e-9);
    assert!(run.fails("compare_models", json!({ "model": "Loyalty", "with": "Loyalty" })).contains("itself"));
    assert!(run.fails("compare_models", json!({ "model": "Loyalty", "with": "Nothing" })).contains("no model called Nothing"));
}

#[test]
fn a_moderator_with_two_answers_is_held_at_both() {
    let mut run = Run::theory();
    run.ask("change_variables", json!({ "changes": [{ "variables": ["customer"], "labels": [{ "value": 1, "label": "New" }, { "value": 2, "label": "Returning" }] }] }));
    let moderation = json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["Customer"] }] });
    for model in ["Loyalty", "Theory"] {
        run.ask("open_model", json!({ "model": model }));
        run.ask("add_constructs", json!({ "constructs": [{ "name": "Customer", "indicators": ["customer"] }] }));
        run.ask("add_moderators", moderation.clone());
    }
    let (path, places) = ("SAT → LOY, moderated by Customer", ["At 1 (New)", "At 2 (Returning)"]);
    let (direct, indirect) = ("Conditional direct effects at 1 (New) and 2 (Returning)", "Conditional indirect effects at 1 (New) and 2 (Returning)");
    run.long("estimate_pls", json!({ "model": "Loyalty" }));
    let held = places.map(|at| run.number(None, ["Simple slopes", direct, path, at]));
    assert!(held[1] - held[0] > 0.2, "{held:?}");
    let first = run.path("TRUST → SAT");
    near(run.number(None, ["Simple slopes", indirect, "TRUST → SAT → LOY, moderated by Customer", places[0]]), first * held[0], 1e-9);

    run.long("bootstrap_pls", json!({ "model": "Loyalty", "samples": 200, "seed": 1 }));
    near(run.number(None, ["Simple slopes", "Conditional direct effects", &format!("{path}, at 1 (New)"), "Original sample (O)"]), held[0], 1e-6);

    run.long("add_group", json!({ "data": "Simulated survey", "name": "Younger", "conditions": [{ "variable": "age", "test": "less_than", "values": [45] }] }));
    run.long("add_group", json!({ "data": "Simulated survey", "name": "Older", "conditions": [{ "variable": "age", "test": "at_least", "values": [45] }] }));
    patient(&mut run, "compare_groups", json!({ "model": "Loyalty", "groups": ["Younger", "Older"], "samples": 200, "seed": 7 }));
    assert!(run.number(None, ["Simple slopes", "Bootstrap MGA", &format!("{path}, at 2 (Returning)"), "Two-tailed p value"]) <= 1.0);

    // One indicator has no error that its products could share, so this can be estimated.
    run.long("estimate_cbsem", json!({ "model": "Theory" }));
    let at = |run: &mut Run, place: &str| run.number(None, ["Simple slopes", "Conditional direct effects", &format!("{path}, at {place}"), "Unstandardized"]);
    assert!(at(&mut run, "2 (Returning)") - at(&mut run, "1 (New)") > 0.2);
}

#[test]
fn groups_are_compared() {
    let mut run = grouped();
    let all = groups(&mut run);
    let two = json!([all[0], all[1]]);
    let done = patient(&mut run, "permute_groups", json!({ "model": "Loyalty", "groups": two, "samples": 200, "seed": 7 }));
    assert_eq!(done["rows"], format!("{} and {}", all[0], all[1]));
    assert_eq!(titles(&done)[..2], ["Measurement invariance (MICOM)", "Path coefficients"]);
    let of = |run: &mut Run, section: &str, table: &str, column: &str| run.number(None, [section, table, "SAT → LOY", column]);
    let apart = of(&mut run, "Path coefficients", "Path coefficients", "Original difference");
    let p = of(&mut run, "Path coefficients", "Path coefficients", "P values");
    assert!((0.0..=1.0).contains(&p), "{p}");

    let done = patient(&mut run, "compare_groups", json!({ "model": "Loyalty", "groups": two, "samples": 200, "seed": 7 }));
    assert_eq!(done["method"], "Multigroup analysis");
    near(of(&mut run, "Path coefficients", "Bootstrap MGA", "Difference"), apart, 0.02);
    // Each group alone gives the same numbers as in the comparison.
    let first = of(&mut run, "Path coefficients", "Bootstrap MGA", &format!("Original ({})", all[0]));
    run.long("estimate_pls", json!({ "model": "Loyalty", "group": all[0] }));
    near(run.path("SAT → LOY"), first, 1e-9);

    let problem = run.fails("permute_groups", json!({ "model": "Loyalty", "groups": [all[0], "Nobody"] }));
    assert!(problem.contains("no group called Nobody") && problem.contains(&all[1]), "{problem}");
    assert!(run.fails("permute_groups", json!({ "model": "Loyalty", "groups": [all[0], all[0]] })).contains("different groups"));
    // Nobody can be in both.
    run.long("add_group", json!({ "data": "Simulated survey", "name": "Everyone", "conditions": [{ "variable": "SAT1", "test": "is_not_missing" }] }));
    let problem = run.fails("permute_groups", json!({ "model": "Loyalty", "groups": [all[0], "Everyone"] }));
    assert!(problem.contains("don't overlap"), "{problem}");
}

/// Several groups are the same as each of them by itself.
#[test]
fn several_groups_stand_side_by_side() {
    let mut run = grouped();
    let all = groups(&mut run);
    let format = |run: &mut Run| {
        let file = std::path::Path::new(run.project()["folder"].as_str().unwrap()).join("project.json");
        serde_json::from_str::<Value>(&std::fs::read_to_string(file).unwrap()).unwrap()["format"].as_u64().unwrap()
    };
    run.ask("open_model", json!({ "model": "Loyalty" }));
    let mut alone = Vec::new();
    for group in [Value::Null, json!(all[0]), json!(all[1])] {
        run.long("estimate_pls", json!({ "model": "Loyalty", "group": group }));
        alone.push(run.path("SAT → LOY"));
    }
    assert!((alone[1] - alone[2]).abs() > 1e-6 && format(&mut run) < 8);

    let done = run.long("estimate_pls", json!({ "model": "Loyalty", "groups": all, "with_all": true, "name": "Each" }));
    let names = ["All rows", &all[0], &all[1]];
    assert_eq!((&done["name"], &done["groups"], format(&mut run)), (&json!("Each"), &json!(names), 8), "{done}");
    for (name, alone) in names.iter().zip(&alone) {
        near(run.number(Some("Each"), ["Path coefficients", "Path coefficients", "SAT → LOY", &format!("Path coefficient ({name})")]), *alone, 1e-12);
        let read = run.ask("read_results", json!({ "results": "Each", "group": name, "sections": ["Path coefficients"], "decimals": 10 }));
        let rows = read["sections"][0]["tables"][0]["rows"].as_array().unwrap();
        near(rows.iter().find(|r| r["name"] == "SAT → LOY").unwrap()["cells"][0].as_f64().unwrap(), *alone, 1e-9);
    }

    // The same part is shown of another group, and the model only of one.
    assert!(run.fails("open_results", json!({ "section": "Model" })).contains("Turn to one of the groups"));
    run.ask("open_results", json!({ "section": "R-square" }));
    let turned = run.ask("open_results", json!({ "group": all[1] }));
    assert_eq!((&turned["shown"]["group"], &turned["shown"]["section"]), (&json!(all[1]), &json!("R-square")), "{turned}");
    assert_eq!(run.ask("open_results", json!({ "section": "Model" }))["shown"]["section"], "Model");
    assert!(run.fails("open_results", json!({ "group": "Nobody" })).contains(&all[0]));

    // Scores go to the rows of the group that is shown.
    let added = run.long("add_scores_to_data", json!({}));
    let score = added["variables"][0]["name"].clone();
    let rows =
        |run: &mut Run, group: Value| run.long("describe_data", json!({ "data": "Simulated survey", "variables": [score], "group": group }))["variables"][0]["statistics"]["answers"].as_u64().unwrap();
    let (every, own) = (rows(&mut run, Value::Null), rows(&mut run, json!(all[1])));
    assert!(own > 100 && every == own, "{own} of {every}");
    run.ask("open_results", json!({ "results": "Each", "group": null }));
    assert!(run.fails("add_scores_to_data", json!({ "results": "Each" })).contains("Turn to one of them"));

    // One group is nothing special, and all of this is a step that stays.
    let one = run.long("estimate_pls", json!({ "model": "Loyalty", "groups": [all[0]] }));
    assert!(one["groups"].is_null() && one["rows"] == json!(all[0]), "{one}");
    near(run.path("SAT → LOY"), alone[1], 1e-12);

    for (wrong, says) in [
        (json!({ "model": "Loyalty", "groups": all, "group": all[0] }), "not both"),
        (json!({ "model": "Loyalty", "groups": [all[0], all[0]] }), "twice"),
        (json!({ "model": "Loyalty", "groups": [all[0], "Nobody"] }), "no group called Nobody"),
    ] {
        let problem = run.fails("estimate_pls", wrong);
        assert!(problem.contains(says), "{problem}");
    }
    // A group that can't be calculated is named.
    run.long("add_group", json!({ "data": "Simulated survey", "name": "Very few", "conditions": [{ "variable": "id", "test": "at_most", "values": [3] }] }));
    let problem = run.fails("estimate_pls", json!({ "model": "Loyalty", "groups": [all[0], "Very few"] }));
    assert!(problem.contains("Very few: "), "{problem}");
}

#[test]
fn most_methods_go_through_several_groups() {
    let mut run = grouped();
    let all = groups(&mut run);
    run.ask("open_model", json!({ "model": "Loyalty" }));
    run.ask("copy_model", json!({ "model": "Loyalty", "name": "Theory", "kind": "cb_sem" }));
    let names: Vec<String> = run.ask("read_model", json!({ "model": "Theory" }))["constructs"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().into()).collect();
    run.ask("change_constructs", json!({ "model": "Theory", "changes": [{ "constructs": names, "measurement": "reflective" }] }));
    let folder = std::path::PathBuf::from(run.project()["folder"].as_str().unwrap()).join("files");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, how) in [
        ("bootstrap_pls", json!({ "model": "Loyalty", "samples": 100, "seed": 1 })),
        ("predict_pls", json!({ "model": "Loyalty", "repeats": 1, "seed": 1 })),
        ("blindfold_pls", json!({ "model": "Loyalty" })),
        ("analyze_paths", json!({ "model": "Loyalty", "samples": 100, "seed": 1 })),
        ("estimate_cbsem", json!({ "model": "Theory" })),
        ("bootstrap_cbsem", json!({ "model": "Theory", "samples": 100, "seed": 1 })),
        ("regress", json!({ "data": "Simulated survey", "dependent": "LOY1", "independent": ["SAT1", "TRUST1"] })),
        ("summarize_variables", json!({ "data": "Simulated survey", "variables": ["age", "LOY1"] })),
        ("find_factors", json!({ "data": "Simulated survey", "variables": ["SAT1", "SAT2", "SAT3", "LOY1", "LOY2", "LOY3"] })),
    ] {
        let mut each = how.clone();
        each["groups"] = json!(all);
        let done = patient(&mut run, name, each);
        assert_eq!(done["groups"], json!(all), "{name}: {done}");
        let several = run.ask("read_results", json!({ "sections": [], "group": all[1] }));
        assert!(!titles(&done).is_empty(), "{name} has nothing side by side");
        // The same seed gives the same numbers, whether the group is alone or not.
        let mut one = how;
        one["group"] = json!(all[1]);
        let title = titles(&done)[0].to_string();
        let read = |run: &mut Run, how: Value| run.ask("read_results", how)["sections"].clone();
        let of_it = read(&mut run, json!({ "sections": [title], "group": all[1], "decimals": 8 }));
        for ending in ["html", "xlsx"] {
            let path = folder.join(format!("{name}.{ending}"));
            run.long("export_results", json!({ "path": path.display().to_string() }));
            assert!(std::fs::metadata(&path).unwrap().len() > 5_000, "{name}: {several}");
        }
        patient(&mut run, name, one);
        assert_eq!(read(&mut run, json!({ "sections": [title], "decimals": 8 })), of_it, "{name}");
    }
    // A picture is of one group.
    run.long("estimate_pls", json!({ "model": "Loyalty", "groups": all }));
    let path = folder.join("model.svg").display().to_string();
    assert!(run.fails("export_results", json!({ "path": path })).contains("Turn to one of the groups"));
    run.ask("open_results", json!({ "group": all[0] }));
    run.long("export_results", json!({ "path": path }));

    // Those that compare groups themselves, or look for some, don't take several.
    for name in ["fimix_segments", "permute_groups"] {
        assert!(run.try_it(name, json!({ "model": "Loyalty", "groups": all, "with_all": true })).is_err(), "{name}");
    }
}

#[test]
fn a_person_chooses_several_groups() {
    let mut run = Run::example();
    run.ask("open_model", json!({ "model": "Loyalty" }));
    run.ask("open_dialog", json!({ "dialog": "estimate_pls" }));
    run.press("Rows");
    run.press("Several groups");
    let shows = |run: &mut Run, name: &str| run.nodes().iter().any(|n| [n.label(), n.value()].contains(&Some(name)));
    assert!(shows(&mut run, "Returning customers"));
    run.press("Calculate");
    run.wait();
    let shown = |run: &mut Run| run.ask("open_results", json!({}));
    let done = shown(&mut run);
    let two = done["groups"].as_array().unwrap().clone();
    assert!(two.len() == 2 && done["shown"]["group"].is_null(), "{done}");
    for name in [two[1].as_str().unwrap(), two[0].as_str().unwrap()] {
        run.press(name);
        assert_eq!(shown(&mut run)["shown"]["group"], name);
    }
    assert!(run.nodes().iter().any(|n| n.label() == Some("Add scores to the data") && !n.is_disabled()));
    run.press("Side by side");
    assert!(run.nodes().iter().all(|n| n.label() != Some("Add scores to the data") || n.is_disabled()));
    assert!(shown(&mut run)["shown"]["group"].is_null());
}

#[test]
fn what_to_improve_is_on_a_map() {
    let mut run = Run::example();
    run.long("map_importance", json!({ "target": "LOY", "lowest": 1, "highest": 7 }));
    let importance = run.number(None, ["Importance-performance map", "Constructs", "SAT", "Importance"]);
    let performance = run.number(None, ["Importance-performance map", "Constructs", "SAT", "Performance"]);
    assert!(importance > 0.0 && (0.0..100.0).contains(&performance));
    // Without a range, answers say what is possible. They reach from 1 to 7 here.
    run.long("map_importance", json!({ "model": "Loyalty", "target": "LOY" }));
    near(run.number(None, ["Importance-performance map", "Constructs", "SAT", "Performance"]), performance, 1e-9);
    assert!(run.fails("map_importance", json!({ "model": "Loyalty", "target": "QUAL" })).contains("No path leads to QUAL"));
    assert!(run.fails("map_importance", json!({ "model": "Loyalty", "target": "LOY", "lowest": 7, "highest": 1 })).contains("above the lowest"));
    assert!(run.fails("map_importance", json!({ "model": "Loyalty", "target": "LOY", "lowest": 7 })).contains("or neither"));
}

#[test]
fn segments_become_groups() {
    let mut run = Run::example();
    let done = patient(&mut run, "fimix_segments", json!({ "segments": 3, "starts": 5, "seed": 3 }));
    assert_eq!(titles(&done)[..3], ["Number of segments", "2 segments", "3 segments"]);
    let sizes = run.number(None, ["2 segments", "Sizes", "Segment 1", "Rows"]);
    assert!(run.fails("add_segments_to_data", json!({})).contains("2, 3"));
    let added = run.long("add_segments_to_data", json!({ "segments": 2 }));
    assert_eq!((&added["variable"]["name"], &added["groups"]), (&json!("Segment of 2"), &json!(["Segment 1 of 2", "Segment 2 of 2"])));
    let counted = run.long("list_groups", json!({}));
    let first = counted["groups"].as_array().unwrap().iter().find(|g| g["name"] == "Segment 1 of 2").unwrap();
    assert_eq!(first["rows"].as_f64().unwrap(), sizes);
    // The same again gets another name.
    let added = run.long("add_segments_to_data", json!({ "results": done["name"], "segments": 2 }));
    assert_eq!((&added["variable"]["name"], &added["groups"][0]), (&json!("Segment of 2 (2)"), &json!("Segment 1 of 2 (2)")));

    let done = patient(&mut run, "pos_segments", json!({ "model": "Loyalty", "segments": 2, "starts": 1, "depth": 5, "seed": 3, "target": "LOY" }));
    assert_eq!(done["method"], "PLS-POS");
    assert!(run.fails("pos_segments", json!({ "model": "Loyalty", "segments": 1 })).contains("between 2 and 10"));
    run.long("estimate_pls", json!({ "model": "Loyalty" }));
    assert!(run.fails("add_segments_to_data", json!({})).contains("no segments"));
}

#[test]
fn other_methods_have_their_commands() {
    let mut run = Run::example();
    let done = patient(&mut run, "test_tetrads", json!({ "samples": 200, "level": 0.1, "seed": 3 }));
    assert!(titles(&done).contains(&"Tetrads of QUAL") && done["notes"][0].as_str().unwrap().contains("left out"));
    let done = run.long("find_components", json!({ "model": "Loyalty" }));
    assert_eq!(titles(&done)[0], "Components");
    near(run.number(None, ["Components", "Eigenvalues", "20", "Added up (%)"]), 100.0, 1e-9);
    run.long("find_components", json!({ "model": "Loyalty", "components": 2 }));
    assert!(run.fails("read_results", json!({ "sections": ["Nothing"] })).contains("Component loadings"));
    // Also for covariance-based models, which the other methods aren't for.
    run.ask("copy_model", json!({ "model": "Loyalty", "name": "Theory", "kind": "cb_sem" }));
    run.long("find_components", json!({ "model": "Theory" }));
    assert!(run.fails("predict_pls", json!({ "model": "Theory" })).contains("is a CB-SEM model"));
    let done = run.long("blindfold_pls", json!({ "model": "Loyalty" }));
    assert_eq!(done["method"], "Blindfolding");
    assert!(run.number(None, ["Cross-validated redundancy", "Cross-validated redundancy", "SAT", "Q² (=1−SSE/SSO)"]) > 0.1);
    // Scores are those of the model, also from here.
    let scores = run.long("add_scores_to_data", json!({}));
    assert_eq!(scores["variables"].as_array().unwrap().len(), 6);
}

#[test]
fn copulas_are_marked_and_tested() {
    let mut run = Run::example();
    let before = run.ask("read_model", json!({}));
    assert!(before["paths"].as_array().unwrap().iter().all(|p| p["copula"] == false));
    let path = json!([{ "from": "SAT", "to": "LOY" }]);
    let now = run.ask("set_copulas", json!({ "paths": path, "on": true }));
    assert!(now["paths"].as_array().unwrap().iter().any(|p| p["from"] == "SAT" && p["copula"] == true));
    run.long("estimate_pls", json!({}));
    let copula = run.number(None, ["Endogeneity", "Gaussian copulas", "SAT → LOY", "Copula"]);
    assert!(copula.abs() < 1.0);
    patient(&mut run, "bootstrap_pls", json!({ "samples": 200, "seed": 1 }));
    let p = run.number(None, ["Path coefficients", "Path coefficients", "GC (SAT) → LOY", "P values"]);
    assert!((0.0..=1.0).contains(&p));
    run.ask("undo", json!({}));
    assert_eq!(run.ask("read_model", json!({ "model": "Loyalty" }))["paths"], before["paths"]);
    assert!(run.fails("set_copulas", json!({ "model": "Loyalty", "paths": path, "on": false })).contains("doesn't have"));
}

#[test]
fn higher_orders_take_two_stages() {
    let mut run = Run::example();
    run.ask("add_higher_order", json!({ "name": "VALUE", "parts": ["QUAL", "PRICE"], "measurement": "formative" }));
    let parts = json!({ "parts": { "paths": [{ "from": "QUAL", "to": "TRUST" }, { "from": "QUAL", "to": "SAT" }, { "from": "PRICE", "to": "SAT" }] } });
    run.ask("delete_from_model", parts);
    run.ask("add_paths", json!({ "paths": [{ "from": "VALUE", "to": "TRUST" }, { "from": "VALUE", "to": "SAT" }] }));
    run.long("estimate_pls", json!({}));
    let weight = run.number(None, ["Higher-order constructs", "Parts of higher-order constructs", "QUAL → VALUE", "Path coefficient"]);
    assert!(weight > 0.0);

    // Its parts explain it completely, which hides other paths to it.
    run.ask("add_paths", json!({ "model": "Loyalty", "paths": [{ "from": "SWITCH", "to": "VALUE" }] }));
    let hidden = run.long("estimate_pls", json!({ "model": "Loyalty" }));
    assert!(hidden["notes"].to_string().contains("The parts of VALUE explain it completely"), "{}", hidden["notes"]);
    run.ask("undo", json!({}));

    let made = run.long("make_two_stages", json!({ "model": "Loyalty" }));
    let second = &made["second"];
    assert_eq!(made["left_out"], json!([]));
    assert_eq!(second["name"], "Loyalty, stage 2");
    let value = second["constructs"].as_array().unwrap().iter().find(|c| c["name"] == "VALUE").unwrap().clone();
    assert_eq!((&value["indicators"], &value["measurement"]), (&json!(["QUAL", "PRICE"]), &json!("formative")));
    assert!(second["problems"].as_array().unwrap().is_empty(), "{second}");
    let models: Vec<Value> = run.project()["models"].as_array().unwrap().iter().map(|m| m["name"].clone()).collect();
    assert_eq!(models, ["Loyalty", "Loyalty, stage 1", "Loyalty, stage 2"]);
    run.long("estimate_pls", json!({}));
    assert!(run.path("VALUE → SAT") > 0.2);
    run.long("estimate_pls", json!({ "model": "Loyalty, stage 1" }));
    assert!(run.path("PRICE → TRUST").is_finite(), "parts take over the paths of the whole");
    let embedded = run.long("make_two_stages", json!({ "model": "Loyalty", "embedded": true, "name": "Embedded" }));
    let sizes: Vec<usize> = embedded["second"]["constructs"].as_array().unwrap().iter().map(|c| c["indicators"].as_array().unwrap().len()).collect();
    assert_eq!(sizes, [1, 1, 1, 1, 2]);
    assert!(run.fails("make_two_stages", json!({ "model": "Embedded" })).contains("no higher-order"));
}

#[test]
fn rows_can_be_weighted() {
    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    let plain = run.path("SAT → LOY");
    run.long("combine_variables", json!({ "data": "Simulated survey", "name": "ones", "how": "average", "variables": ["SAT1", "age"] }));
    run.long("estimate_pls", json!({ "model": "Loyalty", "weight": "ones" }));
    assert!((run.path("SAT → LOY") - plain).abs() > 1e-4, "who is more satisfied counts more");
    let read = run.ask("read_results", json!({ "sections": ["Settings"] }));
    assert!(read.to_string().contains("Rows are weighted by"));
    assert!(run.fails("estimate_pls", json!({ "model": "Loyalty", "weight": "nothing" })).contains("nothing"));
}

#[test]
fn a_person_finds_all_methods_in_a_menu() {
    let mut run = Run::example();
    run.press("More calculations");
    run.press("Importance-performance map");
    run.press("Possible answers: The same for all");
    assert!(run.nodes().iter().any(|n| [n.label(), n.value()].contains(&Some("Give the lowest and the highest possible answer."))));
    run.press("Lowest possible answer");
    run.0.person(vec![egui::Event::Text("1".into())]);
    run.press("Highest possible answer");
    run.0.person(vec![egui::Event::Text("7".into())]);
    run.press("Calculate");
    run.wait();
    assert_eq!(run.results(), ["Loyalty, Importance-performance map"]);
    // The map itself is what such results open with, and a model with its numbers else.
    let shown = |run: &mut Run| run.ask("open_results", json!({}))["shown"].clone();
    let now = shown(&mut run);
    assert_eq!((&now["section"], &now["page"]), (&json!("Importance-performance map"), &json!("Charts")), "{now}");
    run.long("blindfold_pls", json!({}));
    let now = shown(&mut run);
    assert_eq!((&now["section"], &now["page"]), (&json!("Cross-validated redundancy"), &json!("Cross-validated redundancy")), "{now}");
    run.long("estimate_pls", json!({}));
    assert_eq!(shown(&mut run)["section"], "Model");
}

#[test]
fn paths_are_worked_out_with_regressions() {
    let mut run = Run::example();
    run.ask("open_model", json!({ "model": "Loyalty" }));
    run.ask("add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
    let done = patient(&mut run, "analyze_paths", json!({ "samples": 200, "seed": 3, "metric": "mean_centred", "errors": "hc3" }));
    assert_eq!((&done["name"], &done["method"]), (&json!("Loyalty, Mediation and moderation"), &json!("Mediation and moderation")));
    let all = titles(&done);
    for title in ["Coefficients", "Model summary", "Moderated paths", "Regions of significance", "Indirect effects", "Conditional indirect effects", "Index of moderated mediation", "Total effects"] {
        assert!(all.contains(&title), "{title} is missing in {all:?}");
    }
    // At the moderator's mean, the effect is the coefficient of mean-centred scores.
    let whole = run.number(None, ["Coefficients", "LOY", "SAT", "Coefficient"]);
    near(run.number(None, ["Moderated paths", "SAT → LOY by SWITCH", "SWITCH at its mean", "Effect"]), whole, 1e-9);
    // The index is the product of the path before and that of the interaction.
    let first = run.number(None, ["Coefficients", "SAT", "QUAL", "Coefficient"]);
    let product = run.number(None, ["Coefficients", "LOY", "SAT × SWITCH", "Coefficient"]);
    near(run.number(None, ["Index of moderated mediation", "Index of moderated mediation", "QUAL → SAT → LOY, by SWITCH", "Original sample (O)"]), first * product, 1e-9);

    // The scores are the means of the indicators.
    let added = run.long("add_scores_to_data", json!({}));
    let named = added["variables"][0]["name"].as_str().unwrap().to_string();
    let construct = named.trim_end_matches(" score").to_string();
    let model = run.ask("read_model", json!({ "model": "Loyalty" }));
    let of = model["constructs"].as_array().unwrap().iter().find(|c| c["name"] == construct.as_str()).unwrap();
    let items: Vec<String> = of["indicators"].as_array().unwrap().iter().map(|i| i.as_str().or(i["variable"].as_str()).unwrap().to_string()).collect();
    let mut asked = items.clone();
    asked.push(named);
    let read = run.ask("read_data", json!({ "variables": asked, "rows": 3 }));
    let values: Vec<f64> = read["rows"][0]["values"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    near(values[..items.len()].iter().sum::<f64>() / items.len() as f64, values[items.len()], 1e-9);

    assert!(run.fails("analyze_paths", json!({ "model": "Loyalty", "controls": ["SAT1"] })).contains("SAT1 is in the model already"));
    run.ask("copy_model", json!({ "model": "Loyalty", "name": "Theory", "kind": "cb_sem" }));
    assert!(run.fails("analyze_paths", json!({ "model": "Theory" })).contains("is a CB-SEM model"));
}
