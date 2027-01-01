//! The app used with a mouse, as a person does. Commands don't go through the
//! tables and lists that are drawn, so what happens there is tested here.

mod common;

use common::Run;
use egui::accesskit::{Node, Rect, Role};
use egui::{Event, Modifiers, PointerButton, pos2};
use mimamsa::control::headless::Headless;
use mimamsa::settings::Home;
use serde_json::{Value, json};

/// Each press in a frame of its own, as in a window.
fn press(run: &mut Run, place: Rect, button: PointerButton, times: usize) {
    press_at(run, place, 90.0, button, times);
}

/// The same so many points from the left.
fn press_at(run: &mut Run, place: Rect, right: f64, button: PointerButton, times: usize) {
    let pos = pos2((place.x0 + right).min((place.x0 + place.x1) / 2.0) as f32, ((place.y0 + place.y1) / 2.0) as f32);
    run.0.person(vec![Event::PointerMoved(pos)]);
    for pressed in (0..times).flat_map(|_| [true, false]) {
        run.0.person(vec![Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }]);
    }
}

/// Where a row of a table or a line of a list is, by what it begins with.
fn row(run: &mut Run, role: Role, name: &str) -> Rect {
    let nodes = run.nodes();
    let found = nodes.iter().find(|n| n.role() == role && n.label().is_some_and(|l| l.starts_with(name))).and_then(Node::bounds);
    found.unwrap_or_else(|| panic!("no {name} among {:?}", nodes.iter().filter(|n| n.role() == role).filter_map(Node::label).collect::<Vec<_>>()))
}

fn shows(run: &mut Run, name: &str) -> bool {
    run.nodes().iter().any(|n| [n.label(), n.value()].contains(&Some(name)))
}

fn data(run: &mut Run) -> Value {
    run.project()["data"][0].clone()
}

#[test]
fn rows_of_every_table_can_be_pressed() {
    let mut run = Run::example();
    for (page, first, second, offer) in
        [("variables", "Name: id", "Name: age", "Reverse…"), ("answers", "Row: 1: ", "Row: 3: ", "Copy"), ("groups", "Name: New customers", "Name: Returning customers", "Change…")]
    {
        run.ask("open_data", json!({ "data": "Simulated survey", "page": page }));
        for name in [first, second] {
            let place = row(&mut run, Role::Row, name);
            press(&mut run, place, PointerButton::Primary, 1);
            assert!(!shows(&mut run, offer), "{page}: a menu opened by itself");
        }
        let place = row(&mut run, Role::Row, second);
        press(&mut run, place, PointerButton::Secondary, 1);
        assert!(shows(&mut run, offer), "{page}: a right-click offers {offer}");
        run.key(egui::Key::Escape, Modifiers::NONE);
        assert!(!shows(&mut run, offer), "{page}: the menu closes");
    }
    run.ask("open_data", json!({ "data": "Simulated survey", "page": "answers" }));
    let place = row(&mut run, Role::Row, "Row: 3: ");
    // With more than one cell selected, the menu is still about the pressed one.
    press_at(&mut run, place, 150.0, PointerButton::Primary, 1);
    run.key(egui::Key::ArrowRight, Modifiers::SHIFT);
    press_at(&mut run, place, 150.0, PointerButton::Secondary, 1);
    let offers: Vec<String> = run.nodes().iter().filter_map(|n| n.label().filter(|l| l.starts_with("Only rows")).map(String::from)).collect();
    assert_eq!(offers, ["Only rows with 1 · New"]);
    run.press(&offers[0]);
    run.wait();
    assert_eq!(data(&mut run)["shown"], 265);
    for (right, menu) in [(90.0, true), (10.0, false)] {
        press_at(&mut run, place, right, PointerButton::Secondary, 1);
        assert_eq!(egui::Popup::is_any_open(&run.0.ctx), menu, "only the number of a row has no menu");
        run.key(egui::Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn groups_are_looked_at_and_shown_with_the_mouse() {
    let mut run = Run::example();
    run.ask("open_data", json!({ "data": "Simulated survey" }));
    for (name, rows) in [("New customers", "265"), ("Returning customers", "235")] {
        // In the left sidebar, then in the table that this opens.
        let place = row(&mut run, Role::Button, name);
        press(&mut run, place, PointerButton::Primary, 1);
        let place = row(&mut run, Role::Row, &format!("Name: {name}"));
        press(&mut run, place, PointerButton::Primary, 1);
        assert!(shows(&mut run, "Delete group") && run.nodes().iter().any(|n| n.label().is_some_and(|l| l.contains(rows))), "{name}");
    }
    let place = row(&mut run, Role::Row, "Name: New customers");
    press(&mut run, place, PointerButton::Secondary, 1);
    run.press("Show only these rows");
    run.wait();
    assert_eq!(data(&mut run)["shown"], 265);
    run.ask("open_data", json!({ "data": "Simulated survey", "page": "groups" }));
    let place = row(&mut run, Role::Row, "Name: Returning customers");
    press(&mut run, place, PointerButton::Primary, 2);
    assert!(run.ask("app_status", json!({}))["dialogs"].to_string().contains("change_group"), "a double-click changes a group");
}

#[test]
fn groups_in_the_sidebar_have_a_menu() {
    let mut run = Run::example();
    run.ask("open_data", json!({ "data": "Simulated survey" }));
    let place = row(&mut run, Role::Button, "New customers");
    press(&mut run, place, PointerButton::Secondary, 1);
    run.press("Show only these rows");
    run.wait();
    assert_eq!(data(&mut run)["shown"], 265);
    let place = row(&mut run, Role::Button, "Returning customers");
    press(&mut run, place, PointerButton::Secondary, 1);
    run.press("Change…");
    assert!(shows(&mut run, "Returning customers") && run.ask("app_status", json!({}))["dialogs"].to_string().contains("change_group"));
}

#[test]
fn the_example_is_opened_as_it_was_left() {
    let mut run = Run::example();
    run.ask("delete_groups", json!({ "data": "Simulated survey", "groups": ["New customers"] }));
    for close in [false, true] {
        if close {
            run.ask("close_project", json!({}));
        }
        run.long("open_example", json!({}));
        assert_eq!((&run.project()["name"], data(&mut run)["groups"].as_array().unwrap().len()), (&json!("Example"), 1));
    }
    // Somebody's own project may have that name.
    run.ask("rename_project", json!({ "project": "Example", "new_name": "Mine" }));
    run.ask("create_project", json!({ "name": "Example" }));
    run.long("open_example", json!({}));
    assert_eq!(run.project()["name"], "Example 2");
}

#[test]
fn what_is_folded_up_stays_so() {
    let mut home = Home::passing();
    home.settings = Some(home.projects.with_file_name("settings.json"));
    let app = |home: &Home| {
        let mut run = Run(Headless::for_person(home.clone()));
        run.long("open_example", json!({}));
        run
    };
    let mut run = app(&home);
    assert!(shows(&mut run, "New customers"));
    let place = row(&mut run, Role::Button, "Groups");
    press(&mut run, place, PointerButton::Primary, 1);
    assert!(!shows(&mut run, "New customers"));
    drop(run);
    assert!(!shows(&mut app(&home), "New customers"), "in the next window, too");
    assert!(shows(&mut app(&Home::passing()), "New customers"), "but not for others");
}
