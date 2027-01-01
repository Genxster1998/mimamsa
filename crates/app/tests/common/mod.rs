//! The app without a window, as tests use it: through commands, as AI does, and
//! with a mouse and keys.

// No test needs all of this.
#![allow(dead_code)]

use egui::{Event, Key, Modifiers, PointerButton, accesskit::Node, pos2, vec2};
use egui_inspection::protocol::{Request, Response};
use mimamsa::command::Object;
use mimamsa::control::{Answer, Ask, headless::Headless};
use mimamsa::settings::Home;
use serde_json::{Value, json};

pub struct Run(pub Headless);

impl Run {
    /// The example with its model in front.
    pub fn example() -> Self {
        let mut me = Self(Headless::for_person(Home::passing()));
        me.0.resize(vec2(1400.0, 900.0), 1.0);
        me.ask("open_example", json!({}));
        me.ask("open_model", json!({ "model": "Loyalty" }));
        me
    }

    /// A covariance-based copy of it with reflective constructs only.
    pub fn theory() -> Self {
        let mut me = Self::example();
        me.ask("copy_model", json!({ "name": "Theory", "kind": "cb_sem" }));
        let all: Vec<String> = me.ask("read_model", json!({}))["constructs"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().into()).collect();
        me.ask("change_constructs", json!({ "changes": [{ "constructs": all, "measurement": "reflective" }] }));
        me
    }

    pub fn try_it(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let arguments: Object = arguments.as_object().cloned().unwrap();
        match self.0.ask(Ask::Command { name: name.into(), arguments }) {
            Answer::Done(done) => Ok(done),
            Answer::Failed(problem) => Err(problem),
            other => panic!("{name}: {other:?}"),
        }
    }

    pub fn ask(&mut self, name: &str, arguments: Value) -> Value {
        self.try_it(name, arguments).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The same for a command that may take longer.
    pub fn long(&mut self, name: &str, arguments: Value) -> Value {
        let done = self.ask(name, arguments);
        assert_eq!(done["finished"], true, "{name}: {done}");
        done["result"].clone()
    }

    pub fn fails(&mut self, name: &str, arguments: Value) -> String {
        self.try_it(name, arguments).expect_err(name)
    }

    /// The number in a table of the results in front, or of others.
    pub fn number(&mut self, of: Option<&str>, [section, table, row, column]: [&str; 4]) -> f64 {
        let read = self.ask("read_results", json!({ "results": of, "sections": [section], "decimals": 10 }));
        let tables = read["sections"][0]["tables"].as_array().unwrap();
        let table = tables.iter().find(|t| t["title"] == table).unwrap_or_else(|| panic!("{section} has no {table}: {tables:?}"));
        let at = table["columns"].as_array().unwrap().iter().position(|c| c == column).unwrap_or_else(|| panic!("no {column} in {}", table["columns"]));
        let row = table["rows"].as_array().unwrap().iter().find(|r| r["name"] == row).unwrap_or_else(|| panic!("no {row} in {table}"));
        row["cells"][at].as_f64().unwrap_or_else(|| panic!("{row}"))
    }

    pub fn path(&mut self, name: &str) -> f64 {
        self.number(None, ["Path coefficients", "Path coefficients", name, "Path coefficient"])
    }

    /// Until what was begun with the mouse is done.
    pub fn wait(&mut self) {
        while !self.0.app.jobs.running.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            self.0.settle();
        }
    }

    pub fn project(&mut self) -> Value {
        self.ask("app_status", json!({}))["project"].clone()
    }

    /// The names of all results.
    pub fn results(&mut self) -> Vec<String> {
        self.project()["results"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().into()).collect()
    }

    pub fn nodes(&mut self) -> Vec<Node> {
        match self.0.ask(Ask::Screen(Request::GetTree)) {
            Answer::Screen(Response::Tree { accesskit: Some(tree), .. }) => tree.nodes.into_iter().map(|(_, n)| n).collect(),
            other => panic!("no tree: {other:?}"),
        }
    }

    /// Presses the last control of this name: that of a pop-up window, if one is open.
    pub fn press(&mut self, name: &str) {
        let nodes = self.nodes();
        let here = |is: fn(&Node) -> Option<&str>| nodes.iter().rfind(|n| is(n) == Some(name) && n.bounds().is_some());
        // A field may show the same words that something else is called.
        let node = here(Node::label).or_else(|| here(Node::value)).unwrap_or_else(|| panic!("nothing is called {name}"));
        self.press_at(node.bounds().unwrap());
    }

    fn press_at(&mut self, b: egui::accesskit::Rect) {
        let pos = pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        let press = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.0.person(vec![Event::PointerMoved(pos), press(true), press(false), Event::PointerGone]);
    }

    /// Opens a list of variables that drops down, looks for one and presses it.
    /// Other controls behind it may have the same name.
    pub fn choose(&mut self, list: &str, name: &str) {
        let places = |run: &mut Self| run.nodes().iter().filter(|n| n.label() == Some(name)).filter_map(Node::bounds).collect::<Vec<_>>();
        let before = places(self);
        self.press(list);
        self.0.person(vec![Event::Text(name.into())]);
        let new = places(self).into_iter().find(|b| !before.contains(b)).unwrap_or_else(|| panic!("{list} doesn't offer {name}"));
        self.press_at(new);
    }

    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.0.person(vec![Event::ModifiersChanged(modifiers), event(true), event(false), Event::ModifiersChanged(Modifiers::NONE)]);
    }
}

pub fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} isn't {b}");
}
