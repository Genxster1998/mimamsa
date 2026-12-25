//! Every screen, as a person sees it and as AI reads it.
//!
//! `scripts/remote shots` also keeps a picture of each in `dist/shots/`.

use egui::vec2;
use egui_inspection::protocol::{Request, Response};
use mimamsa::app::Ai;
use mimamsa::command::Object;
use mimamsa::control::{Answer, Ask, headless::Headless};
use mimamsa::settings::Theme;
use serde_json::{Value, json};

type Screen = (&'static str, fn(&mut Headless));

/// Add each new screen here.
const SCREENS: &[Screen] = &[
    ("start", |_| {}),
    ("settings", |h| run(h, "open_dialog", json!({ "dialog": "settings" }))),
    ("about", |h| run(h, "open_dialog", json!({ "dialog": "about" }))),
    ("problem", |h| {
        h.app.report("The settings couldn't be saved in /Users/someone/Library/Application Support/Mimamsa/settings.json: No space left on device (os error 28)".into());
        h.settle();
    }),
    ("ai connected", |h| {
        h.app.set_ai(Ai { connected: 1, pressing: false });
        h.settle();
    }),
];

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
        let mut h = Headless::for_person(None);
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
        let mut h = Headless::new(None);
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
            let mut h = Headless::for_person(None);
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
