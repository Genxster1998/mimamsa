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

/// What is on the clipboard: the text, and how many cells the table has.
fn copied(run: &Run) -> (String, usize) {
    let kept = run.0.app.clipboard.kept().expect("something was copied");
    (kept.text.clone(), kept.html.matches("<td").count())
}

#[test]
fn tables_of_results_are_copied_with_the_mouse_and_the_keyboard() {
    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    run.ask("open_results", json!({ "section": "R-square" }));
    run.press("Copy this table");
    let (whole, cells) = copied(&run);
    let lines: Vec<Vec<&str>> = whole.lines().map(|l| l.split('\t').collect()).collect();
    assert!(lines.len() > 2 && lines.iter().all(|l| l.len() == lines[0].len()) && cells == lines.len() * lines[0].len(), "{whole}");
    assert!(shows(&mut run, "Copied"));

    // A cell, this and the one beside it, and then everything.
    let name = lines[1][0];
    let place = row(&mut run, Role::Row, &format!("{}: {name}", lines[0][0]));
    press(&mut run, place, PointerButton::Primary, 1);
    run.0.person(vec![Event::Copy]);
    assert_eq!(copied(&run), (name.into(), 1));
    run.key(egui::Key::ArrowRight, Modifiers::SHIFT);
    run.0.person(vec![Event::Copy]);
    assert_eq!(copied(&run), (lines[1][..2].join("\t"), 2));
    run.key(egui::Key::A, Modifiers::COMMAND);
    run.0.person(vec![Event::Copy]);
    assert_eq!(copied(&run), (whole.clone(), cells), "all of it comes with its titles");

    // The menu is about the selected cells, or about the one that was pressed.
    press(&mut run, place, PointerButton::Primary, 1);
    run.key(egui::Key::ArrowRight, Modifiers::SHIFT);
    for (button, text) in [("Copy", lines[1][..2].join("\t")), ("Copy with titles", format!("{}\n{}", lines[0][..2].join("\t"), lines[1][..2].join("\t"))), ("Copy the whole table", whole.clone())] {
        press(&mut run, place, PointerButton::Secondary, 1);
        run.press(button);
        assert_eq!(copied(&run).0, text, "{button}");
    }
    let other = row(&mut run, Role::Row, &format!("{}: {}", lines[0][0], lines[2][0]));
    press(&mut run, other, PointerButton::Secondary, 1);
    run.press("Copy");
    assert_eq!(copied(&run).0, lines[2][0]);
}

#[test]
fn tables_of_results_are_arranged_with_the_mouse() {
    const T: &str = "T statistics (|O/STDEV|)";
    let mut run = Run::example();
    run.long("bootstrap_pls", json!({ "samples": 200, "seed": 1 }));
    run.ask("open_results", json!({ "section": "Path coefficients" }));
    let arranged = |run: &mut Run| run.ask("open_results", json!({}))["shown"]["arranged"].clone();
    let first = |run: &mut Run| {
        let rows: Vec<Node> = run.nodes().into_iter().filter(|n| n.role() == Role::Row).collect();
        let top = |n: &&Node| n.bounds().map_or(i64::MAX, |b| b.y0 as i64);
        rows.iter().min_by_key(top).and_then(Node::label).unwrap().to_string()
    };
    let before = first(&mut run);
    // Lowest first, highest first, and then not any more.
    run.press("Sort by Path: lowest first");
    assert_eq!(arranged(&mut run)["sort_by"], json!([{ "column": "Path", "descending": false }]));
    assert!(first(&mut run).starts_with("Path: PRICE"), "{}", first(&mut run));
    run.press("Sort by Path: highest first");
    assert_eq!(arranged(&mut run)["sort_by"][0]["descending"], true);
    run.press("Sort by Path: not any more");
    assert_eq!((arranged(&mut run), first(&mut run)), (Value::Null, before.clone()));

    // A right-click on a title offers more.
    let title = row(&mut run, Role::Button, "Sort by P values");
    press(&mut run, title, PointerButton::Secondary, 1);
    run.press("Only what is green");
    assert_eq!(arranged(&mut run)["limits"], json!([{ "column": "P values", "test": "good" }]));
    let title = row(&mut run, Role::Button, "Sort by T statistics");
    press(&mut run, title, PointerButton::Secondary, 1);
    run.press("Hide this column");
    assert_eq!(arranged(&mut run)["hidden_columns"], json!([T]));
    assert!(!shows(&mut run, &format!("Sort by {T}: lowest first")));

    // What is done is undone above the table, or all at once in the window for it.
    run.press(&format!("Without {T}. Press to undo that."));
    assert_eq!(arranged(&mut run)["hidden_columns"], Value::Null);
    run.press("Sort, filter and hide columns");
    run.press(T);
    run.press("Show it like this");
    assert_eq!(arranged(&mut run)["hidden_columns"], json!([T]));
    run.press("Sort, filter and hide columns");
    run.press("Show it as calculated");
    assert_eq!((arranged(&mut run), first(&mut run)), (Value::Null, before));

    // No rows at all.
    run.ask("arrange_table", json!({ "containing": "nobody" }));
    run.press("Show all rows");
    assert_eq!(arranged(&mut run), Value::Null);
}

#[test]
fn results_are_compared_with_the_mouse() {
    let mut run = Run::example();
    run.long("estimate_pls", json!({}));
    run.long("estimate_pls", json!({ "scheme": "factor", "name": "Factor weighting" }));
    // Its tab has the same name, but isn't as far to the left.
    let named = |n: &Node| n.bounds().filter(|_| n.label() == Some("Loyalty, PLS-SEM"));
    let other = run.nodes().iter().filter_map(named).min_by(|a, b| a.x0.total_cmp(&b.x0)).unwrap();
    press(&mut run, other, PointerButton::Secondary, 1);
    run.press("Compare with Factor weighting");
    run.wait();
    assert_eq!(run.results()[2], "Comparison of Factor weighting and Loyalty, PLS-SEM");
    run.ask("open_results", json!({ "results": "Factor weighting" }));
    run.ask("open_dialog", json!({ "dialog": "compare_results" }));
    run.press("Compare");
    run.wait();
    assert_eq!(run.results().len(), 4, "in the other order, it is another one");
}

/// The tabs from the left: their names, and where they begin and end.
fn tabs(run: &mut Run, names: &[&str]) -> Vec<(String, f32, f32)> {
    let high = |b: &Rect| b.y1 - b.y0 == 28.0;
    let one = |n: &Node| Some((n.label().filter(|l| names.contains(l))?.to_string(), n.bounds().filter(high)?));
    let mut all: Vec<_> = run.nodes().iter().filter_map(one).map(|(name, b)| (name, b.x0 as f32, b.x1 as f32)).collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all
}

/// Pulls something from one place to another, as with the edge of a sidebar.
fn pull(run: &mut Run, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    run.0.person(vec![Event::PointerMoved(from), button(from, true), Event::PointerMoved(from.lerp(to, 0.5)), Event::PointerMoved(to), button(to, false)]);
}

#[test]
fn the_tabs_begin_at_the_sidebar_and_can_be_scrolled() {
    let names = ["Simulated survey", "Loyalty", "First idea", "Second idea", "With price", "Without trust", "A longer name for a model"];
    let mut run = Run::example();
    run.ask("open_data", json!({ "data": "Simulated survey" }));
    run.ask("open_model", json!({ "model": "Loyalty" }));
    let high = run.nodes().iter().filter(|n| n.label() == Some("Loyalty")).filter_map(Node::bounds).find(|b| b.y1 - b.y0 == 28.0).map(|b| ((b.y0 + b.y1) / 2.0) as f32).unwrap();
    let edge = tabs(&mut run, &names)[0].1;
    assert!(edge > 200.0 && !shows(&mut run, "Tabs further left"), "no arrows while all tabs fit: {edge}");
    for name in &names[2..] {
        run.ask("copy_model", json!({ "model": "Loyalty", "name": name }));
        run.ask("open_model", json!({ "model": name }));
    }
    run.0.settle();
    // Whatever is done, a tab begins right at the sidebar. Gives the first one there.
    let strip = edge - run.0.app.settings.left.width;
    let first = |run: &mut Run| {
        run.0.settle();
        let (tabs, edge) = (tabs(run, &names), strip + run.0.app.settings.left.width);
        assert_eq!(tabs.len(), names.len(), "{tabs:?}");
        tabs.iter().position(|t| (t.1 - edge).abs() < 1.0).unwrap_or_else(|| panic!("no tab begins at {edge}: {tabs:?}"))
    };
    let last = tabs(&mut run, &names)[6].clone();
    let end = row(&mut run, Role::Button, "Tabs further left").x0 as f32;
    let start = first(&mut run);
    assert!(start > 0 && last.2 <= end, "the one in front is seen as a whole: {last:?}, {end}");

    // Making the sidebars wider moves no tab out of its place, and neither does making them as they were.
    for (left, by) in [(true, 60.0), (true, -60.0), (false, -60.0), (false, 60.0)] {
        let width = |run: &Run| if left { run.0.app.settings.left.width } else { run.0.app.settings.right.width };
        let before = width(&run);
        let at = if left { strip + before - 2.0 } else { run.0.ctx.content_rect().right() - before + 2.0 };
        pull(&mut run, pos2(at, 500.0), pos2(at + by, 500.0));
        assert!((width(&run) - before).abs() > 40.0, "{left} {by}: {before} {}", width(&run));
        assert_eq!(first(&mut run), start, "{left} {by}");
    }

    // The wheel, in lines as of a mouse and in points as of a trackpad.
    let wheel = |unit, x, y| Event::MouseWheel { unit, delta: egui::vec2(x, y), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE };
    run.0.person(vec![Event::PointerMoved(pos2(edge + 100.0, high))]);
    run.0.person(vec![wheel(egui::MouseWheelUnit::Line, 0.0, 1.0)]);
    assert_eq!(first(&mut run), start - 1);
    run.0.person(vec![wheel(egui::MouseWheelUnit::Point, 2000.0, 0.0)]);
    std::thread::sleep(std::time::Duration::from_millis(5));
    for _ in 0..3 {
        run.0.settle();
    }
    assert_eq!(first(&mut run), 0);
    run.press("Tabs further right");
    assert_eq!(first(&mut run), 1);
    run.press("Tabs further left");
    assert_eq!(first(&mut run), 0);
    // A name that is cut short is shown as a whole below the pointer.
    let long = "A name that is much too long for the tab that it stands on";
    run.ask("copy_model", json!({ "model": "Loyalty", "name": long }));
    for (name, more) in [(long, 1), ("Loyalty", 0)] {
        run.ask("open_model", json!({ "model": name }));
        run.0.person(vec![Event::PointerMoved(pos2(600.0, 600.0))]);
        let named = |run: &mut Run| run.nodes().iter().filter(|n| [n.label(), n.value()].contains(&Some(name))).count();
        let before = named(&mut run);
        let (_, left, _) = tabs(&mut run, &[name])[0];
        run.0.person(vec![Event::PointerMoved(pos2(left + 30.0, high))]);
        // It takes half a second, which is 30 frames.
        run.0.person(vec![Event::WindowFocused(true); 40]);
        assert_eq!(named(&mut run) - before, more, "{name}");
    }
    run.ask("close_model", json!({ "model": long }));
    // Opening one brings it into view.
    run.ask("open_model", json!({ "model": names[5] }));
    assert!(first(&mut run) > 0 && tabs(&mut run, &names)[5].2 <= end);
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

/// What the bar at the bottom says on the right.
#[test]
fn the_bar_at_the_bottom_says_what_matters() {
    let mut run = Run::example();
    let says = |run: &mut Run, start: &str| run.nodes().iter().filter_map(|n| n.label().or(n.value())).find(|t| t.contains(start)).map(String::from);
    run.ask("open_data", json!({ "data": "Simulated survey", "page": "answers" }));
    run.ask("open_data", json!({ "data": "Simulated survey", "page": "variables" }));
    run.wait();
    let missing = says(&mut run, "missing answers").expect("it counts what is missing");
    run.ask("open_data", json!({ "page": "answers" }));
    run.press(&missing);
    assert_eq!(run.project()["page"], "variables");

    run.ask("open_model", json!({ "model": "Loyalty" }));
    assert!(says(&mut run, "Saved").is_some());
    run.long("estimate_pls", json!({ "group": "New customers" }));
    let used = says(&mut run, "rows used").expect("it says how many rows");
    assert!(used.ends_with(" of 500 rows used"), "{used}");
    assert!(says(&mut run, "Calculated in").is_some());
    run.press("3 decimals");
    run.press("5 decimals");
    assert_eq!(run.ask("app_status", json!({}))["decimals"], 5);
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
