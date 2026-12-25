//! AI using the app: by its commands, and by the screen.

use std::sync::Arc;
use std::time::Duration;

use egui_inspection_tools::{BoxFuture, Content, ToolOutput};
use mimamsa::app::Dialog;
use mimamsa::control::headless::Headless;
use mimamsa::control::link::{Here, Link, Screen};
use mimamsa::control::{Answer, Ask};
use mimamsa::settings::{Home, Theme};
use serde_json::{Value, json};

fn tool(app: &Arc<Here>, name: &str, arguments: Value) -> ToolOutput {
    let sleep = |time: Duration| -> BoxFuture<'static, ()> { Box::pin(tokio::time::sleep(time)) };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(egui_inspection_tools::call(&Screen(app.clone()), &sleep, name, arguments.as_object().cloned().unwrap()))
}

fn press(app: &Arc<Here>, label: &str) {
    let output = tool(app, "ui_click", json!({ "label_contains": label }));
    if output.is_error {
        let screen = tool(app, "ui_widget_tree", json!({}));
        panic!("pressing `{label}`: {output:?}\nOn the screen: {screen:?}\nOpen: {:?}, message: {:?}", app.with(|h| h.app.dialogs.clone()), app.with(|h| h.app.message.clone()));
    }
}

#[test]
fn ai_finds_and_presses_controls_by_name() {
    let app = Here::new(Headless::new(Home::passing()));
    press(&app, "Settings");
    assert_eq!(app.with(|h| h.app.dialogs.clone()), [Dialog::Settings]);
    press(&app, "Theme: Dark");
    assert_eq!(app.with(|h| h.app.settings.theme), Theme::Dark);
    let Content::Text(text) = &tool(&app, "ui_widget_tree", json!({ "label_contains": "Theme: Dark" })).content[0] else { panic!("not text") };
    assert!(text.contains("\"on\""), "the choice says that it is made: {text}");
    let closed = tool(&app, "ui_press_key", json!({ "key": "Escape" }));
    assert!(!closed.is_error, "{closed:?}");
    assert!(app.with(|h| h.app.dialogs.is_empty()));
}

#[test]
fn only_a_person_can_let_ai_into_their_windows() {
    let app = Here::new(Headless::new(Home::passing()));
    press(&app, "Settings");
    press(&app, "Let AI use windows I open");
    assert!(!app.with(|h| h.app.settings.ai_may_join), "AI let itself in");
    let status = app.with(|h| mimamsa::command::run(&mut h.app, "app_status", Default::default()).unwrap());
    assert!(status["message"].as_str().unwrap().contains("Only a person"), "AI is told why: {status}");
    // Nor by the keyboard.
    for _ in 0..20 {
        for key in ["Tab", "Space"] {
            tool(&app, "ui_press_key", json!({ "key": key }));
            assert!(!app.with(|h| h.app.settings.ai_may_join), "AI let itself in with {key}");
        }
    }

    // A person's press on the very same place does it.
    let app = Here::new(Headless::new(Home::passing()));
    press(&app, "Settings");
    let found = tool(&app, "ui_widget_tree", json!({ "label_contains": "Let AI use windows I open" })).structured.unwrap();
    let it = tool(&app, "ui_get_widget", json!({ "id": found["nodes"][0]["id"] })).structured.unwrap();
    let at = |k: &str| it["node"]["bounds"][k].as_f64().unwrap_or_else(|| panic!("no `{k}` in {it}")) as f32;
    let pos = egui::pos2(at("x") + 4.0, at("y") + 4.0);
    app.with(|h| {
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        h.person(vec![egui::Event::PointerMoved(pos), button(true), button(false)]);
        assert!(h.app.settings.ai_may_join, "a person can");
    });
}

#[test]
fn the_settings_are_whole_wherever_the_projects_are() {
    let mut widths = Vec::new();
    for n in 0..60 {
        let app = Here::new(Headless::new(Home::passing()));
        let folder = app.with(|h| h.app.projects_folder()).with_file_name("i".repeat(n + 1));
        std::fs::create_dir_all(&folder).unwrap();
        let set = Ask::Command { name: "set_projects_folder".into(), arguments: json!({ "path": folder }).as_object().cloned().unwrap() };
        assert!(matches!(app.ask(set), Ok(Answer::Done(_))));
        press(&app, "Settings");
        let tree = tool(&app, "ui_widget_tree", json!({})).structured.unwrap().to_string();
        for name in ["Choose…", "Let AI use windows I open", "AI app: Claude Code", "Copy these instructions"] {
            assert!(tree.contains(name), "no `{name}` with the projects in {}: {tree}", folder.display());
        }
        widths.push(app.with(|h| h.ctx.memory(|m| m.area_rect(egui::Id::unique(("dialog", Dialog::Settings))))).unwrap().width());
    }
    // No path makes the pop-up wider than what is in it.
    assert!(widths.iter().all(|w| *w < mimamsa_ui::width::MODAL_LG + 40.0), "{widths:?}");
}

#[test]
fn ai_reads_the_screen_without_noise() {
    let app = Here::new(Headless::new(Home::passing()));
    let tree = tool(&app, "ui_widget_tree", json!({}));
    let text = tree.structured.unwrap().to_string();
    assert!(text.contains("No project open") && text.contains("AI connected"), "{text}");
    assert!(!text.contains("TextRun"), "runs of characters only repeat the text around them: {text}");
}
