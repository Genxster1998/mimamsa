//! Projects and data, as commands use them: with the simulated survey, whose
//! right results are known.

use std::path::PathBuf;

use mimamsa::app::App;
use mimamsa::command::{self, Object};
use mimamsa::settings::Home;
use serde_json::{Value, json};

struct Run {
    app: App,
    home: Home,
}

impl Run {
    fn new() -> Self {
        let home = Home::passing();
        Self { app: App::new(&egui::Context::default(), home.clone()), home }
    }

    /// With the simulated survey imported.
    fn survey() -> Self {
        let mut run = Self::new();
        let done = run.long("import_data", json!({ "path": survey(), "name": "survey" }));
        assert_eq!((&done["rows"], &done["variables"], &done["notes"]), (&json!(500), &json!(24), &json!([])));
        run
    }

    fn try_it(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let arguments: Object = arguments.as_object().cloned().unwrap();
        let result = command::run(&mut self.app, name, arguments);
        if let Ok(value) = &result {
            fits(name, value);
        }
        result
    }

    fn ask(&mut self, name: &str, arguments: Value) -> Value {
        self.try_it(name, arguments).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// Runs a command that can take long, and gives only its result.
    fn long(&mut self, name: &str, arguments: Value) -> Value {
        let done = self.ask(name, arguments);
        assert_eq!(done["finished"], true, "{name}: {done}");
        done["result"].clone()
    }

    fn fails(&mut self, name: &str, arguments: Value) -> String {
        self.try_it(name, arguments).expect_err(name)
    }

    fn file(&self, name: &str) -> PathBuf {
        std::fs::create_dir_all(&self.home.projects).unwrap();
        self.home.projects.parent().unwrap().join(name)
    }
}

/// What AI is told about a result is what it gets: every value has a type
/// that the command's schema allows, and nothing is left unsaid.
fn fits(name: &str, value: &Value) {
    let schema = Value::Object(command::find(name).unwrap().output.clone());
    let problem = differs(&schema, &schema, value, "result");
    assert_eq!(problem, None, "{name}: {value}");
}

fn differs(root: &Value, schema: &Value, value: &Value, at: &str) -> Option<String> {
    if let Some(path) = schema.get("$ref").and_then(Value::as_str) {
        return differs(root, root.pointer(&path[1..]).unwrap(), value, at);
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(options) = schema.get(key).and_then(Value::as_array) {
            let problems: Vec<String> = options.iter().map(|o| differs(root, o, value, at)).collect::<Option<_>>()?;
            return Some(problems.join(" and "));
        }
    }
    if let Some(all) = schema.get("allOf").and_then(Value::as_array) {
        return all.iter().find_map(|s| differs(root, s, value, at));
    }
    if schema.get("const").is_some_and(|c| c != value) || schema.get("enum").and_then(Value::as_array).is_some_and(|e| !e.contains(value)) {
        return Some(format!("{at}: {value} isn't one of the values"));
    }
    let types = match schema.get("type") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(some)) => some.iter().filter_map(Value::as_str).collect(),
        _ => return None,
    };
    let is = |kind: &&str| match *kind {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => false,
    };
    if !types.iter().any(is) {
        return Some(format!("{at}: {value} isn't {types:?}"));
    }
    if let (Some(items), Some(schema)) = (value.as_array(), schema.get("items")) {
        return items.iter().enumerate().find_map(|(i, v)| differs(root, schema, v, &format!("{at}[{i}]")));
    }
    let fields = value.as_object()?;
    if let Some(missing) = schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).find(|k| !fields.contains_key(*k)) {
        return Some(format!("{at}: no {missing}"));
    }
    let known = schema.get("properties").and_then(Value::as_object)?;
    fields.iter().find_map(|(k, v)| match known.get(k) {
        Some(schema) => differs(root, schema, v, &format!("{at}.{k}")),
        None => Some(format!("{at}: {k} isn't in the schema")),
    })
}

fn survey() -> String {
    format!("{}/../../examples/simulated-survey.csv", env!("CARGO_MANIFEST_DIR"))
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect()
}

#[test]
fn an_import_makes_a_project_that_stays() {
    let mut run = Run::survey();
    let status = run.ask("app_status", json!({}));
    assert_eq!((&status["project"]["name"], &status["project"]["open_data"], &status["project"]["page"]), (&json!("survey"), &json!("survey"), &json!("variables")));
    assert_eq!(status["project"]["undo"], "Import survey");

    // Another window, or the same one the next day.
    let mut later = App::new(&egui::Context::default(), run.home.clone());
    let list = command::run(&mut later, "list_projects", Object::new()).unwrap();
    assert_eq!((names(&list["projects"]), &list["projects"][0]["data"]), (vec!["survey"], &json!(["survey"])));
    let open = command::run(&mut later, "open_project", json!({ "project": "survey" }).as_object().cloned().unwrap()).unwrap();
    assert_eq!((&open["open_data"], &open["data"][0]["rows"]), (&json!("survey"), &json!(500)));
}

#[test]
fn statistics_are_right() {
    let mut run = Run::survey();
    let all = run.long("describe_data", json!({ "variables": ["age", "QUAL1"] }));
    let (age, qual) = (&all["variables"][0]["statistics"], &all["variables"][1]["statistics"]);
    assert_eq!((&all["rows"], &qual["missing"], &qual["answers"]), (&json!(500), &json!(1), &json!(499)));
    // What R finds, from scripts/test-statistics.
    let file = std::fs::read_to_string(format!("{}/../data/tests/files/statistics.csv", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let head: Vec<&str> = file.lines().next().unwrap().split(',').collect();
    let line = |name: &str| file.lines().find(|l| l.split(',').next().unwrap().trim_matches('"') == name).unwrap().split(',').collect::<Vec<_>>();
    for (name, found) in [("age", age), ("QUAL1", qual)] {
        for column in ["mean", "median", "min", "max", "deviation", "kurtosis", "skewness", "normality"] {
            let at = head.iter().position(|h| h.trim_matches('"') == column).unwrap_or_else(|| panic!("no {column} in {head:?}"));
            let theirs: f64 = line(name)[at].parse().unwrap();
            assert!((found[column].as_f64().unwrap() - theirs).abs() < 1e-7, "{name} {column}: {} and {theirs}", found[column]);
        }
    }

    let counts = run.long("count_values", json!({ "variable": "customer" }));
    let (new, old) = (counts["values"][0]["count"].as_u64().unwrap(), counts["values"][1]["count"].as_u64().unwrap());
    assert_eq!((new + old, &counts["different"], &counts["missing"]), (500, &json!(2), &json!(0)));
    let table = run.long("correlations", json!({ "variables": ["QUAL1", "QUAL2", "age"], "missing": "casewise" }));
    assert_eq!((&table["variables"], &table["values"][0][0]), (&json!(["QUAL1", "QUAL2", "age"]), &json!(1.0)));
    assert!(table["values"][0][1].as_f64().unwrap() > 0.5 && table["cases"].as_u64().unwrap() < 500);
    assert!(run.fails("correlations", json!({ "variables": ["age"] })).contains("at least two"));
    assert!(run.fails("describe_data", json!({ "variables": ["AGE"] })).contains("Did you mean `age`"));
}

#[test]
fn rows_are_filtered_sorted_and_read() {
    let mut run = Run::survey();
    let shown = run.long("filter_data", json!({ "conditions": [{ "variable": "customer", "test": "is", "values": [2] }, { "variable": "age", "test": "at_least", "values": [40] }] }));
    assert_eq!((&shown["of"], &shown["filter"]), (&json!(500), &json!(["customer is 2", "age is at least 40"])));
    let some = shown["rows"].as_u64().unwrap();
    assert!(some > 50 && some < 300);
    run.long("sort_data", json!({ "by": [{ "variable": "age", "descending": true }, { "variable": "id" }] }));
    let read = run.ask("read_data", json!({ "rows": 1000, "variables": ["age", "customer", "id"] }));
    let rows = read["rows"].as_array().unwrap();
    assert_eq!((rows.len() as u64, &read["of"]), (some, &json!(some)));
    assert!(rows.windows(2).all(|w| (w[0]["values"][0].as_f64(), w[1]["values"][2].as_f64()) >= (w[1]["values"][0].as_f64(), w[0]["values"][2].as_f64())));
    assert!(rows.iter().all(|r| r["values"][1] == 2.0 && r["values"][2].as_f64() == r["row"].as_f64()));

    // Statistics are of all rows unless they are told otherwise.
    assert_eq!(run.long("describe_data", json!({ "variables": ["age"] }))["rows"], 500);
    let filtered = run.long("describe_data", json!({ "variables": ["age"], "filtered": true }));
    assert_eq!((&filtered["rows"], filtered["variables"][0]["statistics"]["min"].as_f64()), (&json!(some), Some(40.0)));

    // The window's rows become data of their own, in the same order.
    let new = run.long("save_rows_as_data", json!({ "name": "older", "filtered": true, "variables": ["id", "age"] }));
    assert_eq!((&new["rows"], &new["variables"], &new["source"]), (&json!(some), &json!(2), &json!("Filtered rows of survey")));
    assert_eq!(run.ask("read_data", json!({ "rows": 1 }))["rows"][0]["values"][0], rows[0]["values"][2]);

    assert!(run.fails("filter_data", json!({ "data": "survey", "conditions": [{ "variable": "age", "test": "contains", "values": ["x"] }] })).contains("numbers"));
    assert!(run.fails("read_data", json!({ "first_row": 0 })).contains("from 1"));
    let all = run.long("filter_data", json!({ "data": "survey", "conditions": [] }));
    assert_eq!((&all["rows"], &all["sorted_by"][0]["variable"]), (&json!(500), &json!("age")));
}

#[test]
fn variables_change_and_new_ones_are_made() {
    let mut run = Run::survey();
    run.long("add_group", json!({ "name": "Older", "conditions": [{ "variable": "age", "test": "more_than", "values": [50] }] }));
    run.long("sort_data", json!({ "by": [{ "variable": "age" }] }));
    let changed = run.ask(
        "change_variables",
        json!({ "changes": [
            { "variables": ["age"], "name": "years", "label": " Age  in years ", "min": 18 },
            { "variables": ["QUAL1", "QUAL2"], "min": 1, "max": 7, "missing": [-99], "labels": [{ "value": 1, "label": "Never" }] },
        ] }),
    );
    assert_eq!((names(&changed["variables"]), &changed["variables"][0]["label"], &changed["variables"][1]["missing"]), (vec!["years", "QUAL1", "QUAL2"], &json!("Age in years"), &json!([-99.0])));
    let groups = run.long("list_groups", json!({}));
    assert_eq!(groups["groups"][0]["in_words"], "years is more than 50", "what needs the variable knows its new name");
    assert_eq!(run.ask("app_status", json!({}))["project"]["data"][0]["sorted_by"][0]["variable"], "years");
    let cleared = run.ask("change_variables", json!({ "changes": [{ "variables": ["years"], "min": null }] }));
    assert!(cleared["variables"][0].get("min").is_none(), "{cleared}");
    let labels = run.ask("read_data", json!({ "variables": ["QUAL1"], "labels": true, "rows": 500 }));
    assert!(labels["rows"].as_array().unwrap().iter().any(|r| r["values"][0] == "Never"));

    let made = run.long("reverse_variables", json!({ "variables": ["QUAL1", "QUAL2"] }));
    assert_eq!((names(&made["variables"]), &made["variables"][0]["made"]), (vec!["QUAL1_reversed", "QUAL2_reversed"], &json!("QUAL1 turned around, 1 to 7")));
    let made = run.long("combine_variables", json!({ "variables": ["TRUST1", "TRUST2", "TRUST3"], "how": "average" }));
    assert_eq!(made["variables"][0]["name"], "TRUST_average");
    let made = run.long("combine_variables", json!({ "variables": ["years"], "number": 12, "how": "product", "name": "months" }));
    assert_eq!((&made["variables"][0]["name"], &made["variables"][0]["made"]), (&json!("months"), &json!("years × 12")));
    assert!(run.fails("combine_variables", json!({ "variables": ["years"], "how": "sum" })).contains("fixed number"));
    run.ask("undo", json!({}));
    let made = run.long(
        "recode_variables",
        json!({ "variables": ["years"], "name": "age_group", "others": "missing", "rules": [
            { "range": [18, 39], "to": 1, "label": "Younger" }, { "range": [40, 100], "to": 2, "label": "Older" },
        ] }),
    );
    assert_eq!(made["variables"][0]["labels"][1]["label"], "Older");
    let made = run.long("make_dummies", json!({ "variable": "region", "without": 4 }));
    assert_eq!(names(&made["variables"]), ["region_1", "region_2", "region_3"]);
    let read = run.ask("read_data", json!({ "variables": ["QUAL1", "QUAL1_reversed", "TRUST1", "TRUST2", "TRUST3", "TRUST_average"], "rows": 5 }));
    for row in read["rows"].as_array().unwrap() {
        let v: Vec<f64> = row["values"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
        assert!((v[0] + v[1] - 8.0).abs() < 1e-9 && ((v[2] + v[3] + v[4]) / 3.0 - v[5]).abs() < 1e-9 || v.iter().any(|v| v.is_nan()), "{v:?}");
    }

    assert!(run.fails("delete_variables", json!({ "variables": ["years"] })).contains("Older"));
    let left = run.ask("delete_variables", json!({ "variables": ["region_1", "region_2"] }));
    assert_eq!(left["variables"].as_array().unwrap().len(), 24 + 2 + 1 + 1 + 3 - 2);
    for wrong in [
        json!({ "variables": ["QUAL1", "QUAL2"], "name": "same" }),
        json!({ "variables": ["QUAL1"], "name": "QUAL2" }),
        json!({ "variables": ["QUAL1"], "min": 9 }),
        json!({ "variables": ["nobody"], "label": "x" }),
        json!({ "variables": [], "label": "x" }),
    ] {
        run.fails("change_variables", json!({ "changes": [wrong] }));
    }

    // All of it can be taken back, and made again.
    let mut undone = Vec::new();
    while let Ok(step) = run.try_it("undo", json!({})) {
        undone.push(step["what"].as_str().unwrap().to_string());
    }
    assert_eq!(undone.len(), 9, "{undone:?}");
    assert_eq!((undone[0].as_str(), undone[8].as_str()), ("Delete 2 variables", "Import survey"));
    for _ in 0..9 {
        run.ask("redo", json!({}));
    }
    assert_eq!(run.ask("open_data", json!({ "data": "survey" }))["data"][0]["variables"], 24 + 2 + 1 + 1 + 3 - 2);
    assert!(run.fails("redo", json!({})).contains("nothing to redo"));
}

#[test]
fn groups_are_made_changed_and_used() {
    let mut run = Run::survey();
    let made = run.long("make_groups", json!({ "variables": ["region", "customer"] }));
    assert_eq!(made["groups"].as_array().unwrap().len(), 8);
    assert_eq!(made["groups"][0]["name"], "region = 1, customer = 1");
    let all: u64 = made["groups"].as_array().unwrap().iter().map(|g| g["rows"].as_u64().unwrap()).sum();
    assert_eq!(all, 500);
    assert!(run.fails("make_groups", json!({ "variables": ["region", "customer"] })).contains("already"));
    let group = run.long("change_group", json!({ "group": "region = 1, customer = 1", "new_name": "New in the north" }));
    let rows = group["rows"].as_u64().unwrap();
    assert_eq!(run.long("describe_data", json!({ "group": "New in the north", "variables": ["age"] }))["rows"], rows);
    let new = run.long("save_rows_as_data", json!({ "group": "New in the north" }));
    assert_eq!((&new["name"], &new["rows"]), (&json!("New in the north"), &json!(rows)));
    run.ask("open_data", json!({ "data": "survey", "page": "groups" }));
    assert!(run.fails("add_group", json!({ "name": "Nobody", "conditions": [{ "variable": "age", "test": "more_than", "values": [500] }] })).contains("empty"));
    let left = run.ask("delete_groups", json!({ "groups": ["New in the north"] }));
    assert_eq!(left["groups"].as_array().unwrap().len(), 7);
    assert!(run.fails("describe_data", json!({ "group": "New in the north" })).contains("no group"));
}

#[test]
fn data_goes_out_and_comes_back() {
    let mut run = Run::survey();
    let file = run.file("out.csv");
    let path = file.display().to_string();
    let done = run.long("export_data", json!({ "path": path }));
    assert_eq!((&done["rows"], &done["variables"]), (&json!(500), &json!(24)));
    let (theirs, ours) = (std::fs::read_to_string(survey()).unwrap(), std::fs::read_to_string(&file).unwrap());
    assert!(theirs.lines().eq(ours.lines()), "the same as the file it came from");
    assert!(run.fails("export_data", json!({ "path": path })).contains("already"));
    run.long("export_data", json!({ "path": path, "replace": true, "variables": ["id"] }));
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("id\n1\n2\n"));
    assert!(run.fails("export_data", json!({ "path": "out.csv" })).contains("whole path"));

    // A matrix goes out as it can be read again.
    std::fs::write(&file, "cov,a,b,#cases\na,4,1.2,100\nb,1.2,9,100\n").unwrap();
    let look = run.long("preview_data_file", json!({ "path": path }));
    assert_eq!((&look["matrix"], &look["rows"]), (&json!(true), &json!(100)));
    let matrix = run.long("import_data", json!({ "path": path }));
    assert_eq!((&matrix["name"], &matrix["holds"], &matrix["rows"], &matrix["variables"]), (&json!("out"), &json!("covariances"), &json!(100), &json!(2)));
    run.long("export_data", json!({ "path": path, "replace": true }));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "cov,a,b,#cases\na,4,1.2,100\nb,1.2,9,100\n");
    assert!(run.fails("read_data", json!({})).contains("matrix"));
    assert!(run.fails("open_data", json!({ "page": "groups" })).contains("matrix"));

    let look = run.long("preview_data_file", json!({ "path": survey() }));
    assert_eq!((&look["kind"], &look["options"]["separator"], look["variables"].as_array().unwrap().len()), (&json!("text"), &json!("comma"), 24));
    assert!(run.fails("import_data", json!({ "path": "/nowhere/x.csv" })).contains("no file"));
}

#[test]
fn projects_are_made_renamed_and_closed() {
    let mut run = Run::survey();
    assert!(run.fails("create_project", json!({ "name": "survey" })).contains("already"));
    let new = run.ask("create_project", json!({ "name": "Second" }));
    assert_eq!((&new["name"], &new["data"], &new["open_data"]), (&json!("Second"), &json!([]), &Value::Null));
    assert!(run.fails("sort_data", json!({ "by": [] })).contains("No data is open"));
    run.ask("rename_project", json!({ "project": "Second", "new_name": "Third" }));
    let list = run.ask("rename_project", json!({ "project": "survey", "new_name": "First" }));
    assert_eq!(names(&list["projects"]), ["First", "Third"]);
    assert_eq!(list["projects"][1]["open"], true);
    let closed = run.ask("close_project", json!({}));
    assert!(closed["projects"].as_array().unwrap().iter().all(|p| p["open"] == false));
    assert!(run.fails("undo", json!({})).contains("No project"));
    assert!(run.fails("open_project", json!({ "project": "third" })).contains("Did you mean Third"));
    run.ask("open_project", json!({ "project": "First" }));
    run.ask("rename_data", json!({ "new_name": "Answers" }));
    let left = run.ask("delete_data", json!({ "data": "Answers" }));
    assert_eq!((&left["data"], &left["open_data"], &left["undo"]), (&json!([]), &Value::Null, &json!("Delete Answers")));
    assert_eq!(run.ask("undo", json!({}))["project"]["data"][0]["rows"], 500);
}

#[test]
fn the_example_is_ready_to_use() {
    let mut run = Run::new();
    let example = run.long("open_example", json!({}));
    assert_eq!((&example["name"], &example["data"][0]["groups"]), (&json!("Example"), &json!(["New customers", "Returning customers"])));
    let all = run.long("describe_data", json!({}));
    let variables = all["variables"].as_array().unwrap();
    assert!(variables.len() == 24 && variables.iter().all(|v| v["variable"]["label"].as_str().is_some_and(|l| !l.is_empty())), "each question can be read");
    assert_eq!(run.long("open_example", json!({}))["name"], "Example", "there is only one");
}

/// Enough data for real jobs, in threads of their own.
#[test]
fn long_jobs_can_be_waited_for_and_cancelled() {
    let mut run = Run::new();
    let file = run.file("large.csv");
    let mut text = String::from("a,b,c\n");
    for i in 0..200_000 {
        text.push_str(&format!("{},{},{}\n", i % 7, (i * 31) % 1000, i));
    }
    std::fs::write(&file, text).unwrap();
    let done = run.ask("import_data", json!({ "path": file.display().to_string() }));
    assert_eq!((&done["finished"], &done["result"]["rows"]), (&json!(true), &json!(200_000)));
    let job = &done["job"];
    assert_eq!(run.ask("wait_for_job", json!({ "job": job }))["result"]["rows"], 200_000, "the result can be asked for again");
    let sorted = run.long("sort_data", json!({ "by": [{ "variable": "b", "descending": true }] }));
    assert_eq!(sorted["rows"], 200_000);
    assert_eq!(run.ask("read_data", json!({ "rows": 1, "variables": ["b"] }))["rows"][0]["values"][0], 999.0);
    assert!(run.fails("cancel_job", json!({ "job": job })).contains("already over"));
    assert!(run.fails("wait_for_job", json!({ "job": 9999 })).contains("no job"));

    // Closing the project ends what is going on in it.
    let arguments = json!({ "variables": ["a", "b", "c"], "how": "sum" });
    let started = command::start(&mut run.app, "combine_variables", arguments.as_object().cloned().unwrap()).unwrap();
    let command::Reply::Later(job) = started else { panic!("not a job") };
    run.ask("close_project", json!({}));
    assert!(run.fails("wait_for_job", json!({ "job": job })).contains("no job"));
}
