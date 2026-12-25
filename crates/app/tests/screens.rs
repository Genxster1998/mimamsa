//! Every screen, as a person sees it and as AI reads it.
//!
//! `scripts/remote shots` also keeps a picture of each in `dist/shots/`.

use egui::vec2;
use egui_inspection::protocol::{Request, Response};
use mimamsa::app::Ai;
use mimamsa::command::Object;
use mimamsa::control::{Answer, Ask, headless::Headless};
use mimamsa::settings::{Home, Theme};
use serde_json::{Value, json};

type Screen = (&'static str, fn(&mut Headless));

/// Add each new screen here.
const SCREENS: &[Screen] = &[
    ("start", |_| {}),
    ("start again", |h| {
        run(h, "open_example", json!({}));
        run(h, "create_project", json!({ "name": "Pilot study" }));
        run(h, "close_project", json!({}));
        run(h, "show_view", json!({ "view": "projects" }));
    }),
    ("no data", |h| run(h, "create_project", json!({ "name": "Pilot study" }))),
    ("variables", example),
    ("one variable", |h| {
        example(h);
        run(h, "select_variables", json!({ "variables": ["SAT1"] }));
    }),
    ("one metric variable", |h| {
        example(h);
        run(h, "combine_variables", json!({ "variables": ["QUAL1", "QUAL2", "QUAL3", "PRICE1", "PRICE2", "PRICE3"], "how": "average", "name": "MOOD" }));
        run(h, "select_variables", json!({ "variables": ["MOOD"] }));
    }),
    ("several variables", |h| {
        example(h);
        run(h, "select_variables", json!({ "variables": ["SAT1", "SAT2", "SAT3"] }));
    }),
    ("statistics of a group", |h| {
        example(h);
        let group = first_group(h);
        run(h, "describe_data", json!({ "group": group, "show": true }));
    }),
    ("answers", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "answers" }));
    }),
    ("answers in words", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "answers" }));
        run(h, "show_labels", json!({ "on": true }));
        run(h, "filter_data", json!({ "conditions": [{ "variable": "SAT1", "test": "at_least", "values": [5] }, { "variable": "QUAL1", "test": "is", "values": [6, 7] }] }));
        run(h, "sort_data", json!({ "by": [{ "variable": "SAT1", "descending": true }, { "variable": "QUAL1" }] }));
    }),
    ("no rows", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "answers" }));
        run(h, "filter_data", json!({ "conditions": [{ "variable": "SAT1", "test": "more_than", "values": [99] }] }));
    }),
    ("correlations", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "correlations" }));
    }),
    ("covariances", |h| {
        example(h);
        run(h, "correlations", json!({ "variables": ["SAT1", "SAT2", "LOY1", "LOY2"], "covariances": true, "missing": "casewise", "show": true }));
        run(h, "open_data", json!({ "page": "correlations" }));
    }),
    ("groups", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "groups" }));
    }),
    ("no groups", |h| {
        example(h);
        let groups = groups(h);
        run(h, "delete_groups", json!({ "groups": groups }));
        run(h, "open_data", json!({ "page": "groups" }));
    }),
    ("matrix", |h| {
        example(h);
        let file = beside(h, "matrix.csv", "cor,QUAL,PRICE,LOY,#mean,#stddev,#cases\nQUAL,1,,,3,1,250\nPRICE,0.42,1,,5,2,250\nLOY,-0.31,0.08,1,4,1.5,250\n");
        run(h, "import_data", json!({ "path": file }));
    }),
    ("several data", |h| {
        example(h);
        let group = first_group(h);
        run(h, "save_rows_as_data", json!({ "group": group }));
        run(h, "open_data", json!({ "page": "answers" }));
    }),
    ("folded", |h| {
        example(h);
        run(h, "show_sidebars", json!({ "left": false, "right": false }));
    }),
    ("models", |h| {
        example(h);
        run(h, "show_view", json!({ "view": "models" }));
    }),
    ("results", |h| {
        example(h);
        run(h, "show_view", json!({ "view": "results" }));
    }),
    ("search", |h| {
        example(h);
        let k = |pressed| egui::Event::Key { key: egui::Key::K, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::COMMAND };
        h.person(vec![k(true), k(false), egui::Event::Text("sat".into())]);
    }),
    ("settings", |h| run(h, "open_dialog", json!({ "dialog": "settings" }))),
    ("about", |h| run(h, "open_dialog", json!({ "dialog": "about" }))),
    ("new project", |h| run(h, "open_dialog", json!({ "dialog": "new_project" }))),
    ("rename project", |h| dialog(h, "rename_project")),
    ("delete project", |h| dialog(h, "delete_project")),
    ("import", |h| run(h, "open_dialog", json!({ "dialog": "import_data" }))),
    ("import a file", |h| {
        let file = beside(h, "pilot.csv", "id;age;city;Q1;Q2\n1;34,5;Pune;4;5\n2;28;Goa;-99;3\n3;41;Delhi;2;n/a\n");
        import(h, &file);
    }),
    ("import a wrong file", |h| {
        let file = beside(h, "pilot.sav", "This is no SPSS file.");
        import(h, &file);
    }),
    ("export", |h| dialog(h, "export_data")),
    ("rename data", |h| dialog(h, "rename_data")),
    ("filter rows", |h| {
        example(h);
        run(h, "filter_data", json!({ "conditions": [{ "variable": "SAT1", "test": "between", "values": [3, 5] }, { "variable": "QUAL1", "test": "is", "values": [6, 7] }] }));
        run(h, "open_dialog", json!({ "dialog": "filter_rows" }));
    }),
    ("sort rows", |h| {
        example(h);
        run(h, "sort_data", json!({ "by": [{ "variable": "SAT1", "descending": true }, { "variable": "QUAL1" }] }));
        run(h, "open_dialog", json!({ "dialog": "sort_rows" }));
    }),
    ("save rows", |h| dialog(h, "save_rows")),
    ("add group", |h| dialog(h, "add_group")),
    ("change group", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "groups" }));
        let group = first_group(h);
        press(h, &group);
        run(h, "open_dialog", json!({ "dialog": "change_group" }));
    }),
    ("make groups", |h| dialog(h, "make_groups")),
    ("reverse variables", |h| of_some(h, "reverse_variables")),
    ("recode variables", |h| of_some(h, "recode_variables")),
    ("combine variables", |h| of_some(h, "combine_variables")),
    ("make dummies", |h| dialog(h, "make_dummies")),
    ("several dialogs", |h| {
        of_some(h, "combine_variables");
        run(h, "open_dialog", json!({ "dialog": "sort_rows" }));
        run(h, "open_dialog", json!({ "dialog": "settings" }));
    }),
    ("problem", |h| {
        h.app.report("The settings couldn't be saved in /Users/someone/Library/Application Support/Mimamsa/settings.json: No space left on device (os error 28)".into());
        h.settle();
    }),
    ("ai connected", |h| {
        h.app.set_ai(Ai { connected: 1, pressing: false });
        h.settle();
    }),
];

fn example(h: &mut Headless) {
    run(h, "open_example", json!({}));
}

/// A dialog, over the example.
fn dialog(h: &mut Headless, name: &str) {
    example(h);
    run(h, "open_dialog", json!({ "dialog": name }));
}

/// A dialog that is about some variables.
fn of_some(h: &mut Headless, name: &str) {
    example(h);
    run(h, "select_variables", json!({ "variables": ["SAT1", "SAT2", "SAT3"] }));
    run(h, "open_dialog", json!({ "dialog": name }));
}

fn groups(h: &mut Headless) -> Vec<String> {
    let answer = h.ask(Ask::Command { name: "list_groups".into(), arguments: Object::new() });
    let Answer::Done(found) = answer else { panic!("{answer:?}") };
    found["result"]["groups"].as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap().into()).collect()
}

fn first_group(h: &mut Headless) -> String {
    groups(h).remove(0)
}

/// A file next to the projects, for this app alone.
fn beside(h: &Headless, name: &str, text: &str) -> std::path::PathBuf {
    let folder = h.app.projects_folder().with_file_name("Files");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(name);
    std::fs::write(&file, text).unwrap();
    file
}

/// Chooses a file in the import window, as a person who types its path.
fn import(h: &mut Headless, file: &std::path::Path) {
    run(h, "open_dialog", json!({ "dialog": "import_data" }));
    press(h, "File");
    h.person(vec![egui::Event::Text(file.display().to_string())]);
    // The file is looked at in another thread.
    run(h, "app_status", json!({}));
}

/// Presses the first control of this name, as a person would.
fn press(h: &mut Headless, name: &str) {
    let tree = tree(h);
    let named = |n: &egui::accesskit::Node| [n.label(), n.value(), n.placeholder()].contains(&Some(name)) && n.bounds().is_some();
    let node = tree.nodes.iter().map(|(_, n)| n).find(|n| named(n)).unwrap_or_else(|| panic!("nothing is called {name}"));
    let place = node.bounds().unwrap();
    let pos = egui::pos2(((place.x0 + place.x1) / 2.0) as f32, ((place.y0 + place.y1) / 2.0) as f32);
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.person(vec![egui::Event::PointerMoved(pos), button(true), button(false), egui::Event::PointerGone]);
}

fn run(h: &mut Headless, name: &str, arguments: Value) {
    let arguments: Object = arguments.as_object().cloned().unwrap();
    if let Answer::Failed(problem) = h.ask(Ask::Command { name: name.into(), arguments }) {
        panic!("{name}: {problem}");
    }
}

fn tree(h: &mut Headless) -> egui::accesskit::TreeUpdate {
    match h.ask(Ask::Screen(Request::GetTree)) {
        Answer::Screen(Response::Tree { accesskit: Some(tree), .. }) => tree,
        other => panic!("no tree: {other:?}"),
    }
}

#[test]
fn every_control_on_every_screen_has_a_name() {
    for (name, show) in SCREENS {
        let mut h = Headless::for_person(Home::passing());
        show(&mut h);
        let tree = tree(&mut h);
        assert_eq!(mimamsa_ui::names::unnamed(&tree), Vec::<String>::new(), "on `{name}`");
        let icon = |s: Option<&str>| s.is_some_and(|s| s.contains(mimamsa_ui::icons::is_picture));
        for (_, node) in &tree.nodes {
            assert!(!icon(node.label()) && !icon(node.value()), "on `{name}`: AI is shown a picture as text: {node:?}");
        }
    }
}

/// AI's next look comes a few frames after it did something. By then all has
/// to be in its place.
#[test]
fn every_screen_is_ready_for_ais_next_look() {
    for (name, show) in SCREENS {
        let mut h = Headless::new(Home::passing());
        show(&mut h);
        let soon = tree(&mut h);
        for _ in 0..5 {
            h.settle();
        }
        let sorted = |mut t: egui::accesskit::TreeUpdate| {
            t.nodes.sort_by_key(|(id, _)| id.0);
            t.nodes
        };
        assert!(sorted(soon) == sorted(tree(&mut h)), "`{name}` still changed after AI's next look");
    }
}

#[test]
fn pictures_of_every_screen() {
    let Some(dir) = std::env::var_os("MIMAMSA_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    for (name, show) in SCREENS {
        for (look, theme, size) in [("light", Theme::Light, vec2(1280.0, 800.0)), ("dark", Theme::Dark, vec2(1280.0, 800.0)), ("small", Theme::Light, vec2(640.0, 420.0))] {
            let mut h = Headless::for_person(Home::passing());
            h.app.settings.theme = theme;
            h.app.apply_theme();
            h.resize(size, 2.0);
            show(&mut h);
            // A person's window fades things in.
            h.settle();
            match h.ask(Ask::Screen(Request::GetScreenshot { pixels_per_point: None })) {
                Answer::Screen(Response::Screenshot(png)) => std::fs::write(dir.join(format!("{}-{look}.png", name.replace(' ', "-"))), png.bytes).unwrap(),
                other => panic!("no picture of `{name}`: {other:?}"),
            }
        }
    }
}
