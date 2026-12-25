//! The list of commands is what AI knows about the app, so it has to read well.

use mimamsa::app::App;
use mimamsa::command::{self, Object};
use mimamsa::settings::{Home, Theme};
use serde_json::{Value, json};

fn arguments(v: Value) -> Object {
    v.as_object().cloned().unwrap()
}

#[test]
fn every_command_can_be_a_tool_and_explains_itself() {
    let mut seen = std::collections::HashSet::new();
    for c in command::all() {
        let name = c.name;
        assert!((1..=64).contains(&name.len()) && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'), "{name}: not a tool name");
        assert!(!name.starts_with("ui_"), "{name}: names in `ui_` are for using the screen");
        assert!(seen.insert(name), "{name}: listed twice");
        assert!(!c.title.is_empty() && c.about.ends_with('.') && c.about.len() > 20, "{name}: say what it does and when to use it");
        assert_eq!(c.input["type"], "object", "{name}: arguments have names");
        assert_eq!(c.output["type"], "object", "{name}: results have names");
        for (argument, schema) in c.input.get("properties").and_then(Value::as_object).into_iter().flatten() {
            assert!(schema.get("description").and_then(Value::as_str).is_some_and(|d| !d.is_empty()), "{name}: say what `{argument}` is");
        }
    }
}

#[test]
fn commands_run_and_say_what_is_wrong() {
    let mut app = App::new(&egui::Context::default(), Home::passing());
    let status = command::run(&mut app, "app_status", Object::new()).unwrap();
    assert_eq!(status["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!((&status["dialogs"], &status["theme"]), (&json!([]), &json!("system")));

    let status = command::run(&mut app, "set_theme", arguments(json!({ "theme": "dark" }))).unwrap();
    assert_eq!((app.settings.theme, &status["theme"]), (Theme::Dark, &json!("dark")));
    let status = command::run(&mut app, "open_dialog", arguments(json!({ "dialog": "about" }))).unwrap();
    assert_eq!(status["dialogs"], json!(["about"]));
    let status = command::run(&mut app, "open_dialog", arguments(json!({ "dialog": "settings" }))).unwrap();
    assert_eq!(status["dialogs"], json!(["about", "settings"]), "several can be open");
    assert_eq!(command::run(&mut app, "close_dialog", arguments(json!({ "dialog": "about" }))).unwrap()["dialogs"], json!(["settings"]));
    assert_eq!(command::run(&mut app, "close_dialog", Object::new()).unwrap()["dialogs"], json!([]));
    assert_eq!(command::run(&mut app, "quit", Object::new()).unwrap()["quitting"], true);

    let wrong = |app: &mut App, name: &str, a: Value| command::run(app, name, arguments(a)).unwrap_err();
    assert!(wrong(&mut app, "fly", json!({})).contains("fly"));
    let theme = wrong(&mut app, "set_theme", json!({ "theme": "pink" }));
    assert!(theme.contains("pink") && theme.contains("light"), "{theme}");
    assert!(wrong(&mut app, "set_theme", json!({})).contains("theme"));
    let unknown = wrong(&mut app, "set_theme", json!({ "theme": "dark", "colour": 1 }));
    assert!(unknown.contains("colour"), "{unknown}");
    assert_eq!(app.settings.theme, Theme::Dark, "nothing changed");
}

/// What AI is told about a result is what it gets.
#[test]
fn results_have_everything_their_schema_promises() {
    let mut app = App::new(&egui::Context::default(), Home::passing());
    let status = command::run(&mut app, "app_status", Object::new()).unwrap();
    let schema = &command::find("app_status").unwrap().output;
    let promised: Vec<&str> = schema["required"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(promised.contains(&"version") && promised.iter().all(|k| status.get(k).is_some()), "{promised:?}");
    assert_eq!(schema["properties"].as_object().unwrap().len(), status.as_object().unwrap().len());
}
