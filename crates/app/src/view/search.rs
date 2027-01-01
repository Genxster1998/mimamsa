//! The search field in the toolbar. It finds commands, data, variables,
//! models, constructs, results and projects by their names.

use egui::{Key, Modifiers};
use mimamsa_ui::{self as ui, IconRow, space};
use serde_json::json;

use super::actions::{ALL, Action};
use super::fields::scale_icon;
use super::results::results_icon;
use crate::app::App;

#[derive(Default)]
pub(crate) struct Search {
    words: String,
    /// The result that Enter runs.
    at: usize,
    open: bool,
    /// A person is typing in it.
    typing: bool,
    /// It gets the keyboard in this frame.
    begin: bool,
}

impl Search {
    pub fn begin(&mut self) {
        self.begin = true;
    }
}

enum Hit {
    Action(&'static Action),
    Data(u64),
    Variable(u64, String),
    Model(String),
    /// A construct of a model.
    Construct(String, String),
    Results(String),
    /// A section of results.
    Section(String, String),
    Project(String),
}

struct Found {
    hit: Hit,
    icon: &'static str,
    title: String,
    note: String,
    /// It can't be used now.
    off: bool,
}

/// How many results are listed.
const MOST: usize = 60;
const NAME: &str = "Search commands, data, models and results";

impl App {
    pub(super) fn search(&mut self, ui: &mut egui::Ui) {
        let mut s = std::mem::take(&mut self.drafts.search);
        // Before the field gets to see these keys.
        let mut step = 0isize;
        let mut run = None;
        if s.typing && s.open {
            ui.input_mut(|i| {
                step = isize::from(i.consume_key(Modifiers::NONE, Key::ArrowDown)) - isize::from(i.consume_key(Modifiers::NONE, Key::ArrowUp));
                if i.key_pressed(Key::Escape) {
                    s.open = false;
                }
            });
        }
        let enter = s.typing && ui.input(|i| i.key_pressed(Key::Enter));
        let field = ui::search_field(ui, &mut s.words, NAME, f32::INFINITY);
        if std::mem::take(&mut s.begin) {
            field.request_focus();
            (s.open, s.at) = (true, 0);
        }
        if field.gained_focus() || field.changed() {
            (s.open, s.at) = (true, 0);
        }
        s.typing = field.has_focus();
        if !s.typing && s.words.is_empty() && field.rect.width() > 300.0 {
            let at = field.rect.right_center() - egui::vec2(space::M, 0.0);
            ui.painter().text(at, egui::Align2::RIGHT_CENTER, ui::icons::shortcut("Cmd+K"), egui::FontId::proportional(ui::size::SMALL), ui::color::ink_tertiary(ui));
        }
        if s.open {
            let found = self.find(&s.words);
            s.at = s.at.saturating_add_signed(step).min(found.len().saturating_sub(1));
            let popup = egui::Popup::from_response(&field).open(true).close_behavior(egui::PopupCloseBehavior::IgnoreClicks).gap(space::XS).width(field.rect.width().max(400.0)).show(|ui| {
                ui.set_width(field.rect.width().max(400.0));
                ui.spacing_mut().item_spacing.y = 0.0;
                if found.is_empty() {
                    ui.label(ui::hint("Nothing is called that."));
                }
                ui::Scroll::vertical().max_height(ui::GRID_ROW * 14.0).show(ui, |ui| {
                    for (i, one) in found.iter().enumerate() {
                        let row = ui::icon_row(ui, IconRow { icon: one.icon, text: &one.title, note: &one.note, selected: i == s.at, weak: one.off, ..Default::default() });
                        if row.clicked() && !one.off {
                            run = Some(i);
                        }
                        if i == s.at && step != 0 {
                            row.scroll_to_me(None);
                        }
                    }
                });
            });
            if enter && found.get(s.at).is_some_and(|f| !f.off) {
                run = Some(s.at);
            }
            if let Some(one) = run.and_then(|i| found.into_iter().nth(i)) {
                self.go(one.hit);
                field.surrender_focus();
                (s.open, s.typing) = (false, false);
                s.words.clear();
            } else if !s.typing && !field.clicked() && popup.is_none_or(|p| p.response.clicked_elsewhere()) {
                s.open = false;
            }
        }
        self.drafts.search = s;
    }

    fn go(&mut self, hit: Hit) {
        let name = |app: &Self, id: u64| app.set(id).map(|d| d.name.clone()).unwrap_or_default();
        match hit {
            Hit::Action(action) => self.press(action),
            Hit::Data(id) => self.ask("open_data", json!({ "data": name(self, id) })),
            Hit::Variable(id, variable) => {
                let data = name(self, id);
                self.ask("open_data", json!({ "data": data }));
                self.ask("select_variables", json!({ "data": data, "variables": [variable] }));
            }
            Hit::Model(model) => self.ask("open_model", json!({ "model": model })),
            Hit::Construct(model, construct) => {
                self.ask("open_model", json!({ "model": model }));
                self.ask("select_in_model", json!({ "model": model, "parts": { "constructs": [construct] } }));
            }
            Hit::Results(results) => self.ask("open_results", json!({ "results": results })),
            Hit::Section(results, section) => self.ask("open_results", json!({ "results": results, "section": section })),
            Hit::Project(name) => self.ask("open_project", json!({ "project": name })),
        }
    }

    /// What has these words in its name, the closest first.
    fn find(&self, words: &str) -> Vec<Found> {
        let words = words.to_lowercase();
        let words: Vec<&str> = words.split_whitespace().collect();
        let of_action = |action: &'static Action| {
            let lacks = self.lacks(action);
            let note = lacks.map_or_else(|| ui::icons::shortcut(action.keys), String::from);
            Found { hit: Hit::Action(action), icon: action.icon, title: action.title.into(), note, off: lacks.is_some() }
        };
        if words.is_empty() {
            return ALL.iter().filter(|a| self.lacks(a).is_none()).take(14).map(|a| of_action(a)).collect();
        }
        // How well a name fits: it begins with the words, a word in it does, or it has them somewhere.
        let rank = |name: &str| {
            let name = name.to_lowercase();
            let first = words[0];
            if name.starts_with(first) {
                0
            } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(first)) {
                1
            } else {
                2
            }
        };
        let has = |text: &str| {
            let text = text.to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let mut found: Vec<(u8, Found)> = ALL.iter().filter(|a| a.is_called(&words)).map(|a| (rank(a.title), of_action(a))).collect();
        for set in self.project.iter().flat_map(|p| &p.document.data) {
            if has(&set.name) {
                let icon = if set.is_matrix() { "grid-3x3" } else { "table-2" };
                found.push((rank(&set.name), Found { hit: Hit::Data(set.id), icon, title: set.name.clone(), note: "Data".into(), off: false }));
            }
            let mut some = 0;
            for kept in set.variables() {
                let v = &kept.variable;
                if some < MOST && (has(&v.name) || has(&v.label)) {
                    some += 1;
                    found.push((
                        rank(&v.name),
                        Found {
                            hit: Hit::Variable(set.id, v.name.clone()),
                            icon: scale_icon(v.scale),
                            title: v.name.clone(),
                            note: if v.label.is_empty() { set.name.clone() } else { v.label.clone() },
                            off: false,
                        },
                    ));
                }
            }
        }
        for set in self.project.iter().flat_map(|p| &p.document.models) {
            if has(&set.name) {
                found.push((rank(&set.name), Found { hit: Hit::Model(set.name.clone()), icon: "waypoints", title: set.name.clone(), note: "Model".into(), off: false }));
            }
            for c in set.model.constructs.iter().filter(|c| has(&c.name)).take(MOST) {
                found.push((rank(&c.name), Found { hit: Hit::Construct(set.name.clone(), c.name.clone()), icon: "circle", title: c.name.clone(), note: set.name.clone(), off: false }));
            }
        }
        for set in self.project.iter().flat_map(|p| &p.document.results) {
            if has(&set.name) {
                found.push((rank(&set.name), Found { hit: Hit::Results(set.name.clone()), icon: results_icon(set), title: set.name.clone(), note: "Results".into(), off: false }));
            }
            // The sections of those in front only: all have the same.
            if let Some(binder) = self.binder().filter(|b| b.result == set.id)
                && let Some(report) = self.project.as_ref().and_then(|p| p.known_report(set.id))
            {
                let report = binder.group.and_then(|g| report.groups.get(g)).map_or(&*report, |g| &*g.report);
                for s in report.sections.iter().filter(|s| has(&s.title)) {
                    found.push((rank(&s.title), Found { hit: Hit::Section(set.name.clone(), s.title.clone()), icon: "table-2", title: s.title.clone(), note: set.name.clone(), off: false }));
                }
            }
        }
        for project in self.shelf.list.iter().filter(|p| has(&p.name)) {
            found.push((rank(&project.name), Found { hit: Hit::Project(project.name.clone()), icon: "folder", title: project.name.clone(), note: "Project".into(), off: false }));
        }
        found.sort_by_key(|(rank, f)| (f.off, *rank));
        found.truncate(MOST);
        found.into_iter().map(|(_, f)| f).collect()
    }
}
