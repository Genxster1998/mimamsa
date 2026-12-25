//! Readable names for controls.
//!
//! Everything a person can press or type in has a name in words, so that AI
//! and screen readers can find it. A control that shows its own text already
//! has one; these are for the ones that only show a picture, and for saying
//! what a value belongs to.

use egui::accesskit::{Action, Node, Role, Toggled};
use egui::{Response, WidgetInfo};

use crate::icons::is_picture;

/// Names a button that only shows a picture. The name is its tooltip too.
pub fn named(r: Response, name: &str) -> Response {
    self::name(&r, name);
    r.on_hover_text(name)
}

/// The same for a button that stays pressed.
pub fn named_choice(r: Response, on: bool, name: &str) -> Response {
    name_choice(&r, on, name);
    r.on_hover_text(name)
}

pub fn name(r: &Response, name: &str) {
    r.widget_info(|| WidgetInfo::labeled(Role::Button, r.enabled(), name));
}

pub fn name_choice(r: &Response, on: bool, name: &str) {
    r.widget_info(|| WidgetInfo::selected(Role::Button, r.enabled(), on, name));
}

/// Makes text that is only painted readable.
pub fn name_text(r: &Response, text: &str) {
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

/// Has a label read as something else than it shows.
pub fn say(ui: &egui::Ui, r: &Response, words: &str) {
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_value(words));
}

/// Leaves out a label whose words the control around it says.
pub fn said_already(ui: &egui::Ui, r: &Response) {
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_hidden());
}

/// Names what opens and closes something below it.
pub fn name_fold(ui: &egui::Ui, r: &Response, open: bool, name: &str) {
    self::name(r, name);
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_expanded(open));
}

/// Names a field, a number or a list of values, which keeps saying its value.
pub fn name_control(ui: &egui::Ui, r: &Response, name: &str) {
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(name));
}

/// Tidies what the window tells AI and screen readers: the icon font's
/// pictures go, and a switch, a choice or a fold says in words how it stands.
/// Has to be registered before any plugin that passes this on.
pub struct ReadableNames;

impl egui::Plugin for ReadableNames {
    fn debug_name(&self) -> &'static str {
        "readable_names"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if let Some(update) = &mut output.platform_output.accesskit_update {
            for (_, node) in &mut update.nodes {
                tidy(node);
            }
        }
    }
}

fn tidy(node: &mut Node) {
    // A run of text also says where each of its characters is: leave it whole.
    if node.role() == Role::TextRun {
        return;
    }
    if let Some(label) = node.label().and_then(without_pictures) {
        if label.is_empty() {
            node.clear_label();
        } else {
            node.set_label(label);
        }
    }
    if let Some(value) = node.value().and_then(without_pictures) {
        // Nothing but a picture beside some text: nobody needs to hear of it.
        if value.is_empty() && node.role() == Role::Label && !node.supports_action(Action::Click) {
            node.set_hidden();
        }
        node.set_value(value);
    }
    if node.value().is_none()
        && let Some(state) = state(node)
    {
        node.set_value(state);
    }
}

/// The text without pictures, or `None` if it has none.
fn without_pictures(text: &str) -> Option<String> {
    text.contains(is_picture).then(|| text.split(is_picture).map(str::trim).filter(|words| !words.is_empty()).collect::<Vec<_>>().join(" "))
}

fn state(node: &Node) -> Option<&'static str> {
    if let Some(open) = node.is_expanded() {
        return Some(if open { "open" } else { "closed" });
    }
    Some(match node.toggled()? {
        Toggled::True => "on",
        Toggled::False => "off",
        Toggled::Mixed => "mixed",
    })
}

/// The controls in an accessibility tree that a person can use but that have
/// no name, as `role at x, y`. Tests keep this empty on every screen.
pub fn unnamed(update: &egui::accesskit::TreeUpdate) -> Vec<String> {
    let labels: std::collections::HashMap<_, _> = update.nodes.iter().map(|(id, node)| (*id, node)).collect();
    update
        .nodes
        .iter()
        .filter(|(_, node)| is_control(node))
        .filter(|(_, node)| {
            // A label's words are its value.
            let words = if node.role() == Role::Label { node.value() } else { node.label() };
            let own = words.is_some_and(|w| !w.trim().is_empty());
            let by_another = node.labelled_by().iter().any(|id| labels.get(id).is_some_and(|n| n.value().or(n.label()).is_some()));
            !own && !by_another
        })
        .map(|(_, node)| {
            let at = node.bounds().map_or_else(String::new, |b| format!(" at {:.0}, {:.0}", b.x0, b.y0));
            format!("{:?}{at}", node.role())
        })
        .collect()
}

fn is_control(node: &Node) -> bool {
    matches!(
        node.role(),
        Role::Button
            | Role::CheckBox
            | Role::ColorWell
            | Role::ComboBox
            | Role::Link
            | Role::MenuItem
            | Role::MultilineTextInput
            | Role::RadioButton
            | Role::SearchInput
            | Role::Slider
            | Role::SpinButton
            | Role::Switch
            | Role::Tab
            | Role::TextInput
    ) || (node.supports_action(Action::Click) && !matches!(node.role(), Role::Window | Role::ScrollBar))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::TreeUpdate;

    fn tree(add: impl Fn(&mut egui::Ui)) -> TreeUpdate {
        let ctx = egui::Context::default();
        crate::apply(&ctx);
        ctx.enable_accesskit();
        let mut last = None;
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| add(ui));
            });
            out.textures_delta.clear();
            last = out.platform_output.accesskit_update;
        }
        last.expect("a tree")
    }

    fn said(update: &TreeUpdate) -> Vec<(Role, String, String)> {
        let words = |s: Option<&str>| s.unwrap_or_default().to_string();
        let mut said: Vec<_> = update.nodes.iter().filter(|(_, n)| is_control(n)).map(|(_, n)| (n.role(), words(n.label()), words(n.value()))).collect();
        // The tree lists them in no particular order.
        said.sort_by(|a, b| a.1.cmp(&b.1));
        said
    }

    #[test]
    fn a_picture_button_says_its_name() {
        let t = tree(|ui| {
            crate::icon_button(ui, "settings", "Settings");
            crate::toolbar_button(ui, "plus", "New project");
        });
        assert_eq!(unnamed(&t), Vec::<String>::new());
        assert_eq!(said(&t), [(Role::Button, "New project".into(), String::new()), (Role::Button, "Settings".into(), String::new())]);
    }

    #[test]
    fn a_button_with_a_picture_and_text_says_only_the_text() {
        let t = tree(|ui| {
            let _ = ui.button(crate::icons::with("history", "Recent"));
            let _ = ui.button(format!("Close {}", crate::icons::with("info", "About")));
        });
        assert_eq!(said(&t), [(Role::Button, "Close About".into(), String::new()), (Role::Button, "Recent".into(), String::new())]);
    }

    #[test]
    fn choices_switches_and_folds_say_how_they_stand() {
        let t = tree(|ui| {
            let (mut pick, mut on) = (0, true);
            crate::segmented(ui, "Theme", &mut pick, &[(0, "Dark"), (1, "Light")]);
            ui.checkbox(&mut on, "Follow missing values");
            crate::fold(ui, "names test", "Advanced", |_| {});
        });
        let said = said(&t);
        let said: Vec<_> = said.iter().map(|(_, name, state)| (name.as_str(), state.as_str())).collect();
        assert_eq!(said, [("Advanced", "closed"), ("Follow missing values", "on"), ("Theme: Dark", "on"), ("Theme: Light", "off")]);
        assert_eq!(unnamed(&t), Vec::<String>::new());
    }

    #[test]
    fn fields_say_their_name_and_keep_their_value() {
        let t = tree(|ui| {
            let (mut text, mut n) = (String::from("PLS"), 300.0);
            ui.add(crate::TextEdit::singleline(&mut text).name("Model name"));
            ui.add(crate::Number::new(&mut n).name("Iterations"));
            crate::select("scheme", "Weighting scheme").selected_text("Path").show_ui(ui, |_| {});
        });
        let said = said(&t);
        let has = |name: &str, value: &str| said.iter().any(|s| s.1 == name && s.2.contains(value));
        assert!(has("Model name", "PLS") && has("Iterations", "") && has("Weighting scheme", "Path"), "{said:?}");
        assert_eq!(unnamed(&t), Vec::<String>::new());
    }

    #[test]
    fn a_control_without_a_name_is_caught() {
        let t = tree(|ui| {
            let _ = ui.button(crate::icons::icon("settings"));
            ui.add(egui::Label::new(crate::icons::icon("x")).sense(egui::Sense::click()));
        });
        assert_eq!(unnamed(&t).len(), 2);
    }

    #[test]
    fn painted_text_is_read_and_pictures_beside_it_are_not() {
        let t = tree(|ui| {
            ui.add(egui::Label::new(crate::icons::icon("info")).selectable(false));
            ui.label("No project open");
            crate::pill(ui, "AI connected");
        });
        let mut shown: Vec<_> = t.nodes.iter().filter(|(_, n)| n.role() == Role::Label && !n.is_hidden()).filter_map(|(_, n)| n.value()).collect();
        shown.sort_unstable();
        assert_eq!(shown, ["AI connected", "No project open"]);
        assert_eq!(unnamed(&t), Vec::<String>::new());
    }
}
