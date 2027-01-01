//! The right sidebar: what is selected, in full, and what can be changed about it.

use std::sync::Arc;

use mimamsa_data::{Scale, Spread, Tally, Value, ValueLabel, Variable, count, grouped, listed, short};
use mimamsa_ui::{self as ui, space};
use serde_json::{Value as Json, json};

use super::actions::{COMBINE, RECODE, REVERSE};
use super::dialogs::which_text;
use super::fields::{number, scale_icon, value_name, values, values_text};
use super::{bend, chance, end, percent, plain, side_frame, three, title};
use crate::app::{App, Dialog};
use crate::glance::Shape;
use crate::project::{DataSet, Kept};
use crate::tabs::Page;

const NARROWEST: f32 = 200.0;
/// The width of the names in front of the fields.
const NAMES: f32 = 56.0;
/// The most answers that a chart shows one by one.
const BARS: usize = 12;

impl App {
    pub(super) fn right(&mut self, ui: &mut egui::Ui) {
        if !self.sides()[1] {
            return;
        }
        let frame = side_frame(ui);
        let panel = ui::right_panel("right").frame(frame).default_size(self.settings.right.width).min_size(NARROWEST);
        let shown = panel.show(ui, |ui| {
            ui::Scroll::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = space::XS;
                self.details(ui);
            });
        });
        self.widened(ui.ctx(), |s| &mut s.right, shown.response.rect.width());
    }

    fn details(&mut self, ui: &mut egui::Ui) {
        if self.board().is_some() {
            return self.model_details(ui);
        }
        if self.binder().is_some() {
            return self.results_details(ui);
        }
        let document = self.project.as_ref().map(|p| p.document.clone());
        let Some((document, tab)) = document.zip(self.tab()) else { return };
        let Some(set) = document.get(tab.data) else { return };
        let variables = set.variables();
        // On the page with the answers, the selected cells say which variables are meant.
        let of_cells = Some(tab).filter(|t| t.page == Page::Answers).and_then(|t| t.cells.selected()).map(|(_, columns)| (columns.start().max(&1) - 1..*columns.end()).collect::<Vec<_>>());
        let chosen: Vec<usize> = of_cells.unwrap_or_else(|| tab.picked.rows().collect()).into_iter().filter(|v| *v < variables.len()).collect();
        if tab.page == Page::Groups {
            let groups: Vec<_> = tab.group.rows().filter_map(|g| set.groups().get(g)).cloned().collect();
            match groups.as_slice() {
                [] => {}
                [group] => return self.about_group(ui, set, group),
                groups => return self.about_groups(ui, set, groups),
            }
        }
        match chosen.as_slice() {
            [] => self.about_data(ui, set),
            [one] => self.about_variable(ui, set, &variables[*one]),
            some => {
                let some: Vec<&Kept> = some.iter().map(|v| &variables[*v]).collect();
                self.about_several(ui, set, &some);
            }
        }
    }

    fn about_data(&mut self, ui: &mut egui::Ui, set: &DataSet) {
        title(ui, if set.is_matrix() { "grid-3x3" } else { "table-2" }, &set.name, |ui| {
            if ui::row_icon(ui, "trash-2", "Delete this data").clicked() {
                self.ask("delete_data", json!({ "data": set.name }));
            }
            for (icon, name, dialog) in [("file-up", "Export this data", Dialog::ExportData), ("pencil", "Rename this data", Dialog::RenameData)] {
                if ui::row_icon(ui, icon, name).clicked() {
                    self.ask("open_dialog", json!({ "dialog": dialog }));
                }
            }
        });
        fact(ui, "Source", &set.source);
        match &set.holds {
            crate::project::Holds::Answers { rows, variables, groups } => {
                fact(ui, "Rows", &grouped(*rows));
                fact(ui, "Variables", &grouped(variables.len()));
                if !groups.is_empty() {
                    fact(ui, "Groups", &grouped(groups.len()));
                }
                let tab = self.tab();
                let missing: Option<usize> = tab.and_then(|t| variables.iter().map(|v| t.summary(v).map(|s| s.missing)).sum());
                if let Some(missing) = missing.filter(|_| tab.is_some_and(|t| t.summaries.which == Default::default())) {
                    fact(ui, "Missing", &format!("{} ({})", grouped(missing), percent(missing, rows * variables.len())));
                }
            }
            crate::project::Holds::Matrix { .. } => {
                if let Ok(matrix) = self.project_mut().and_then(|p| p.matrix(set.id)) {
                    fact(ui, "Holds", if matrix.kind == mimamsa_data::MatrixKind::Correlation { "Correlations" } else { "Covariances" });
                    fact(ui, "Variables", &grouped(matrix.names.len()));
                    fact(ui, "Cases", &grouped(matrix.cases as usize));
                    fact(ui, "Means", if matrix.means.is_some() { "Yes" } else { "No" });
                }
            }
        }
        if !set.notes.is_empty() {
            ui::section_title(ui, "From the import", None, |_| {});
            for note in &set.notes {
                ui::notice_small(ui, ui::Status::Info, note);
            }
        }
        ui.add_space(space::M);
        ui.add(egui::Label::new(ui::hint(if set.is_matrix() { "A matrix is used for models as it is." } else { "Select a variable to see and change its details." })).wrap());
    }

    fn about_group(&mut self, ui: &mut egui::Ui, set: &DataSet, group: &mimamsa_data::Group) {
        title(ui, "users", &group.name, |ui| {
            if ui::row_icon(ui, "trash-2", "Delete group").clicked() {
                self.ask("delete_groups", json!({ "data": set.name, "groups": [group.name] }));
            }
            if ui::row_icon(ui, "copy-plus", "Save as new data").clicked() {
                self.ask("save_rows_as_data", json!({ "data": set.name, "group": group.name }));
            }
            if ui::row_icon(ui, "funnel", "Show only these rows").clicked() {
                self.ask("filter_data", json!({ "data": set.name, "conditions": group.conditions }));
                self.ask("open_data", json!({ "data": set.name, "page": "answers" }));
            }
            if ui::row_icon(ui, "pencil", "Change group").clicked() {
                self.ask("open_dialog", json!({ "dialog": Dialog::ChangeGroup }));
            }
        });
        if let Some((_, data, rows)) = self.tab().and_then(|t| t.counts.get(&group.name)) {
            fact(ui, "Rows", &format!("{} ({})", grouped(*rows), percent(*rows, data.rows)));
        }
        ui::section_title(ui, "Rows for which", None, |_| {});
        for condition in &group.conditions {
            let variable = set.variables().iter().find(|v| v.variable.name == condition.variable).map(|v| &v.variable);
            ui.add(egui::Label::new(condition.in_words(variable)).wrap());
        }
    }

    fn about_groups(&mut self, ui: &mut egui::Ui, set: &DataSet, groups: &[mimamsa_data::Group]) {
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        title(ui, "users", &count(groups.len(), "group", "groups"), |ui| {
            if ui::row_icon(ui, "trash-2", "Delete groups").clicked() {
                self.ask("delete_groups", json!({ "data": set.name, "groups": names }));
            }
        });
        ui.add(egui::Label::new(ui::hint(names.join(", "))).wrap());
    }

    fn about_variable(&mut self, ui: &mut egui::Ui, set: &DataSet, kept: &Kept) {
        let v = &kept.variable;
        title(ui, scale_icon(v.scale), &v.name, |ui| self.tools(ui, set, std::slice::from_ref(&v.name)));
        field(ui, "Name", |ui| {
            let id = egui::Id::unique(("name of", set.id, &v.name));
            let new = ui::commit_field(ui, id, &v.name, |ui, text| ui.add(ui::TextEdit::singleline(text).name("Name of the variable").desired_width(f32::INFINITY)));
            if let Some(new) = new {
                self.change(set, &[&v.name], json!({ "name": new }));
            }
        });
        self.common(ui, set, &[v]);
        let which = self.tab().map(|t| t.summaries.which.clone()).unwrap_or_default();
        let of = if which == Default::default() { String::new() } else { format!(" of {}", which_text(self, set.id, &which)) };
        if ui::collapsible(ui, "answers of a variable", format!("Answers{of}"), None, |_| {}) {
            let summary = self.tab().and_then(|t| t.summary(kept)).cloned();
            let shape = self.shape(set.id, &v.name, &which);
            if let Some(shape) = &shape {
                chart(ui, shape, v);
            }
            if let Some(s) = summary {
                if let Some(value) = s.suspicious {
                    ui.add_space(space::S);
                    ui::notice_small(ui, ui::Status::Warning, &format!("{} looks like a mark for a missing answer.", short(value)));
                    if ui.button("Treat it as missing").clicked() {
                        let missing: Vec<Value> = v.missing.iter().cloned().chain([Value::Number(value)]).collect();
                        self.change(set, &[&v.name], json!({ "missing": missing }));
                    }
                }
                ui.add_space(space::S);
                let numbers = s.mean.is_some();
                let mut facts = vec![("Answers", grouped(s.answers)), ("Missing", grouped(s.missing)), ("Different", grouped(s.different))];
                if numbers {
                    facts.extend([
                        ("Mean", three(s.mean)),
                        ("Median", three(s.median)),
                        ("SD", three(s.deviation)),
                        ("Lowest", end(s.min)),
                        ("Highest", end(s.max)),
                        ("Skewness", bend(s.skewness)),
                        ("Kurtosis", bend(s.kurtosis)),
                        ("Normality p", chance(s.normality)),
                    ]);
                }
                figures(ui, &facts);
            } else if shape.is_none() {
                ui::loading_row(ui, "Counting the answers");
            }
        }
        if v.scale != Scale::Text || !v.labels.is_empty() {
            self.labels(ui, set, &[v]);
        }
        if !v.made.is_empty() {
            ui::section_title(ui, "How it was made", None, |_| {});
            ui.add(egui::Label::new(&v.made).wrap());
        }
    }

    fn about_several(&mut self, ui: &mut egui::Ui, set: &DataSet, some: &[&Kept]) {
        let names: Vec<String> = some.iter().map(|v| v.variable.name.clone()).collect();
        title(ui, "layers", &count(some.len(), "variable", "variables"), |ui| self.tools(ui, set, &names));
        ui.add(egui::Label::new(ui::hint(listed(&names))).wrap());
        ui.add_space(space::S);
        let variables: Vec<&Variable> = some.iter().map(|v| &v.variable).collect();
        self.common(ui, set, &variables);
        self.labels(ui, set, &variables);
    }

    /// What can be made out of these variables.
    fn tools(&mut self, ui: &mut egui::Ui, set: &DataSet, names: &[String]) {
        if ui::row_icon(ui, "trash-2", if names.len() == 1 { "Delete variable" } else { "Delete variables" }).clicked() {
            self.ask("delete_variables", json!({ "data": set.name, "variables": names }));
        }
        for action in [&COMBINE, &RECODE, &REVERSE] {
            if ui::row_icon(ui, action.icon, &format!("{} (selected)", action.title)).clicked() {
                self.ask("select_variables", json!({ "data": set.name, "variables": names }));
                self.press(action);
            }
        }
    }

    fn change(&mut self, set: &DataSet, names: &[&str], mut what: Json) {
        what["variables"] = json!(names);
        self.ask("change_variables", json!({ "data": set.name, "changes": [what] }));
    }

    /// What one or several variables have, to change it for all of them.
    fn common(&mut self, ui: &mut egui::Ui, set: &DataSet, some: &[&Variable]) {
        let names: Vec<&str> = some.iter().map(|v| v.name.as_str()).collect();
        let salt = (set.id, names[0], names.len());
        let one = |label: &'static str| egui::Id::unique((label, salt));
        if let [v] = some {
            field(ui, "Label", |ui| {
                let new = ui::commit_field(ui, one("label"), &v.label, |ui, text| {
                    let r = ui.add(ui::TextEdit::multiline(text).name("Label of the variable").hint_text("What it asks or measures").desired_rows(1).desired_width(f32::INFINITY));
                    // Long labels take several lines, but the Enter key ends them.
                    if text.contains('\n') {
                        *text = text.replace('\n', " ");
                        r.surrender_focus();
                    }
                    r
                });
                if let Some(new) = new {
                    self.change(set, &names, json!({ "label": new }));
                }
            });
        }
        field(ui, "Scale", |ui| {
            let now = same(some.iter().map(|v| v.scale));
            ui::select(one("scale"), "Scale").selected_text(now.map_or("Different", Scale::name)).width(ui.available_width()).show_ui(ui, |ui| {
                let text = some.iter().any(|v| v.scale == Scale::Text);
                for scale in Scale::ALL.into_iter().filter(|s| text || *s != Scale::Text) {
                    if ui.selectable_label(now == Some(scale), ui::icons::with(scale_icon(scale), scale.name())).clicked() && now != Some(scale) {
                        self.change(set, &names, json!({ "scale": scale }));
                    }
                }
            });
        });
        field(ui, "Missing", |ui| {
            let now = same(some.iter().map(|v| values_text(&v.missing, v.missing_range)));
            let shown = now.clone().unwrap_or_default();
            let hint = if now.is_none() { "Different" } else { "-99 or 97 to 99" };
            let new = ui::commit_field(ui, one("missing"), &shown, |ui, text| {
                let wrong = values(text).is_err().then(|| ui::error(ui));
                ui::flagged(ui, wrong, |ui| ui.add(ui::TextEdit::singleline(text).name("Values that stand for a missing answer").hint_text(hint).desired_width(f32::INFINITY)))
                    .on_hover_text("Values that stand for a missing answer")
            });
            match new.map(|text| values(&text)) {
                Some(Ok((missing, range))) => self.change(set, &names, json!({ "missing": missing, "missing_range": range })),
                Some(Err(problem)) => self.report(problem),
                None => {}
            }
        });
        if some.iter().any(|v| v.scale == Scale::Text) {
            return;
        }
        // Both ends stand on one line.
        ui.horizontal(|ui| {
            named(ui, "Range");
            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            for (label, key, end) in [("Lowest possible answer", "min", 0), ("Highest possible answer", "max", 1)] {
                let now = same(some.iter().map(|v| [v.min, v.max][end]));
                let shown = plain(now.flatten());
                let hint = if now.is_none() { "Different" } else { ["lowest", "highest"][end] };
                let new = ui::commit_field(ui, one(label), &shown, |ui, text| {
                    ui.add(ui::TextEdit::singleline(text).name(label).hint_text(hint).desired_width(width)).on_hover_text(format!("{label}. If this is empty, the {hint} answer given counts."))
                });
                match new {
                    Some(text) if text.is_empty() => self.change(set, &names, json!({ key: null })),
                    Some(text) => match number(&text) {
                        Some(value) => self.change(set, &names, json!({ key: value })),
                        None => self.report(format!("{label} has to be a number.")),
                    },
                    None => {}
                }
            }
        });
    }

    /// What the values of one or several variables stand for.
    fn labels(&mut self, ui: &mut egui::Ui, set: &DataSet, some: &[&Variable]) {
        let names: Vec<&str> = some.iter().map(|v| v.name.as_str()).collect();
        let Some(now) = same(some.iter().map(|v| &v.labels)) else {
            ui::section_title(ui, "What values stand for", None, |_| {});
            ui.label(ui::hint("This differs between these variables."));
            return;
        };
        if !ui::collapsible(ui, "value labels", "What values stand for", Some(now.len()).filter(|n| *n > 0), |_| {}) {
            return;
        }
        let mut new: Option<Vec<ValueLabel>> = None;
        let width = 56.0;
        for (i, label) in now.iter().enumerate() {
            let value = label.value.exact();
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(width, ui::ROW), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(width);
                    ui.add_space(space::M);
                    ui.add(egui::Label::new(value.as_str()).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::row_icon(ui, "x", &format!("Remove the label of {value}")).clicked() {
                        new = Some(now.iter().enumerate().filter(|(n, _)| *n != i).map(|(_, l)| l.clone()).collect());
                    }
                    let id = egui::Id::unique(("value label", set.id, names[0], &value));
                    let text = ui::commit_field(ui, id, &label.label, |ui, text| ui.add(ui::TextEdit::singleline(text).name(format!("What {value} stands for")).desired_width(f32::INFINITY)));
                    if let Some(text) = text {
                        let mut all = now.clone();
                        all[i].label = text;
                        new = Some(all.into_iter().filter(|l| !l.label.is_empty()).collect());
                    }
                });
            });
        }
        let id = egui::Id::unique(("new value label", set.id, names[0]));
        let (mut value, mut text): (String, String) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        ui.horizontal(|ui| {
            let first = ui.add(ui::TextEdit::singleline(&mut value).name("A value").hint_text("Value").desired_width(width));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ready = !value.trim().is_empty() && !text.trim().is_empty();
                let add = ui::row_icon_if(ui, ready, "plus", "Add this label").clicked();
                let second = ui.add(ui::TextEdit::singleline(&mut text).name("What it stands for").hint_text("Stands for").desired_width(f32::INFINITY));
                if ready && (add || second.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    let label = ValueLabel { value: Value::typed(&value), label: mimamsa_data::tidy(&text) };
                    new = Some(now.iter().filter(|l| l.value != label.value).cloned().chain([label.clone()]).collect());
                    (value, text) = Default::default();
                    first.request_focus();
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(id, (value, text)));
        if let Some(labels) = new {
            self.change(set, &names, json!({ "labels": labels }));
        }
    }
}

/// The value they all have, if it is the same.
pub(super) fn same<T: PartialEq>(mut all: impl Iterator<Item = T>) -> Option<T> {
    let first = all.next()?;
    all.all(|v| v == first).then_some(first)
}

fn named(ui: &mut egui::Ui, name: &str) {
    ui.allocate_ui_with_layout(egui::vec2(NAMES, ui::ROW), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(NAMES);
        ui.label(ui::field_label(name));
    });
}

/// A name with its field next to it.
pub(super) fn field(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        named(ui, name);
        add(ui);
    });
}

/// A name with its value next to it.
pub(super) fn fact(ui: &mut egui::Ui, name: &str, value: &str) {
    ui.horizontal_top(|ui| {
        ui.allocate_ui(egui::vec2(NAMES + space::M, 0.0), |ui| {
            ui.set_min_width(NAMES + space::M);
            ui.label(ui::field_label(name));
        });
        ui.vertical(|ui| ui.add(egui::Label::new(value).wrap()));
    });
}

/// Numbers in two columns, each with its name in front.
fn figures(ui: &mut egui::Ui, facts: &[(&str, String)]) {
    ui.scope(|ui| {
        let half = (ui.available_width() - space::L) / 2.0;
        let mono = |text: &str| egui::RichText::new(text).monospace();
        ui.spacing_mut().interact_size.y = ui::GRID_ROW - 4.0;
        for pair in facts.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::L;
                for (name, value) in pair {
                    ui.allocate_ui_with_layout(egui::vec2(half, ui::GRID_ROW - 4.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(half);
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(ui::field_label(*name));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.add(egui::Label::new(mono(if value.is_empty() { "–" } else { value })).truncate()));
                    });
                }
            });
        }
    });
}

/// A small picture of the answers to a variable.
fn chart(ui: &mut egui::Ui, shape: &Arc<Shape>, variable: &Variable) {
    match shape.as_ref() {
        Shape::Values(tally) => bars(ui, tally, variable),
        Shape::Steps(spread) => steps(ui, spread, variable),
    }
}

/// One bar for each answer, with its number at the end.
fn bars(ui: &mut egui::Ui, tally: &Tally, variable: &Variable) {
    let mut values: Vec<_> = tally.values.iter().collect();
    if values.len() > BARS {
        // The most frequent ones, but still in their order.
        let mut counts: Vec<usize> = values.iter().map(|v| v.count).collect();
        counts.sort_unstable_by(|a, b| b.cmp(a));
        let least = counts[BARS - 1];
        values.retain(|v| v.count >= least);
        values.truncate(BARS);
    }
    let all: usize = tally.values.iter().map(|v| v.count).sum();
    let most = values.iter().map(|v| v.count).max().unwrap_or(1);
    let small = egui::FontId::proportional(ui::size::SMALL);
    let (ink, weak) = (ui::color::ink_primary(ui), ui::color::ink_secondary(ui));
    let room = ui.available_width();
    let names = room * 0.42;
    let lines: Vec<_> = values.iter().map(|v| (value_name(variable, &v.value), grouped(v.count), v.count)).collect();
    let numbers = lines.iter().map(|l| ui.painter().layout_no_wrap(l.1.clone(), small.clone(), weak).size().x).fold(0.0, f32::max);
    let longest = (room - names - numbers - 2.0 * space::S).max(8.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (name, number, n) in lines {
            let (rect, r) = ui.allocate_exact_size(egui::vec2(room, 18.0), egui::Sense::hover());
            if r.hovered() {
                ui.painter().rect_filled(rect, ui::radius::S, ui::color::row_hover(ui));
            }
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), small.clone(), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(names - space::S);
            let text = ui.fonts_mut(|f| f.layout_job(job));
            ui.painter().galley(egui::pos2(rect.left() + 2.0, rect.center().y - text.size().y / 2.0), text, ink);
            let width = (n as f32 / most as f32 * longest).max(1.0);
            let bar = egui::Rect::from_min_size(egui::pos2(rect.left() + names, rect.center().y - 5.0), egui::vec2(width, 10.0));
            let corner = egui::CornerRadius { ne: 3, se: 3, nw: 0, sw: 0 };
            ui.painter().rect_filled(bar, corner, ui::color::chart(ui));
            ui.painter().text(egui::pos2(bar.right() + space::S, rect.center().y), egui::Align2::LEFT_CENTER, &number, small.clone(), weak);
            let words = format!("{name}: {} ({})", count(n, "answer", "answers"), percent(n, all));
            ui::names::name_text(&r, &words);
            r.on_hover_text(words);
        }
    });
    if tally.different > values.len() {
        ui.label(ui::hint(format!("and {} more", count(tally.different - values.len(), "answer", "answers"))));
    }
}

/// How the numbers are spread.
fn steps(ui: &mut egui::Ui, spread: &Spread, variable: &Variable) {
    const HIGH: f32 = 64.0;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HIGH), egui::Sense::hover());
    let n = spread.counts.len();
    let all: usize = spread.counts.iter().sum();
    let most = spread.counts.iter().copied().max().unwrap_or(1).max(1);
    let wide = rect.width() / n as f32;
    let gap = if wide > 5.0 { 2.0 } else { 1.0 };
    let edge = |i: usize| short(spread.from + spread.step * i as f64);
    let over = r.hover_pos().map(|p| (((p.x - rect.left()) / wide) as usize).min(n - 1));
    let color = ui::color::chart(ui);
    for (i, &some) in spread.counts.iter().enumerate() {
        let left = rect.left() + wide * i as f32;
        let high = if some == 0 { 0.0 } else { (some as f32 / most as f32 * (HIGH - 2.0)).max(1.0) };
        let bar = egui::Rect::from_min_max(egui::pos2(left + gap / 2.0, rect.bottom() - high), egui::pos2(left + wide - gap / 2.0, rect.bottom()));
        if over == Some(i) {
            ui.painter().rect_filled(egui::Rect::from_x_y_ranges(left..=left + wide, rect.y_range()), 0.0, ui::color::row_hover(ui));
        }
        ui.painter().rect_filled(bar, egui::CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, color);
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), ui.visuals().widgets.noninteractive.bg_stroke);
    ui.horizontal(|ui| {
        ui.label(ui::hint(edge(0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(ui::hint(edge(n))));
    });
    // Read as a sentence by AI and screen readers.
    let top = spread.counts.iter().enumerate().max_by_key(|(i, c)| (**c, std::cmp::Reverse(*i))).map_or(0, |(i, _)| i);
    ui::names::name_text(&r, &format!("{}: most answers are from {} to {}", variable.name, edge(top), edge(top + 1)));
    if let Some(i) = over {
        r.on_hover_text_at_pointer(format!("{} to {}: {} ({})", edge(i), edge(i + 1), count(spread.counts[i], "answer", "answers"), percent(spread.counts[i], all)));
    }
}
