//! The middle of the window: a tab for all that is open, and the pages of data.

use std::cell::RefCell;
use std::sync::Arc;

use mimamsa_data::{Data, Gaps, SortBy, Value, count, grouped};
use mimamsa_ui::{self as ui, Cell, Grid, GridColumn, Look, Picked, space};
use serde_json::{Value as Json, json};

use super::actions::{ADD_GROUP, ALL_ROWS, MAKE_GROUPS, PAGES};
use super::dialogs::{choose_rows, which_arguments};
use super::results::results_icon;
use super::{bend, chance, end, percent, three};
use crate::app::{App, Dialog, Front};
use crate::project::{DataSet, Document};
use crate::tabs::Page;

const TABS: f32 = 28.0;
/// The most cells that are copied at once.
const COPIED: usize = 2_000_000;

/// The data in front, held on to while its page is drawn.
struct Open {
    id: u64,
    document: Arc<Document>,
}

impl Open {
    fn set(&self) -> &DataSet {
        self.document.get(self.id).expect("tabs of data that is gone are closed")
    }

    fn name(&self) -> &str {
        &self.set().name
    }
}

pub(super) type Asked = RefCell<Vec<(&'static str, Json)>>;

impl App {
    pub(super) fn middle(&mut self, ui: &mut egui::Ui) {
        let Some((document, front)) = self.project.as_ref().map(|p| p.document.clone()).zip(self.front) else {
            return if self.project.is_some() { self.no_data(ui) } else { self.welcome(ui) };
        };
        self.tab_row(ui, &document);
        let id = match front {
            Front::Data(id) => id,
            Front::Model(id) => return self.model_page(ui, id),
            Front::Results(id) => return self.results_page(ui, id),
        };
        // A tab may have been closed just now.
        if document.get(id).is_none() {
            return;
        }
        let open = Open { id, document };
        if open.set().is_matrix() {
            return self.matrix_page(ui, &open);
        }
        let page = self.tab().map_or(Page::Variables, |t| t.page);
        self.page_bar(ui, &open, page);
        let data = match self.answers(id) {
            Ok(data) => data,
            Err(problem) => {
                ui.add_space(space::L);
                ui::notice(ui, ui::Status::Error, &problem);
                return;
            }
        };
        match page {
            Page::Variables => self.variables_page(ui, &open),
            Page::Answers => self.answers_page(ui, &open, &data),
            Page::Correlations => self.correlations_page(ui, &data),
            Page::Groups => self.groups_page(ui, &open, &data),
        }
    }

    fn tab_row(&mut self, ui: &mut egui::Ui, document: &Document) {
        let one = |tab: &Front| match tab {
            Front::Data(id) => document.get(*id).map(|d| (d.name.clone(), if d.is_matrix() { "grid-3x3" } else { "table-2" })),
            Front::Model(id) => document.model(*id).map(|m| (m.name.clone(), "waypoints")),
            Front::Results(id) => document.result(*id).map(|r| (r.name.clone(), results_icon(r))),
        };
        let tabs: Vec<(Front, String, &str)> = self.row.iter().filter_map(|t| one(t).map(|(name, icon)| (*t, name, icon))).collect();
        let front = self.front;
        let bar = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), TABS));
        ui.painter().rect_filled(bar, 0.0, ui::color::surface_window(ui));
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, line);
        ui.allocate_ui(bar.size(), |ui| {
            ui.set_min_size(bar.size());
            // What just came to the front comes into view.
            let seen = ui.scope_id().with("tab in front");
            let new = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(seen), front) != front);
            ui::Scroll::horizontal().without_bar().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (this, name, icon) in &tabs {
                        let on = front == Some(*this);
                        let (open, close, what) = match this {
                            Front::Data(_) => ("open_data", "close_data", "data"),
                            Front::Model(_) => ("open_model", "close_model", "model"),
                            Front::Results(_) => ("open_results", "close_results", "results"),
                        };
                        let (shown, closed) = tab(ui, icon, name, on);
                        if on && new {
                            shown.scroll_to_me(None);
                        }
                        if closed || shown.middle_clicked() {
                            self.ask(close, json!({ what: name }));
                        } else if shown.clicked() && !on {
                            self.ask(open, json!({ what: name }));
                        }
                    }
                });
            });
        });
    }

    /// The pages of the data, and what can be set on this one.
    fn page_bar(&mut self, ui: &mut egui::Ui, open: &Open, page: Page) {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(space::S as i8 + 2, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui::flow(ui, "page bar", |bar| {
                bar.piece(|ui| {
                    ui::segments(ui, "Page", |s| {
                        for (one, name) in PAGES {
                            if s.add(one == page, name).clicked() {
                                self.ask("open_data", json!({ "data": open.name(), "page": one }));
                            }
                        }
                    });
                });
                match page {
                    Page::Variables => bar.piece(|ui| self.which_rows(ui, open)),
                    Page::Answers => self.arranged(bar, open),
                    Page::Correlations => self.correlation_options(bar, open),
                    Page::Groups => {
                        for (action, icon) in [(&ADD_GROUP, "plus"), (&MAKE_GROUPS, MAKE_GROUPS.icon)] {
                            if bar.piece(|ui| ui.button(ui::icons::with(icon, &format!("{}…", action.title)))).clicked() {
                                self.press(action);
                            }
                        }
                    }
                }
            });
        });
    }

    /// Of which rows the statistics are.
    fn which_rows(&mut self, ui: &mut egui::Ui, open: &Open) {
        let Some(tab) = self.tab() else { return };
        let mut which = tab.summaries.which.clone();
        ui.label(ui::field_label("Rows"));
        if choose_rows(self, ui, "statistics", open.id, &mut which) {
            self.ask("describe_data", which_arguments(&which, json!({ "data": open.name(), "show": true })));
        }
    }

    /// How the rows are filtered and sorted.
    fn arranged(&mut self, bar: &mut ui::Flow, open: &Open) {
        let Some(tab) = self.tab() else { return };
        let (filter, sort) = (tab.filter.clone(), tab.sort.clone());
        for (i, condition) in filter.iter().enumerate() {
            let variable = open.set().variables().iter().find(|v| v.variable.name == condition.variable).map(|v| &v.variable);
            let words = condition.in_words(variable);
            if bar.piece(|ui| chip(ui, "funnel", &words, &format!("Only rows for which {words}. Press to undo that."))).clicked() {
                let mut left = filter.clone();
                left.remove(i);
                self.ask("filter_data", json!({ "data": open.name(), "conditions": left }));
            }
        }
        for (i, by) in sort.iter().enumerate() {
            let (arrow, order) = if by.descending { ("arrow-down", "highest first") } else { ("arrow-up", "lowest first") };
            if bar.piece(|ui| chip(ui, arrow, &by.variable, &format!("Sorted by {}, {order}. Press to undo that.", by.variable))).clicked() {
                let mut left = sort.clone();
                left.remove(i);
                self.ask("sort_data", json!({ "data": open.name(), "by": left }));
            }
        }
    }

    fn correlation_options(&mut self, bar: &mut ui::Flow, open: &Open) {
        let Some(tab) = self.tab() else { return };
        let mut asked = tab.asked.clone();
        let (cases, picked) = (tab.related.as_ref().map(|r| r.cases), self.picked_names());
        let mut changed = bar.piece(|ui| choose_rows(self, ui, "correlations", open.id, &mut asked.which));
        bar.piece(|ui| {
            ui::select("gaps", "Missing answers").selected_text(gaps_name(asked.gaps)).width(ui::width::INPUT_SM).truncate().show_ui(ui, |ui| {
                for gaps in Gaps::ALL {
                    changed |= ui.selectable_value(&mut asked.gaps, gaps, gaps_name(gaps)).clicked();
                }
            });
        });
        changed |= bar.piece(|ui| ui.checkbox(&mut asked.covariances, "Covariances").changed());
        if !asked.variables.is_empty() {
            if bar.piece(|ui| ui.button("All variables").clicked()) {
                (asked.variables, changed) = (Vec::new(), true);
            }
        } else if picked.len() > 1 && bar.piece(|ui| ui.button(format!("Only the {} selected", picked.len())).clicked()) {
            (asked.variables, changed) = (picked, true);
        }
        if let Some(cases) = cases {
            let least = if asked.gaps == Gaps::Pairwise { "at least " } else { "" };
            bar.piece(|ui| ui.label(ui::hint(format!("{least}{}", count(cases, "row", "rows")))));
        }
        if changed {
            let arguments = json!({ "data": open.name(), "variables": asked.variables, "missing": asked.gaps, "covariances": asked.covariances, "show": true });
            self.ask("correlations", which_arguments(&asked.which, arguments));
        }
    }

    /// One row for each variable, with its statistics.
    fn variables_page(&mut self, ui: &mut egui::Ui, open: &Open) {
        let column = |title: &str, width: f32, right: bool, about: &str| GridColumn { title: title.into(), width, right, about: about.into(), ..Default::default() };
        let columns = [
            column("Name", 120.0, false, ""),
            column("Label", 210.0, false, "What it asks or measures"),
            column("Scale", 80.0, false, ""),
            column("Answers", 64.0, true, "How many rows have an answer"),
            column("Missing", 60.0, true, "How many rows have none"),
            column("Mean", 64.0, true, ""),
            column("Median", 64.0, true, ""),
            column("Lowest", 60.0, true, ""),
            column("Highest", 60.0, true, ""),
            column("SD", 60.0, true, "Standard deviation, with n − 1"),
            column("Kurtosis", 64.0, true, "Excess kurtosis: 0 for a normal distribution"),
            column("Skewness", 68.0, true, "0 if both sides are alike"),
            column("Normality p", 80.0, true, "Cramér-von Mises test. Below 0.05, the answers aren't normally distributed."),
        ];
        let kept = open.set().variables();
        let warning = ui::warning(ui);
        let Some(tab) = self.tab_mut() else { return };
        let (mut list, mut picked) = (std::mem::take(&mut tab.list), std::mem::take(&mut tab.picked));
        let tab: &crate::tabs::Tab = tab;
        let before = picked.clone();
        let asked = Asked::default();
        let shown = Grid::new("Variables", kept.len(), &columns)
            .frozen(1)
            .picks(&mut picked)
            .cell_menu(|ui, (row, _)| {
                let Some(variable) = kept.get(row).map(|v| &v.variable) else { return };
                if ui.button(ui::icons::with("table-2", "Show its answers")).clicked() {
                    asked.borrow_mut().push(("open_data", json!({ "data": open.name(), "page": "answers" })));
                    asked.borrow_mut().push(("select_variables", json!({ "data": open.name(), "variables": [variable.name] })));
                }
                ui.separator();
                offered(ui, &asked, open.name(), kept, row, &before);
            })
            .show(ui, &mut list, |row, column, cell: &mut Cell| {
                let v = &kept[row].variable;
                match column {
                    0 => return cell.set(&v.name, Look::Strong),
                    1 => return cell.set(&v.label, Look::Plain),
                    2 => return cell.set(v.scale.name(), Look::Weak),
                    _ => {}
                }
                let Some(s) = tab.summary(&kept[row]) else { return cell.set(if column == 3 { "…" } else { "" }, Look::Weak) };
                let text = match column {
                    3 => grouped(s.answers),
                    4 if s.missing == 0 => return cell.set("0", Look::Weak),
                    4 => grouped(s.missing),
                    5 => three(s.mean),
                    6 => three(s.median),
                    7 => end(s.min),
                    8 => end(s.max),
                    9 => three(s.deviation),
                    10 => bend(s.kurtosis),
                    11 => bend(s.skewness),
                    _ => chance(s.normality),
                };
                cell.set(&text, Look::Number);
                // Looks like a mark for a missing answer.
                if s.suspicious.is_some() && (column == 7 && s.suspicious == s.min || column == 8 && s.suspicious == s.max) {
                    cell.ink = Some(warning);
                }
            });
        if let Some(tab) = self.tab_mut() {
            (tab.list, tab.picked) = (list, picked);
            if shown.moved.is_some() {
                tab.cells.select_none();
            }
        }
        if let Some((row, _)) = shown.double_clicked {
            self.ask("open_data", json!({ "data": open.name(), "page": "answers" }));
            self.ask("select_variables", json!({ "data": open.name(), "variables": [kept[row].variable.name] }));
            if let Some(tab) = self.tab_mut() {
                tab.cells.reveal(None, Some(row + 1));
            }
        }
        if shown.copy.is_some() {
            let names: Vec<String> = self.picked_names();
            ui.ctx().copy_text(names.join("\n"));
        }
        self.ask_all(asked);
    }

    /// The answers themselves.
    fn answers_page(&mut self, ui: &mut egui::Ui, open: &Open, data: &Arc<Data>) {
        let Some(tab) = self.tab_mut() else { return };
        if tab.rows.is_empty() && data.rows > 0 && !tab.is_arranging() {
            ui.add_space(space::XL);
            ui.vertical_centered(|ui| {
                ui.label("No rows match the filter.");
                ui.add_space(space::S);
                if ui.button("Show all rows").clicked() {
                    self.press(&ALL_ROWS);
                }
            });
            return;
        }
        let (rows, labels, sort) = (tab.rows.clone(), tab.labels, tab.sort.clone());
        let digits = grouped(data.rows).len() as f32;
        let mut columns = vec![GridColumn { title: "Row".into(), width: 20.0 + digits * 7.5, right: true, ..Default::default() }];
        columns.extend(data.variables.iter().enumerate().map(|(v, variable)| {
            let sorted = sort.iter().find(|s| s.variable == variable.name).map(|s| s.descending);
            let next = match sorted {
                None => "lowest first",
                Some(false) => "highest first",
                Some(true) => "not any more",
            };
            let text = data.columns[v].is_text();
            let width = if text || labels && !variable.labels.is_empty() { 120.0 } else { 72.0 };
            GridColumn { title: variable.name.clone(), width, right: !text, sorted, press: format!("Sort by {}: {next}", variable.name), about: variable.label.clone() }
        }));
        let mut cells = std::mem::take(&mut tab.cells);
        let asked = Asked::default();
        let answers: RefCell<Vec<Option<mimamsa_data::Answers>>> = RefCell::new((0..data.variables.len()).map(|_| None).collect());
        let shown = Grid::new("Answers", rows.len(), &columns)
            .numbered()
            .title_menu(|ui, column| {
                let Some(v) = column.checked_sub(1) else { return };
                let name = &data.variables[v].name;
                for (icon, text, down) in [("arrow-up", "Lowest first", false), ("arrow-down", "Highest first", true)] {
                    if ui.button(ui::icons::with(icon, text)).clicked() {
                        asked.borrow_mut().push(("sort_data", json!({ "data": open.name(), "by": [{ "variable": name, "descending": down }] })));
                    }
                }
                ui.separator();
                offered(ui, &asked, open.name(), open.set().variables(), v, &Picked::default());
            })
            .cell_menu(|ui, (row, column)| {
                let Some(v) = column.checked_sub(1) else { return };
                if row >= rows.len() {
                    return;
                }
                let variable = &data.variables[v];
                let of = data.answers(v);
                match of.value(rows.at(row)) {
                    Some(value) => {
                        let text = super::fields::value_name(variable, &value);
                        if ui.button(ui::icons::with("copy", "Copy")).clicked() {
                            ui.ctx().copy_text(value.exact());
                        }
                        if ui.button(ui::icons::with("funnel", &format!("Only rows with {text}"))).clicked() {
                            asked.borrow_mut().push(("filter_data", json!({ "data": open.name(), "conditions": [{ "variable": variable.name, "test": "is", "values": [value] }] })));
                        }
                        if ui.button(ui::icons::with("circle-x", &format!("{} means a missing answer", value.exact()))).clicked() {
                            let missing: Vec<&Value> = variable.missing.iter().chain([&value]).collect();
                            asked.borrow_mut().push(("change_variables", json!({ "data": open.name(), "changes": [{ "variables": [variable.name], "missing": missing }] })));
                        }
                    }
                    None => {
                        if ui.button(ui::icons::with("funnel", "Only rows without an answer here")).clicked() {
                            asked.borrow_mut().push(("filter_data", json!({ "data": open.name(), "conditions": [{ "variable": variable.name, "test": "is_missing" }] })));
                        }
                        if ui.button(ui::icons::with("funnel", "Only rows with an answer here")).clicked() {
                            asked.borrow_mut().push(("filter_data", json!({ "data": open.name(), "conditions": [{ "variable": variable.name, "test": "is_not_missing" }] })));
                        }
                    }
                }
            })
            .show(ui, &mut cells, |row, column, cell: &mut Cell| {
                if row >= rows.len() {
                    return;
                }
                let at = rows.at(row);
                let Some(v) = column.checked_sub(1) else { return cell.set(&grouped(at + 1), Look::Weak) };
                let mut answers = answers.borrow_mut();
                let of = answers[v].get_or_insert_with(|| data.answers(v));
                match of.value(at) {
                    Some(value) => {
                        let variable = &data.variables[v];
                        match variable.label_of(&value).filter(|_| labels) {
                            Some(label) => cell.set(label, Look::Plain),
                            None => cell.set(&value.to_string(), if matches!(value, Value::Text(_)) { Look::Plain } else { Look::Number }),
                        }
                    }
                    // What stands for a missing answer is still there.
                    None => {
                        let raw = of.column;
                        let text = raw.text(at).map(String::from).or_else(|| Some(raw.number(at)).filter(|n| !n.is_nan()).map(mimamsa_data::short));
                        cell.set(&text.unwrap_or_default(), Look::Weak);
                    }
                }
            });
        drop(answers);
        if let Some(tab) = self.tab_mut() {
            tab.cells = cells;
        }
        if let Some((column, keys)) = shown.title
            && let Some(variable) = column.checked_sub(1).and_then(|v| data.variables.get(v))
        {
            self.ask("sort_data", json!({ "data": open.name(), "by": sorted_by(sort, &variable.name, keys.shift) }));
        }
        if let Some((high, wide)) = shown.copy {
            let wide = wide.start().max(&1) - 1..(*wide.end()).min(data.variables.len());
            let high = *high.start()..(*high.end() + 1).min(rows.len());
            if high.len() * wide.len() > COPIED {
                self.report(format!("This is too much to copy. Copy at most {} cells, or export them.", grouped(COPIED)));
            } else {
                ui.ctx().copy_text(copied(data, &rows, high, wide, labels));
            }
        }
        self.ask_all(asked);
    }

    fn correlations_page(&mut self, ui: &mut egui::Ui, data: &Arc<Data>) {
        let Some(tab) = self.tab_mut() else { return };
        let Some(related) = tab.related.clone() else {
            ui.add_space(space::XL);
            ui.vertical_centered(|ui| if data.variables.len() < 2 { ui.label("Comparing takes at least two variables.") } else { ui.label("Comparing the variables…") });
            return;
        };
        let mut state = std::mem::take(&mut tab.relations);
        let tinted = !related.asked.covariances;
        let shown = table_of(ui, if tinted { "Correlations" } else { "Covariances" }, &related.names, &related.values, tinted, &mut state);
        if let Some(tab) = self.tab_mut() {
            tab.relations = state;
        }
        if let Some((high, wide)) = shown {
            ui.ctx().copy_text(matrix_text(&related.names, &related.values, high, wide));
        }
    }

    fn matrix_page(&mut self, ui: &mut egui::Ui, open: &Open) {
        let matrix = self.project_mut().and_then(|p| p.matrix(open.id));
        let matrix = match matrix {
            Ok(matrix) => matrix,
            Err(problem) => {
                ui.add_space(space::L);
                ui::notice(ui, ui::Status::Error, &problem);
                return;
            }
        };
        let Some(tab) = self.tab_mut() else { return };
        let mut state = std::mem::take(&mut tab.matrix);
        let tinted = matrix.kind == mimamsa_data::MatrixKind::Correlation;
        let shown = table_of(ui, if tinted { "Correlations" } else { "Covariances" }, &matrix.names, &matrix.values, tinted, &mut state);
        if let Some(tab) = self.tab_mut() {
            tab.matrix = state;
        }
        if let Some((high, wide)) = shown {
            ui.ctx().copy_text(matrix_text(&matrix.names, &matrix.values, high, wide));
        }
    }

    fn groups_page(&mut self, ui: &mut egui::Ui, open: &Open, data: &Arc<Data>) {
        let groups = open.set().groups();
        if groups.is_empty() {
            ui.add_space(space::XL);
            ui.vertical_centered(|ui| {
                ui.label("There are no groups yet.");
                ui.label(ui::hint("Groups are rows with something in common, such as new customers. Results can be compared between them."));
            });
            return;
        }
        let column = |title: &str, width: f32, right: bool| GridColumn { title: title.into(), width, right, ..Default::default() };
        let columns = [column("Name", 200.0, false), column("Rows for which", 380.0, false), column("Rows", 80.0, true), column("Share", 64.0, true)];
        let variable = |name: &str| open.set().variables().iter().find(|v| v.variable.name == name).map(|v| &v.variable);
        let Some(tab) = self.tab_mut() else { return };
        let (mut state, mut picked) = (std::mem::take(&mut tab.groups), std::mem::take(&mut tab.group));
        let counts = &tab.counts;
        let asked = Asked::default();
        let (menu, change) = (RefCell::new(None), RefCell::new(false));
        let shown = Grid::new("Groups", groups.len(), &columns)
            .frozen(1)
            .picks(&mut picked)
            .cell_menu(|ui, (row, _)| {
                let Some(group) = groups.get(row) else { return };
                *menu.borrow_mut() = Some(row);
                if offered_of_group(ui, &asked, open.name(), group) {
                    *change.borrow_mut() = true;
                }
            })
            .show(ui, &mut state, |row, column, cell: &mut Cell| {
                let group = &groups[row];
                let rows = counts.get(&group.name).map(|(_, _, n)| *n);
                match column {
                    0 => cell.set(&group.name, Look::Strong),
                    1 => cell.set(&group.conditions.iter().map(|c| c.in_words(variable(&c.variable))).collect::<Vec<_>>().join(" and "), Look::Plain),
                    2 => cell.set(&rows.map_or_else(|| "…".into(), grouped), Look::Number),
                    _ => cell.set(&rows.map_or_else(String::new, |n| percent(n, data.rows)), Look::Number),
                }
            });
        let (menu, change) = (menu.into_inner(), change.into_inner());
        if let Some(tab) = self.tab_mut() {
            (tab.groups, tab.group) = (state, picked);
            if let Some(row) = menu {
                tab.group = Picked::one(row);
            }
        }
        if change || shown.double_clicked.is_some() {
            self.ask("open_dialog", json!({ "dialog": Dialog::ChangeGroup }));
        }
        if shown.copy.is_some() {
            let names: Vec<&str> = self.tab().into_iter().flat_map(|t| t.group.rows()).filter_map(|g| groups.get(g)).map(|g| g.name.as_str()).collect();
            ui.ctx().copy_text(names.join("\n"));
        }
        self.ask_all(asked);
    }

    pub(super) fn ask_all(&mut self, asked: Asked) {
        for (name, arguments) in asked.into_inner() {
            self.ask(name, arguments);
        }
    }
}

/// What the menu of a group offers. Says whether it is to be changed.
pub(super) fn offered_of_group(ui: &mut egui::Ui, asked: &Asked, data: &str, group: &mimamsa_data::Group) -> bool {
    let change = ui.button(ui::icons::with("pencil", "Change…")).clicked();
    if ui.button(ui::icons::with("funnel", "Show only these rows")).clicked() {
        asked.borrow_mut().push(("filter_data", json!({ "data": data, "conditions": group.conditions })));
        asked.borrow_mut().push(("open_data", json!({ "data": data, "page": "answers" })));
    }
    if ui.button(ui::icons::with("copy-plus", "Save as new data")).clicked() {
        asked.borrow_mut().push(("save_rows_as_data", json!({ "data": data, "group": group.name })));
    }
    ui.separator();
    if ui.button(ui::icons::with("trash-2", "Delete")).clicked() {
        asked.borrow_mut().push(("delete_groups", json!({ "data": data, "groups": [group.name] })));
    }
    change
}

/// What a table's menu offers for a variable, and for those selected with it.
/// The menus of a table are drawn while the table is, so what is pressed there
/// is only noted down.
fn offered(ui: &mut egui::Ui, asked: &Asked, data: &str, kept: &[crate::project::Kept], at: usize, picked: &Picked) {
    let rows: Vec<usize> = if picked.has(at) { picked.rows().collect() } else { vec![at] };
    let names: Vec<&str> = rows.into_iter().filter_map(|v| kept.get(v)).map(|v| v.variable.name.as_str()).collect();
    for (icon, text, dialog) in [
        ("flip-vertical-2", "Reverse…", Dialog::ReverseVariables),
        ("replace", "Recode…", Dialog::RecodeVariables),
        ("sigma", "Combine…", Dialog::CombineVariables),
        ("binary", "Make dummy variables…", Dialog::MakeDummies),
    ] {
        if ui.button(ui::icons::with(icon, text)).clicked() {
            // The dialog starts with what is selected.
            asked.borrow_mut().push(("select_variables", json!({ "data": data, "variables": names })));
            asked.borrow_mut().push(("open_dialog", json!({ "dialog": dialog })));
        }
    }
    ui.separator();
    let text = if names.len() == 1 { "Delete".into() } else { format!("Delete {}", count(names.len(), "variable", "variables")) };
    if ui.button(ui::icons::with("trash-2", &text)).clicked() {
        asked.borrow_mut().push(("delete_variables", json!({ "data": data, "variables": names })));
    }
}

/// How rows are sorted after a press on a title: lowest first, then highest
/// first, then not any more. With Shift, the other variables keep counting.
fn sorted_by(mut sort: Vec<SortBy>, variable: &str, add: bool) -> Vec<SortBy> {
    let before = sort.iter().position(|s| s.variable == variable);
    let next = match before.map(|at| sort[at].descending) {
        None => Some(false),
        Some(false) => Some(true),
        Some(true) => None,
    };
    let new = next.map(|descending| SortBy { variable: variable.into(), descending });
    if !add {
        return new.into_iter().collect();
    }
    match (before, new) {
        (Some(at), Some(new)) => sort[at] = new,
        (Some(at), None) => drop(sort.remove(at)),
        (None, new) => sort.extend(new),
    }
    sort
}

pub(super) fn gaps_name(gaps: Gaps) -> &'static str {
    match gaps {
        Gaps::Pairwise => "Pairwise deletion",
        Gaps::Casewise => "Casewise deletion",
        Gaps::Mean => "Mean replacement",
    }
}

/// Cells as other programs paste them: tabs between them, a line for each row.
fn copied(data: &Data, rows: &mimamsa_data::Rows, high: std::ops::Range<usize>, wide: std::ops::Range<usize>, labels: bool) -> String {
    let answers: Vec<_> = wide.clone().map(|v| data.answers(v)).collect();
    let mut text = String::new();
    let one = high.len() * wide.len() == 1;
    // The names help when more than a piece is copied.
    if high.len() > 1 && high.len() == rows.len() {
        text += &data.variables[wide.clone()].iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join("\t");
        text.push('\n');
    }
    for place in high {
        for (i, (v, of)) in wide.clone().zip(&answers).enumerate() {
            if i > 0 {
                text.push('\t');
            }
            if let Some(value) = of.value(rows.at(place)) {
                let label = data.variables[v].label_of(&value).filter(|_| labels);
                text += &label.map_or_else(|| value.exact(), String::from).replace(['\t', '\n', '\r'], " ");
            }
        }
        if !one {
            text.push('\n');
        }
    }
    text
}

/// A square table of numbers. Gives back what is to be copied.
fn table_of(ui: &mut egui::Ui, name: &str, names: &[String], values: &[Vec<f64>], tinted: bool, state: &mut ui::GridState) -> Option<ui::Cells> {
    let first = GridColumn { title: "Variable".into(), width: 120.0, ..Default::default() };
    let columns: Vec<GridColumn> = [first].into_iter().chain(names.iter().map(|n| GridColumn { title: n.clone(), width: 64.0, right: true, ..Default::default() })).collect();
    let tints: Vec<egui::Color32> = (-20..=20).map(|t| ui::color::signed(ui, t as f32 / 20.0)).collect();
    Grid::new(name, names.len(), &columns)
        .frozen(1)
        .show(ui, state, |row, column, cell: &mut Cell| {
            let Some(c) = column.checked_sub(1) else { return cell.set(&names[row], Look::Strong) };
            let value = values[row][c];
            if value.is_nan() {
                return cell.set("–", Look::Weak);
            }
            cell.set(&three(Some(value)), if row == c { Look::Weak } else { Look::Number });
            if tinted && row != c {
                cell.fill = Some(tints[((value.clamp(-1.0, 1.0) * 20.0).round() + 20.0) as usize]);
            }
        })
        .copy
}

fn matrix_text(names: &[String], values: &[Vec<f64>], high: std::ops::RangeInclusive<usize>, wide: std::ops::RangeInclusive<usize>) -> String {
    let number = |v: f64| if v.is_nan() { String::new() } else { mimamsa_data::exact(v) };
    let lines = high.filter(|r| *r < names.len()).map(|r| wide.clone().map(|c| if c == 0 { names[r].clone() } else { number(values[r][c - 1]) }).collect::<Vec<_>>().join("\t"));
    lines.collect::<Vec<_>>().join("\n")
}

/// A tab, and whether its cross was pressed.
fn tab(ui: &mut egui::Ui, icon: &str, name: &str, on: bool) -> (egui::Response, bool) {
    let font = egui::FontId::proportional(ui::size::LABEL);
    let ink = if on { ui::color::ink_primary(ui) } else { ui::color::ink_secondary(ui) };
    let mut job = egui::text::LayoutJob::simple_singleline(ui::icons::with(icon, name), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(200.0);
    let text = ui.fonts_mut(|f| f.layout_job(job));
    let width = text.size().x + space::M + space::S + ui::ROW;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(width, TABS), egui::Sense::click());
    ui::names::name_choice(&r, on, name);
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    if on {
        ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
        ui.painter().hline(rect.x_range(), rect.top() + 1.0, egui::Stroke::new(2.0, ui::color::accent_indicator(ui)));
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 0.0, ui::color::row_hover(ui));
    }
    ui.painter().vline(rect.right() - 0.5, rect.y_range(), line);
    let at = egui::pos2(rect.left() + space::M, rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, ink);
    let cross = egui::Rect::from_center_size(egui::pos2(rect.right() - ui::ROW / 2.0, rect.center().y), egui::Vec2::splat(18.0));
    let close = ui.interact(cross, r.id.with("close"), egui::Sense::click());
    let close = ui::names::named(close, &format!("Close {name}"));
    if on || r.hovered() || close.hovered() || close.has_focus() {
        if close.hovered() {
            ui.painter().rect_filled(cross, ui::radius::S, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        ui.painter().text(cross.center(), egui::Align2::CENTER_CENTER, ui::icons::icon("x"), egui::FontId::proportional(ui::size::SMALL), ink);
    }
    let closed = close.clicked();
    (r, closed)
}

/// Something that holds now, and goes away when it is pressed.
fn chip(ui: &mut egui::Ui, icon: &str, text: &str, tip: &str) -> egui::Response {
    let shown = format!("{} {}  {}", ui::icons::icon(icon), ui::ellipsize(text, 40), ui::icons::icon("x"));
    let button = egui::Button::new(egui::RichText::new(shown).size(ui::size::SMALL)).corner_radius(ui::radius::PILL);
    let r = ui.add(button);
    ui::names::name(&r, tip);
    r.on_hover_text(tip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_sort_up_then_down_then_not_at_all() {
        let by = |v: &str, descending| SortBy { variable: v.into(), descending };
        let one = sorted_by(vec![by("b", true)], "a", false);
        assert_eq!(one, [by("a", false)]);
        let one = sorted_by(one, "a", false);
        assert_eq!(one, [by("a", true)]);
        assert_eq!(sorted_by(one.clone(), "a", false), []);
        let two = sorted_by(one, "b", true);
        assert_eq!(two, [by("a", true), by("b", false)]);
        let two = sorted_by(two, "b", true);
        assert_eq!(two, [by("a", true), by("b", true)]);
        assert_eq!(sorted_by(two, "a", true), [by("b", true)]);
    }

    #[test]
    fn matrices_are_copied_as_tables() {
        let (names, values) = (["a".to_string(), "b".to_string()], [vec![1.0, 0.25], vec![0.25, f64::NAN]]);
        assert_eq!(matrix_text(&names, &values, 0..=1, 0..=2), "a\t1\t0.25\nb\t0.25\t");
        assert_eq!(matrix_text(&names, &values, 1..=1, 1..=1), "0.25");
    }
}
