//! Models: as commands change them, and as a person draws them with the mouse.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, accesskit::Node, pos2, vec2};
use egui_inspection::protocol::{Request, Response};
use mimamsa::command::Object;
use mimamsa::control::{Answer, Ask, headless::Headless};
use mimamsa::settings::Home;
use serde_json::{Value, json};

struct Run(Headless);

impl Run {
    /// The example with its model in front, as a person sees it.
    fn example() -> Self {
        let mut me = Self(Headless::for_person(Home::passing()));
        me.0.resize(vec2(1400.0, 900.0), 1.0);
        me.ask("open_example", json!({}));
        me.ask("open_model", json!({ "model": "Loyalty" }));
        me
    }

    /// The same with a new model that is empty.
    fn empty(kind: &str) -> Self {
        let mut me = Self::example();
        me.ask("create_model", json!({ "name": "Mine", "kind": kind }));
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

    fn fails(&mut self, name: &str, arguments: Value) -> String {
        self.try_it(name, arguments).expect_err(name)
    }

    fn model(&mut self) -> Value {
        self.ask("read_model", json!({}))
    }

    /// The names in one of the model's lists.
    fn names(&mut self, list: &str) -> Vec<String> {
        self.model()[list].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect()
    }

    fn paths(&mut self) -> Vec<String> {
        self.model()["paths"].as_array().unwrap().iter().map(|p| format!("{} {}", p["from"].as_str().unwrap(), p["to"].as_str().unwrap())).collect()
    }

    fn construct(&mut self, name: &str) -> Value {
        self.model()["constructs"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name}")).clone()
    }

    fn project(&mut self) -> Value {
        self.ask("app_status", json!({}))["project"].clone()
    }

    /// What `undo` would take back.
    fn undo(&mut self) -> Value {
        self.project()["undo"].clone()
    }

    fn nodes(&mut self) -> Vec<Node> {
        match self.0.ask(Ask::Screen(Request::GetTree)) {
            Answer::Screen(Response::Tree { accesskit: Some(tree), .. }) => tree.nodes.into_iter().map(|(_, n)| n).collect(),
            other => panic!("no tree: {other:?}"),
        }
    }

    /// Where the middle of something on the screen is.
    fn at(&mut self, name: &str) -> Pos2 {
        let nodes = self.nodes();
        let node = nodes.iter().find(|n| [n.label(), n.value()].contains(&Some(name)) && n.bounds().is_some()).unwrap_or_else(|| panic!("nothing is called {name}"));
        let b = node.bounds().unwrap();
        pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }

    fn click_at(&mut self, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers };
        self.0.person(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos), press(true), press(false), Event::ModifiersChanged(Modifiers::NONE)]);
    }

    fn click(&mut self, name: &str) {
        let pos = self.at(name);
        self.click_at(pos, PointerButton::Primary, Modifiers::NONE);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.0.person(vec![Event::PointerMoved(from), press(from, true), Event::PointerMoved(from.lerp(to, 0.5)), Event::PointerMoved(to), press(to, false)]);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.0.person(vec![event(true), event(false)]);
    }

    fn type_in(&mut self, text: &str) {
        self.0.person(vec![Event::Text(text.into())]);
        self.key(Key::Enter, Modifiers::NONE);
    }
}

#[test]
fn a_model_is_made_in_one_go() {
    let mut run = Run::example();
    let made = run.ask(
        "create_model",
        json!({
            "name": "Theory",
            "constructs": [{ "name": "Quality", "indicators": ["QUAL1", "QUAL2"] }, { "indicators": ["SAT1", "SAT2", "SAT3"] }, { "name": "Loyalty", "indicators": ["LOY1", "LOY2"], "measurement": "formative" }],
            "paths": [{ "from": "Quality", "to": "SAT" }, { "from": "SAT", "to": "Loyalty" }],
            "moderations": [{ "from": "SAT", "to": "Loyalty", "moderators": ["Quality"] }]
        }),
    );
    assert_eq!((&made["name"], &made["kind"], &made["data"], &made["problems"]), (&json!("Theory"), &json!("pls_sem"), &json!("Simulated survey"), &json!([])));
    assert_eq!(run.names("constructs"), ["Quality", "SAT", "Loyalty"]);
    assert_eq!(run.paths(), ["Quality SAT", "SAT Loyalty", "Quality Loyalty"], "the moderator's own path comes with it");
    assert_eq!(run.names("moderations"), ["SAT × Quality"]);
    let x = |run: &mut Run, name: &str| run.construct(name)["x"].as_f64().unwrap();
    assert!(x(&mut run, "Quality") < x(&mut run, "SAT") && x(&mut run, "SAT") < x(&mut run, "Loyalty"));

    assert!(run.fails("create_model", json!({ "name": "Theory" })).contains("already a model called Theory"));
    assert!(run.fails("create_model", json!({ "constructs": [{ "name": "A", "indicators": ["sat1"] }] })).contains("Did you mean `SAT1`?"));
    let status = run.project();
    assert_eq!((status["models"].as_array().unwrap().len(), &status["open_model"], &status["models"][1]["indicators"]), (2, &json!("Theory"), &json!(7)));
}

#[test]
fn a_covariance_based_model_is_made_in_one_go() {
    let mut run = Run::example();
    let sat1 = json!({ "kind": "loading", "construct": "SAT", "indicator": "SAT1" });
    let how = json!({
        "name": "Theory", "kind": "cb_sem",
        "constructs": [{ "indicators": ["QUAL1", "QUAL2"] }, { "indicators": ["PRICE1", "PRICE2"] }, { "indicators": ["SAT1", "SAT2", "SAT3"] }],
        "paths": [{ "from": "QUAL", "to": "SAT" }],
        "covariances": [{ "a": "PRICE", "b": "SAT" }],
        "error_covariances": [{ "a": "QUAL1", "b": "SAT1" }],
        "constraints": [{ "of": sat1 }, { "of": { "kind": "variance", "construct": "SAT" }, "fixed": 1 }]
    });
    let made = run.ask("create_model", how.clone());
    assert_eq!((&made["problems"], &made["constraints"][0]), (&json!([]), &json!({ "of": sat1 })));
    assert_eq!((&made["covariances"], &made["error_covariances"]), (&how["covariances"], &how["error_covariances"]));
    // What belongs to CB-SEM alone goes away with it.
    let changed = run.ask("change_model", json!({ "kind": "pls_sem" }));
    assert_eq!((&changed["constraints"], &changed["error_covariances"]), (&json!([]), &json!([])));
    assert!(run.fails("constrain_model", json!({ "constraints": [{ "of": sat1, "fixed": 1 }] })).contains("Only CB-SEM"));
    // What it can't calculate is said.
    run.ask("undo", json!({}));
    let model = run.ask("add_moderators", json!({ "moderations": [{ "from": "QUAL", "to": "SAT", "moderators": ["PRICE"] }] }));
    assert!(!model["problems"].to_string().contains("×"), "{}", model["problems"]);
    let model = run.ask("change_constructs", json!({ "changes": [{ "constructs": ["PRICE"], "measurement": "formative" }] }));
    assert!(model["problems"].to_string().contains("PRICE is formative, so QUAL × PRICE"), "{}", model["problems"]);
}

#[test]
fn constructs_are_made_from_names() {
    let mut run = Run::empty("pls_sem");
    run.click("Make constructs from names");
    assert_eq!(run.names("constructs"), ["QUAL", "PRICE", "TRUST", "SAT", "SWITCH", "LOY"]);
    assert!(run.fails("add_constructs", json!({ "from_names": true })).contains("named alike"));
    assert_eq!(run.undo(), json!("Add 6 constructs"));
    let same = run.ask("create_model", json!({ "from_names": true }));
    assert_eq!((same["constructs"].as_array().unwrap().len(), &same["name"]), (6, &json!("PLS-SEM")));
}

#[test]
fn a_model_follows_its_data() {
    let mut run = Run::example();
    run.ask("change_variables", json!({ "changes": [{ "variables": ["SAT1"], "name": "Satisfied" }] }));
    assert_eq!(run.construct("SAT")["indicators"], json!(["Satisfied", "SAT2", "SAT3"]));
    assert_eq!(run.model()["problems"], json!([]));
    run.ask("undo", json!({}));
    assert_eq!(run.construct("SAT")["indicators"][0], "SAT1");
    run.ask("delete_variables", json!({ "variables": ["SAT1"] }));
    let problems = run.model()["problems"].clone();
    assert_eq!((problems.as_array().unwrap().len(), &problems[0]["construct"]), (1, &json!("SAT")));
    // One that is gone can still be moved among the others.
    run.ask("change_constructs", json!({ "changes": [{ "constructs": ["SAT"], "indicators": ["SAT3", "SAT1", "SAT2"] }] }));
    run.ask("delete_data", json!({ "data": "Simulated survey" }));
    assert_eq!(run.model()["data"], Value::Null);
    assert!(run.fails("add_indicators", json!({ "construct": "SAT", "indicators": ["LOY1"] })).contains("no data"));
}

#[test]
fn models_are_renamed_copied_and_deleted() {
    let mut run = Run::example();
    run.ask("rename_model", json!({ "new_name": "Main model" }));
    let copy = run.ask("copy_model", json!({ "kind": "cb_sem" }));
    assert_eq!((&copy["name"], &copy["kind"]), (&json!("Main model (copy)"), &json!("cb_sem")));
    run.ask("add_covariances", json!({ "covariances": [{ "a": "QUAL", "b": "PRICE" }] }));
    let changed = run.ask("change_model", json!({ "kind": "pls_sem" }));
    assert_eq!(changed["covariances"], json!([]));
    assert!(run.fails("add_covariances", json!({ "covariances": [{ "a": "QUAL", "b": "PRICE" }] })).contains("CB-SEM"));
    let left = run.ask("delete_model", json!({ "model": "Main model (copy)" }));
    assert_eq!((left["models"].as_array().unwrap().len(), &left["open_model"]), (1, &json!("Main model")));
    run.ask("undo", json!({}));
    assert_eq!(run.ask("open_model", json!({ "model": "Main model (copy)" }))["constructs"].as_array().unwrap().len(), 6);
    assert_eq!(run.ask("close_model", json!({}))["open_model"], json!("Main model"));
}

#[test]
fn images_are_written() {
    let mut run = Run::example();
    let folder = run.0.app.projects_folder();
    for (ending, begins) in [("svg", b"<svg".as_slice()), ("pdf", b"%PDF"), ("png", b"\x89PNG")] {
        let path = folder.join(format!("model.{ending}"));
        let done = run.ask("export_model", json!({ "path": path }));
        let done = if done["finished"] == json!(true) { done } else { run.ask("wait_for_job", json!({ "job": done["job"], "seconds": 60 })) };
        assert!(done["result"]["width"].as_u64().unwrap() > 300, "{done}");
        assert!(std::fs::read(&path).unwrap().starts_with(begins));
        assert!(run.fails("export_model", json!({ "path": path })).contains("already a file"));
    }
    assert!(run.fails("export_model", json!({ "path": folder.join("model.jpg") })).contains(".png, .svg or .pdf"));
}

#[test]
fn a_person_draws_a_model() {
    let mut run = Run::empty("cb_sem");
    // Three variables become a construct, which gets a name at once.
    run.click("QUAL1");
    let last = run.at("QUAL3");
    run.click_at(last, PointerButton::Primary, Modifiers::SHIFT);
    run.drag(last, pos2(600.0, 300.0));
    run.type_in("Quality");
    let quality = run.construct("Quality");
    assert_eq!(quality["indicators"], json!(["QUAL1", "QUAL2", "QUAL3"]));
    // Two steps: adding it, and its name.
    assert_eq!(run.undo(), json!("Change QUAL"));
    // One more is dropped onto it.
    let (from, to) = (run.at("QUAL4"), run.at("Construct Quality"));
    run.drag(from, to);
    assert_eq!(run.construct("Quality")["indicators"].as_array().unwrap().len(), 4);
    // Another one, whose suggested name stays.
    let from = run.at("PRICE1");
    run.drag(from, pos2(850.0, 300.0));
    run.key(Key::Enter, Modifiers::NONE);
    // And an empty one, drawn with the tool.
    run.key(Key::C, Modifiers::NONE);
    run.click_at(pos2(850.0, 600.0), PointerButton::Primary, Modifiers::NONE);
    run.type_in("Trust");
    let names = run.names("constructs");
    assert_eq!((names.len(), names[0].as_str(), names[2].as_str()), (3, "Quality", "Trust"));

    // Paths: one by dragging, one by pressing both ends.
    run.key(Key::P, Modifiers::NONE);
    let (a, b, c) = (run.at("Construct Quality"), run.at(&format!("Construct {}", names[1])), run.at("Construct Trust"));
    run.drag(a, b);
    run.click("Construct Quality");
    run.click("Construct Trust");
    assert_eq!(run.paths(), [format!("Quality {}", names[1]), "Quality Trust".into()]);
    // Ending a line on a path makes a moderator.
    let path = run.at(&format!("Path from Quality to {}", names[1]));
    run.drag(c, path);
    assert_eq!(run.names("moderations"), ["Quality × Trust"]);
    // A covariance.
    run.click("Draw covariances");
    run.drag(b, c);
    assert_eq!(run.model()["covariances"].as_array().unwrap().len(), 1);
    // And one between the errors of two indicators, by pressing both.
    run.click("Indicator QUAL1 of Quality");
    run.click("Indicator QUAL3 of Quality");
    assert_eq!(run.model()["error_covariances"], json!([{ "a": "QUAL1", "b": "QUAL3" }]));
    run.click("Covariance of the errors of QUAL1 and QUAL3");
    run.key(Key::Escape, Modifiers::NONE);
    assert_eq!(run.0.app.board().unwrap().tool, mimamsa::board::Tool::Select);
}

#[test]
fn a_person_moves_and_deletes_things() {
    let mut run = Run::example();
    let before = run.construct("PRICE");
    let at = run.at("Construct PRICE");
    run.drag(at, at + vec2(30.0, 45.0));
    let after = run.construct("PRICE");
    let zoom = run.0.app.board().unwrap().zoom;
    let went = (after["y"].as_f64().unwrap() - before["y"].as_f64().unwrap()) as f32 * zoom;
    assert!((went - 45.0).abs() < 8.0, "it went {went}");
    assert_eq!((run.undo(), run.model()["selected"].clone()), (json!("Move PRICE"), json!({ "constructs": ["PRICE"] })));
    // Arrow keys move it by exact steps.
    run.key(Key::ArrowDown, Modifiers::SHIFT);
    run.key(Key::ArrowLeft, Modifiers::NONE);
    let nudged = run.construct("PRICE");
    assert_eq!((nudged["y"].as_f64(), nudged["x"].as_f64()), (after["y"].as_f64().map(|y| y + 10.0), after["x"].as_f64().map(|x| x - 1.0)));
    // A path is bent by pulling it, and straight again when it is pulled back.
    let path = run.at("Path from TRUST to SAT");
    run.drag(path, path + vec2(50.0, 8.0));
    let bends = |run: &mut Run| run.model()["paths"].as_array().unwrap().iter().find(|p| p["from"] == "TRUST" && p["to"] == "SAT").unwrap()["bends"].as_array().unwrap().len();
    assert_eq!(bends(&mut run), 1);
    let bend = run.at("Bend 1 of the path from TRUST to SAT");
    run.drag(bend, path);
    assert_eq!(bends(&mut run), 0);
    // An indicator goes to another construct.
    let (one, to) = (run.at("Indicator SWITCH1 of SWITCH"), run.at("Construct LOY"));
    run.drag(one, to);
    assert_eq!(run.construct("SWITCH")["indicators"], json!(["SWITCH2", "SWITCH3"]));
    assert_eq!(run.construct("LOY")["indicators"].as_array().unwrap().len(), 5);
    // A frame around everything, and the Delete key.
    run.key(Key::A, Modifiers::COMMAND);
    run.key(Key::Delete, Modifiers::NONE);
    assert_eq!(run.names("constructs").len(), 0);
    run.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(run.names("constructs").len(), 6);
    run.click("Construct QUAL");
    let sat = run.at("Construct SAT");
    run.click_at(sat, PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(run.model()["selected"], json!({ "constructs": ["QUAL", "SAT"] }));
}

#[test]
fn a_person_uses_menus_and_names() {
    let mut run = Run::example();
    let at = run.at("Construct SAT");
    for _ in 0..2 {
        run.click_at(at, PointerButton::Primary, Modifiers::NONE);
    }
    run.type_in("Satisfaction");
    assert_eq!(run.names("constructs")[3], "Satisfaction");
    assert_eq!(run.model()["selected"], json!({ "constructs": ["Satisfaction"] }));
    // Escape leaves a name as it was.
    for _ in 0..2 {
        run.click_at(at, PointerButton::Primary, Modifiers::NONE);
    }
    run.0.person(vec![Event::Text("Wrong".into())]);
    run.key(Key::Escape, Modifiers::NONE);
    assert_eq!(run.names("constructs")[3], "Satisfaction");
    let at = run.at("Construct PRICE");
    run.click_at(at, PointerButton::Secondary, Modifiers::NONE);
    run.click("Make formative");
    assert_eq!(run.construct("PRICE")["measurement"], "formative");
    let at = run.at("Path from QUAL to TRUST");
    run.click_at(at, PointerButton::Secondary, Modifiers::NONE);
    run.click("Turn around");
    assert!(run.paths().contains(&"TRUST QUAL".to_string()));
}

#[test]
fn a_person_scrolls_and_zooms() {
    let mut run = Run::example();
    let middle = run.at("Construct SAT");
    let wheel = |delta, modifiers| Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers };
    let before = (run.0.app.board().unwrap().zoom, run.0.app.board().unwrap().centre);
    run.0.person(vec![Event::PointerMoved(middle), wheel(vec2(0.0, 60.0), Modifiers::NONE)]);
    let after = run.at("Construct SAT");
    assert!((after.y - middle.y - 60.0).abs() < 2.0 && (after.x - middle.x).abs() < 1.0, "{middle} {after}");
    run.0.person(vec![Event::PointerMoved(after), wheel(vec2(0.0, 60.0), Modifiers::COMMAND)]);
    assert!(run.0.app.board().unwrap().zoom > before.0);
    let zoomed = run.at("Construct SAT");
    assert!((zoomed - after).length() < 2.0, "what is under the pointer stays there");
    run.click("Show the whole model");
    let board = run.0.app.board().unwrap();
    assert!((board.zoom - before.0).abs() < 1e-3 && (board.centre - before.1).length() < 0.5);
}

#[test]
fn a_large_model_stays_smooth() {
    let mut run = Run::empty("pls_sem");
    let indicators = ["QUAL1", "QUAL2", "QUAL3", "QUAL4", "PRICE1", "PRICE2", "PRICE3", "TRUST1"];
    let constructs: Vec<Value> = (0..80).map(|i| json!({ "name": format!("C{i}"), "indicators": indicators })).collect();
    let paths: Vec<Value> = (0..80).flat_map(|i| [7, 9].map(|by| (i, i + by))).filter(|(_, to)| *to < 80).map(|(from, to)| json!({ "from": format!("C{from}"), "to": format!("C{to}") })).collect();
    run.ask("add_constructs", json!({ "constructs": constructs }));
    run.ask("add_paths", json!({ "paths": paths }));
    let from = run.at("Construct C40");
    let press = |pressed| Event::PointerButton { pos: from, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    run.0.person(vec![Event::PointerMoved(from), press(true)]);
    let start = std::time::Instant::now();
    let moves = 100;
    run.0.person((1..=moves).map(|i| Event::PointerMoved(from + vec2(i as f32, i as f32 * 0.5))).collect());
    let each = start.elapsed() / moves;
    run.0.person(vec![press(false)]);
    // About 4 ms on the workstation. The rest is room for a busy one.
    assert!(each.as_millis() < 30, "{each:?} for each move");
}
