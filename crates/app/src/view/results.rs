//! Results: the list of them on the left, their tables, charts and the model
//! with its numbers in the middle, and what there is to know about them on the right.

use std::cell::RefCell;
use std::sync::Arc;

use egui::{Sense, vec2};
use mimamsa_data::SortBy;
use mimamsa_model::Point;
use mimamsa_report::{Arrangement, Cell, Chart, Limit, Mark, Part, Report, Section, Sorted, Table, Test, Tint};
use mimamsa_ui::{self as ui, Cells, GRID_ROW, Grid, GridColumn, GridState, IconRow, Look, Status, space};
use serde_json::{Value as Json, json};

use super::actions::{
    ADD_SCORES, ADD_SEGMENTS, ARRANGE_TABLE, Action, BOOTSTRAP, COMPARE_RESULTS, ESTIMATE, EXPORT_RESULTS, MAKE_MODEL, MULTIGROUP, NEW_MODEL, PREDICT, RENAME_RESULTS, action_for, made_by,
};
use super::canvas::{dots, paint, zoom_bar};
use super::details::fact;
use super::moves::View;
use super::pages::{chip, sorted_by};
use super::sidebar::heading;
use super::title;
use crate::analysis::Analysis;
use crate::app::App;
use crate::board::ZOOM;
use crate::project::{Calculation, Document, ResultSet};
use crate::results::{CHARTS, DECIMALS, MODEL};
use crate::when;

/// A chart isn't drawn wider than this, and two stand side by side where both have this much room.
const WIDEST: f32 = 760.0;
const NARROWEST: f32 = 330.0;
/// How wide the columns of a table are at first.
const NUMBERS: f32 = 88.0;
/// How wide a digit is in them, or a little more.
const DIGIT: f32 = 7.6;
const NAMES: std::ops::RangeInclusive<f32> = 110.0..=320.0;

enum Line {
    Heading {
        id: String,
        title: String,
        count: usize,
    },
    Results(usize),
    /// One of several groups, or all of them side by side.
    Group(Option<usize>),
    /// A section of the results in front, or the model.
    Section(Option<usize>),
}

pub(super) fn results_icon(set: &ResultSet) -> &'static str {
    match &set.how {
        how if how.analysis.is_some() || how.procedure.is_some() || !how.compared.is_empty() => made_by(how).icon,
        how if how.bootstrap.is_some() => BOOTSTRAP.icon,
        _ => "chart-column",
    }
}

/// What people usually do after such a calculation.
fn next(how: &Calculation) -> Vec<&'static Action> {
    if !how.compared.is_empty() {
        return Vec::new();
    }
    if let Some(procedure) = &how.procedure {
        let others = procedure.offer().map(|o| o.next).unwrap_or_default().iter().filter_map(|name| action_for(name));
        return others.chain(procedure.regression().map(|_| &MAKE_MODEL)).collect();
    }
    match &how.analysis {
        Some(Analysis::Fimix(_) | Analysis::Pos(_)) => vec![&ADD_SEGMENTS],
        Some(Analysis::Permutation { .. } | Analysis::Invariance { .. }) => vec![&MULTIGROUP],
        Some(_) => Vec::new(),
        None if how.cbsem.is_some() && how.bootstrap.is_none() => vec![&BOOTSTRAP],
        None if how.cbsem.is_some() => Vec::new(),
        None if how.bootstrap.is_none() => vec![&BOOTSTRAP, &PREDICT],
        None => vec![&PREDICT],
    }
}

impl App {
    /// The left sidebar: what was calculated, and the parts of what is in front.
    pub(super) fn results_list(&mut self, ui: &mut egui::Ui) {
        let Some(project) = &self.project else {
            title(ui, "", "Results", |_| {});
            ui.add_space(space::S);
            ui.label(ui::hint("Open a project, or import a file to start one."));
            return;
        };
        let (name, document) = (project.name(), project.document.clone());
        title(ui, "", &name, |ui| {
            for action in [&BOOTSTRAP, &ESTIMATE] {
                let lacks = self.lacks(action);
                if ui::row_icon_if(ui, lacks.is_none(), action.icon, action.title).clicked() {
                    self.press(action);
                }
            }
        });
        if document.results.is_empty() {
            ui.add_space(space::S);
            ui.add(egui::Label::new(ui::hint("Results say how strong the effects in a model are, and how well its constructs are measured.")).wrap());
            ui.add_space(space::S);
            if document.models.is_empty() {
                self.large(ui, &NEW_MODEL);
            } else {
                self.large(ui, &ESTIMATE);
                self.large(ui, &BOOTSTRAP);
            }
            return;
        }
        let open = self.binder().map(|b| (b.result, b.section));
        let whole = open.and_then(|(id, _)| self.report_of(id).ok());
        let report = open.and_then(|(id, _)| self.shown_report(id).ok());
        let group = self.binder().and_then(|b| b.group);
        // Side by side are either groups or other results.
        let comparison = open.and_then(|(id, _)| self.result(id).ok()).is_some_and(|r| !r.how.compared.is_empty());
        let mut lines = vec![Line::Heading { id: "list-results".into(), title: "Calculated".into(), count: document.results.len() }];
        if ui::is_open("list-results", true) {
            // The newest first.
            lines.extend((0..document.results.len()).rev().map(Line::Results));
        }
        if let Some(whole) = whole.as_ref().filter(|w| !w.groups.is_empty()) {
            lines.push(Line::Heading { id: "list-shown-groups".into(), title: if comparison { "Compared" } else { "Groups" }.into(), count: whole.groups.len() });
            if ui::is_open("list-shown-groups", true) {
                lines.extend(std::iter::once(None).chain((0..whole.groups.len()).map(Some)).map(Line::Group));
            }
        }
        if let Some(report) = &report {
            if report.has_picture() {
                lines.push(Line::Section(None));
            }
            let mut at = 0;
            for group in report.sections.chunk_by(|a, b| a.group == b.group) {
                let id = format!("list-results-{}", group[0].group);
                let open = ui::is_open(&id, true);
                lines.push(Line::Heading { id, title: group[0].group.clone(), count: group.len() });
                if open {
                    lines.extend((at..at + group.len()).map(|s| Line::Section(Some(s))));
                }
                at += group.len();
            }
        }
        let shown = open.and_then(|(_, section)| section).or(report.as_ref().filter(|r| !r.has_picture()).map(|_| 0));
        ui::Scroll::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui::virtual_rows(ui, GRID_ROW, lines.len(), |ui, i| match &lines[i] {
                Line::Heading { id, title, count } => heading(ui, id, title, *count),
                Line::Results(at) => self.results_row(ui, &document, &document.results[*at]),
                Line::Group(at) => {
                    let name = at.and_then(|g| whole.as_ref()?.groups.get(g)).map(|g| g.name.as_str());
                    let (icon, text) = name.map_or(("columns-2", "Side by side"), |name| (if comparison { "chart-column" } else { "users-round" }, name));
                    if ui::icon_row(ui, IconRow { icon, text, selected: *at == group, depth: 1, ..Default::default() }).clicked() {
                        self.ask("open_results", json!({ "group": name }));
                    }
                }
                Line::Section(at) => {
                    let section = at.and_then(|s| report.as_ref()?.sections.get(s));
                    let (icon, text) = section.map_or(("waypoints", "Model with its numbers"), |s| (if s.tables.is_empty() { "chart-column" } else { "table-2" }, &s.title));
                    if ui::icon_row(ui, IconRow { icon, text, selected: *at == shown, depth: usize::from(at.is_some()), ..Default::default() }).clicked() {
                        self.ask("open_results", json!({ "section": section.map_or(MODEL, |s| &s.title) }));
                    }
                }
            });
        });
    }

    fn results_row(&mut self, ui: &mut egui::Ui, document: &Document, set: &ResultSet) {
        let open = self.binder().is_some_and(|b| b.result == set.id);
        let row = ui::icon_row(ui, IconRow { icon: results_icon(set), text: &set.name, note: &when::ago(set.when()), selected: open, ..Default::default() });
        // What these results can be compared with.
        let front = self.binder().and_then(|b| document.result(b.result)).filter(|r| r.id != set.id && r.how.compared.is_empty() && set.how.compared.is_empty());
        let of = document.model(set.model).map_or_else(|| set.method.clone(), |m| format!("{} of {}", set.method, m.name));
        let row = row.on_hover_text(of);
        if row.clicked() && !open {
            self.ask("open_results", json!({ "results": set.name }));
        }
        row.context_menu(|ui| {
            if !open && ui.button(ui::icons::with("folder-open", "Open")).clicked() {
                self.ask("open_results", json!({ "results": set.name }));
            }
            if open {
                self.menu(ui, &[&RENAME_RESULTS, &EXPORT_RESULTS, &COMPARE_RESULTS, &ADD_SCORES]);
            }
            if let Some(front) = front
                && ui.button(ui::icons::with(COMPARE_RESULTS.icon, &format!("Compare with {}", front.name))).clicked()
            {
                self.ask("compare_results", json!({ "results": [front.name, set.name] }));
            }
            if ui.button(ui::icons::with("trash-2", "Delete")).clicked() {
                self.ask("delete_results", json!({ "results": [set.name] }));
            }
        });
    }

    /// The middle while results are in front.
    pub(super) fn results_page(&mut self, ui: &mut egui::Ui, id: u64) {
        let report = match self.shown_report(id) {
            Ok(report) => report,
            Err(problem) => {
                ui.add_space(space::L);
                ui::notice(ui, Status::Error, &problem);
                return;
            }
        };
        let Some((section, page)) = self.binder().map(|b| (b.section, b.page)) else { return };
        // Without a model to show, the first section is what there is.
        let section = section.or((!report.has_picture()).then_some(0));
        match section.and_then(|s| report.sections.get(s)) {
            None => self.numbers_page(ui, &report),
            Some(section) => self.section_page(ui, section, page),
        }
    }

    fn decimals(&mut self, ui: &mut egui::Ui) {
        let now = self.settings.decimals;
        let mut buttons = [(now > 0, "decimals-arrow-left", "Fewer decimals", now.saturating_sub(1)), (now < DECIMALS, "decimals-arrow-right", "More decimals", now + 1)];
        if ui.layout().prefer_right_to_left() {
            buttons.reverse();
        }
        for (can, icon, name, next) in buttons {
            if ui::row_icon_if(ui, can, icon, name).clicked() {
                self.ask("set_decimals", json!({ "decimals": next }));
            }
        }
    }

    /// A section: its tables one by one, and its charts.
    fn section_page(&mut self, ui: &mut egui::Ui, section: &Section, page: usize) {
        let table = section.tables.get(page);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(space::S as i8 + 2, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::XS;
            title(ui, "", &section.title, |ui| {
                if let Some(table) = table
                    && ui::copy_pressed(ui, egui::Id::unique(("copy table", &section.title, page)), "Copy this table", ui::row_icon)
                {
                    self.ask("copy_table", json!({ "section": section.title, "table": table.title }));
                }
                if table.is_some() && ui::row_icon(ui, ARRANGE_TABLE.icon, "Sort, filter and hide columns").clicked() {
                    self.press(&ARRANGE_TABLE);
                }
                self.decimals(ui);
            });
            let names = section.tables.iter().map(|t| t.title.as_str()).chain((!section.charts.is_empty()).then_some(CHARTS));
            let names: Vec<&str> = names.collect();
            if names.len() > 1 {
                ui::segments(ui, "Page", |s| {
                    for (at, name) in names.iter().enumerate() {
                        if s.add(at == page, page_name(&section.title, name)).clicked() {
                            self.ask("open_results", json!({ "section": section.title, "page": name }));
                        }
                    }
                });
            }
            ui.add(egui::Label::new(ui::hint(&section.about)).wrap());
            if let Some(limits) = table.and_then(Table::colours) {
                ui.add(egui::Label::new(ui::hint(limits)).wrap());
            }
            if let Some(table) = table {
                self.arrangement(ui, table);
            }
            ui.add_space(space::XS);
        });
        let digits = usize::from(self.settings.decimals);
        match table {
            Some(table) => {
                let Some(binder) = self.binder_mut() else { return };
                let (how, arranged) = binder.arranged_now().map(|a| (a.how.clone(), a.table.clone())).unzip();
                let (how, whole) = (how.unwrap_or_default(), table);
                let table = arranged.as_deref().unwrap_or(table);
                if table.rows.is_empty() && !whole.rows.is_empty() {
                    ui.add_space(space::XL);
                    ui.vertical_centered(|ui| {
                        ui.label("No rows match the filter.");
                        ui.add_space(space::S);
                        if ui.button("Show all rows").clicked() {
                            self.ask("arrange_table", json!({ "containing": "", "limits": [] }));
                        }
                    });
                    return;
                }
                let mut state = std::mem::take(&mut binder.grid);
                let (copied, asked) = show_table(ui, table, &how, digits, &mut state);
                if let Some(binder) = self.binder_mut() {
                    binder.grid = state;
                }
                if let Some(change) = asked {
                    self.ask("arrange_table", change);
                }
                if let Some(part) = copied
                    && let Err(problem) = self.clipboard.put(table.copied(&part, digits))
                {
                    self.report(problem);
                }
            }
            None => show_charts(ui, section, digits),
        }
    }

    /// How the table is sorted and filtered, and which columns are hidden. A press undoes each.
    fn arrangement(&mut self, ui: &mut egui::Ui, table: &Table) {
        let Some((how, left)) = self.binder().and_then(|b| b.arranged_now()).map(|a| (a.how.clone(), a.table.rows.len())) else { return };
        ui::flow(ui, "arrangement", |bar| {
            let mut undo = |icon: &str, text: &str, tip: &str, change: Json| {
                if bar.piece(|ui| chip(ui, icon, text, &format!("{tip}. Press to undo that."))).clicked() {
                    self.ask("arrange_table", change);
                }
            };
            for (i, by) in how.sort_by.iter().enumerate() {
                let (arrow, order) = if by.descending { ("arrow-down", "highest first") } else { ("arrow-up", "lowest first") };
                undo(arrow, &by.column, &format!("Sorted by {}, {order}", by.column), json!({ "sort_by": without(&how.sort_by, i) }));
            }
            if !how.containing.is_empty() {
                undo("search", &how.containing, &format!("Only rows that contain {}", how.containing), json!({ "containing": "" }));
            }
            for (i, limit) in how.limits.iter().enumerate() {
                let words = limit.in_words();
                undo("funnel", &words, &format!("Only rows with {words}"), json!({ "limits": without(&how.limits, i) }));
            }
            if !how.hidden_columns.is_empty() {
                let text = format!("{} hidden", mimamsa_data::count(how.hidden_columns.len(), "column", "columns"));
                undo("eye-off", &text, &format!("Without {}", how.hidden_columns.join(", ")), json!({ "hidden_columns": [] }));
            }
            if how.is_filter() {
                bar.piece(|ui| ui.label(ui::hint(format!("{left} of {}", mimamsa_data::count(table.rows.len(), "row", "rows")))));
            }
        });
    }

    /// The model with its numbers.
    fn numbers_page(&mut self, ui: &mut egui::Ui, report: &Arc<Report>) {
        let digits = usize::from(self.settings.decimals);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(space::S as i8 + 2, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui::flow(ui, "numbers bar", |bar| {
                let Some(chosen) = self.binder().map(|b| b.chosen) else { return };
                let m = &report.marks;
                for (name, argument, marks, now) in
                    [("Constructs", "constructs", &m.constructs, chosen.constructs), ("Paths", "paths", &m.paths, chosen.paths), ("Indicators", "indicators", &m.indicators, chosen.indicators)]
                {
                    if marks.is_empty() {
                        continue;
                    }
                    if let Some(next) = bar.piece(|ui| choose_mark(ui, name, marks, now)) {
                        self.ask("choose_numbers", json!({ argument: next }));
                    }
                }
                bar.piece(|ui| self.decimals(ui));
            });
        });
        let room = ui.available_rect_before_wrap();
        let Some(binder) = self.binder_mut() else { return };
        let numbers = report.numbers(binder.chosen, digits);
        if binder.fit {
            let view = View::of_all(room, report.shown().bounds_with(&numbers));
            (binder.zoom, binder.centre) = (view.zoom, view.centre);
        }
        let mut view = View { room, centre: binder.centre, zoom: binder.zoom };
        let r = ui.allocate_rect(room, Sense::CLICK | Sense::DRAG);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Canvas, true, format!("{} with its numbers", if report.model_name.is_empty() { &report.title } else { &report.model_name })));
        let before = view;
        if r.contains_pointer() {
            let (zoom, scroll, pointer) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta(), i.pointer.hover_pos()));
            if let Some(pointer) = pointer.filter(|_| zoom != 1.0) {
                view = view.zoomed((view.zoom * zoom).clamp(*ZOOM.start(), *ZOOM.end()), pointer);
            } else if scroll != egui::Vec2::ZERO {
                view = view.panned(scroll);
            }
            ui.ctx().set_cursor_icon(if r.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        if r.dragged() {
            view = view.panned(r.drag_delta());
        }
        if view != before {
            (binder.zoom, binder.centre, binder.fit) = (view.zoom, view.centre, false);
        }
        let zoom = binder.zoom;
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("numbers").max_rect(room));
        inner.set_clip_rect(room.intersect(ui.clip_rect()));
        inner.painter().rect_filled(room, 0.0, ui::diagram::canvas_bg(ui));
        dots(&inner, &view);
        paint(&inner, &view, &report.shown().picture_with(&|_, _| false, &numbers).shapes);
        self.zoom_buttons(ui, zoom_bar(room), zoom, "zoom_results");
    }

    /// The right sidebar: what these results are.
    pub(super) fn results_details(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.binder().map(|b| b.result) else { return };
        let (Ok(report), Ok(set)) = (self.shown_report(id), self.result(id).cloned()) else { return };
        title(ui, results_icon(&set), &set.name, |ui| {
            if ui::row_icon(ui, "trash-2", "Delete these results").clicked() {
                self.ask("delete_results", json!({ "results": [set.name] }));
            }
            for action in [&EXPORT_RESULTS, &RENAME_RESULTS] {
                if ui::row_icon(ui, action.icon, action.title).clicked() {
                    self.press(action);
                }
            }
        });
        fact(ui, "Method", &report.method);
        if !report.model_name.is_empty() {
            fact(ui, "Model", &report.model_name);
        }
        fact(ui, "Data", &report.data_name);
        if let Some(rows) = set.how.rows() {
            fact(ui, "Rows", &rows);
        }
        fact(ui, "Made", &when::ago(set.when()));
        ui.add_space(space::S);
        let model = self.model(set.model).map(|m| m.name.clone());
        if self.has_changed(&set, &report.model) {
            let text = if model.is_ok() { "The model was changed since. These results are of the model as it was." } else { "The model was deleted since." };
            ui::notice_small(ui, Status::Warning, text);
            ui.add_space(space::S);
        }
        let data = self.set(set.data).ok().filter(|_| set.how.procedure.is_some()).map(|d| d.name.clone());
        if model.is_ok() || data.is_some() {
            ui.horizontal_wrapped(|ui| {
                if let Ok(model) = model
                    && ui.button(ui::icons::with("waypoints", "Open model")).clicked()
                {
                    self.ask("open_model", json!({ "model": model }));
                }
                if let Some(data) = data
                    && ui.button(ui::icons::with("database", "Open data")).clicked()
                {
                    self.ask("open_data", json!({ "data": data }));
                }
                if ui.button(ui::icons::with("refresh-cw", "Recalculate…")).clicked() {
                    self.press(made_by(&set.how));
                }
            });
        }
        if !report.notes.is_empty() {
            ui::section_title(ui, "To know", Some(report.notes.len()), |_| {});
            for note in &report.notes {
                ui::notice_small(ui, Status::Info, note);
                ui.add_space(space::XS);
            }
        }
        ui::section_title(ui, "Go on", None, |_| {});
        for action in next(&set.how) {
            self.large(ui, action);
        }
        self.large(ui, &EXPORT_RESULTS);
        match set.how.procedure.as_ref().and_then(|p| p.offer().ok()) {
            None if !set.how.compared.is_empty() => {}
            None => self.large(ui, &ADD_SCORES),
            Some(offer) if offer.adds.is_empty() => {}
            Some(offer) => self.large_as(ui, &ADD_SCORES, offer.adds),
        }
    }
}

/// Chooses what is written somewhere on the model. Gives the choice if it was changed.
fn choose_mark(ui: &mut egui::Ui, name: &str, marks: &[Mark], now: Option<usize>) -> Option<Json> {
    const NOTHING: &str = "Nothing";
    let mut next = None;
    ui.label(ui::field_label(name));
    let shown = now.and_then(|at| marks.get(at)).map_or(NOTHING, |m| &m.name);
    ui::select(("marks", name), name).selected_text(shown).width(ui::width::INPUT_SM).truncate().show_ui(ui, |ui| {
        for (at, mark) in marks.iter().enumerate() {
            if ui.selectable_label(now == Some(at), &mark.name).clicked() {
                next = Some(json!(mark.name));
            }
        }
        if ui.selectable_label(now.is_none(), NOTHING).clicked() {
            next = Some(Json::Null);
        }
    });
    next
}

fn without<T: Clone>(all: &[T], at: usize) -> Vec<T> {
    all.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, one)| one.clone()).collect()
}

/// What a page is called below the title of its section.
fn page_name(section: &str, table: &str) -> String {
    // "Standardized path coefficients" below "Path coefficients" are the standardized ones.
    if let Some((first, rest)) = table.split_once(' ')
        && let Some(rest) = rest.strip_prefix(&section.to_lowercase())
        && (rest.is_empty() || rest.starts_with(": "))
    {
        return format!("{first}{rest}");
    }
    match table.strip_prefix(section) {
        Some("") => "Table".into(),
        // "R-square: intervals" below "R-square" are its intervals.
        Some(rest) if rest.starts_with(": ") => {
            // It may begin with the name of a group, in any language.
            let mut rest = rest[2..].chars();
            rest.next().into_iter().flat_map(char::to_uppercase).chain(rest).collect()
        }
        _ => table.into(),
    }
}

/// The table, which part of it is to be copied, and how it is to be arranged from now on.
fn show_table(ui: &mut egui::Ui, table: &Table, how: &Arrangement, digits: usize, state: &mut GridState) -> (Option<Part>, Option<Json>) {
    let font = egui::FontId::proportional(ui::size::BODY);
    let wide = |ui: &egui::Ui, texts: &mut dyn Iterator<Item = &str>| {
        // The longest one is the widest, or nearly so.
        let longest = texts.max_by_key(|t| t.chars().count()).unwrap_or_default();
        let width = ui.painter().layout_no_wrap(longest.into(), font.clone(), egui::Color32::WHITE).size().x;
        (width + 3.0 * space::M).clamp(*NAMES.start(), *NAMES.end())
    };
    // What is sorted by a title, and what a press on it does.
    let sorted = |title: &str| how.sort_by.iter().find(|s| s.column == title).map(|s| s.descending);
    let press = |title: &str| {
        let next = match sorted(title) {
            None => "lowest first",
            Some(false) => "highest first",
            Some(true) => "not any more",
        };
        format!("Sort by {title}: {next}")
    };
    let names = wide(ui, &mut table.rows.iter().map(|r| r.name.as_str()));
    let mut columns = vec![GridColumn { title: table.of.clone(), width: names, sorted: sorted(&table.of), press: press(&table.of), ..Default::default() }];
    for (at, column) in table.columns.iter().enumerate() {
        let mut texts = table.rows.iter().filter_map(|r| match r.cells.get(at) {
            Some(Some(Cell::Text(text))) => Some(text.as_str()),
            _ => None,
        });
        let text = texts.clone().next().is_some();
        let width = if text {
            wide(ui, &mut texts)
        } else {
            // Large numbers, such as an AIC, take more room than others.
            let longest = table.rows.iter().filter_map(|r| r.cells.get(at)).map(|cell| column.show(cell, digits).len()).max().unwrap_or(0);
            (longest as f32 * DIGIT + space::L).max(NUMBERS)
        };
        let about = column.rule.map(|r| r.meaning()).unwrap_or_default();
        columns.push(GridColumn { title: column.title.clone(), width, right: !text, sorted: sorted(&column.title), press: press(&column.title), about });
    }
    let (good, bad) = (ui::good(ui), ui::error(ui));
    let part = |(high, wide): &Cells, titled: bool| Part { rows: *high.start()..high.end() + 1, columns: *wide.start()..wide.end() + 1, titled };
    let selected = state.selected();
    let mut chosen = None;
    let menu = |ui: &mut egui::Ui, at: (usize, usize)| {
        // The selected cells if it is one of them that was pressed.
        let cells = selected.clone().filter(|(high, wide)| high.contains(&at.0) && wide.contains(&at.1)).unwrap_or((at.0..=at.0, at.1..=at.1));
        if ui.button(ui::icons::with("copy", "Copy")).clicked() {
            chosen = Some(part(&cells, false));
        }
        if ui.button(ui::icons::with("table-properties", "Copy with titles")).clicked() {
            chosen = Some(part(&cells, true));
        }
        ui.separator();
        if ui.button(ui::icons::with("table-2", "Copy the whole table")).clicked() {
            chosen = Some(table.all());
        }
    };
    let asked = RefCell::new(None);
    let title_menu = |ui: &mut egui::Ui, at: usize| {
        let Some(title) = columns.get(at).map(|c| &c.title) else { return };
        let mut offer = |icon: &str, text: &str, change: Json| {
            if ui.button(ui::icons::with(icon, text)).clicked() {
                *asked.borrow_mut() = Some(change);
            }
        };
        offer("arrow-up", "Lowest first", json!({ "sort_by": [{ "column": title }] }));
        offer("arrow-down", "Highest first", json!({ "sort_by": [{ "column": title, "descending": true }] }));
        let Some(column) = at.checked_sub(1).and_then(|c| table.columns.get(c)) else { return };
        if column.rule.is_some() {
            for (icon, text, test) in [("circle-check", "Only what is green", Test::Good), ("circle-alert", "Only what is red", Test::Bad)] {
                let limits = how.limits.iter().filter(|l| l.column != *title).cloned().chain([Limit { column: title.clone(), test, value: None }]);
                offer(icon, text, json!({ "limits": limits.collect::<Vec<_>>() }));
            }
        }
        if table.columns.len() > 1 {
            let hidden: Vec<&String> = how.hidden_columns.iter().chain([title]).collect();
            offer("eye-off", "Hide this column", json!({ "hidden_columns": hidden }));
        }
    };
    let shown = Grid::new(&table.title, table.rows.len(), &columns).frozen(1).two_lines().title_menu(title_menu).cell_menu(menu).show(ui, state, |row, column, cell| {
        let Some(row) = table.rows.get(row) else { return };
        let Some(at) = column.checked_sub(1) else { return cell.set(&row.name, Look::Plain) };
        let (Some(column), Some(value)) = (table.columns.get(at), row.cells.get(at)) else { return };
        cell.set(&column.show(value, digits), if matches!(value, Some(Cell::Text(_))) { Look::Plain } else { Look::Number });
        cell.ink = column.tint(value).map(|tint| if tint == Tint::Good { good } else { bad });
    });
    // All of it is pasted as a table of its own, a part often into another one.
    let all = table.all();
    let copied = chosen.or_else(|| shown.copy.map(|cells| part(&cells, false)).map(|p| if (&p.rows, &p.columns) == (&all.rows, &all.columns) { all } else { p }));
    let pressed = shown.title.and_then(|(at, keys)| Some((&columns.get(at)?.title, keys.shift))).map(|(title, more)| {
        let now = how.sort_by.iter().map(|s| SortBy { variable: s.column.clone(), descending: s.descending }).collect();
        let next = sorted_by(now, title, more).into_iter().map(|s| Sorted { column: s.variable, descending: s.descending });
        json!({ "sort_by": next.collect::<Vec<_>>() })
    });
    (copied, asked.into_inner().or(pressed))
}

fn show_charts(ui: &mut egui::Ui, section: &Section, digits: usize) {
    let charts = &section.charts;
    ui::Scroll::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let room = ui.available_width() - 2.0 * space::L;
        let beside = if charts.len() > 1 && room >= 2.0 * NARROWEST + space::XL { 2 } else { 1 };
        let wide = ((room - (beside - 1) as f32 * space::XL) / beside as f32).clamp(200.0, WIDEST);
        ui.add_space(space::S);
        for some in charts.chunks(beside) {
            ui.horizontal_top(|ui| {
                ui.add_space(space::L);
                ui.spacing_mut().item_spacing.x = space::XL;
                for chart in some {
                    ui.allocate_ui(vec2(wide, 0.0), |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(wide);
                            one_chart(ui, chart, chart.title() != section.title, wide, digits);
                        });
                    });
                }
            });
            ui.add_space(space::L);
        }
    });
}

fn one_chart(ui: &mut egui::Ui, chart: &Chart, titled: bool, wide: f32, digits: usize) {
    if titled {
        ui.add(egui::Label::new(ui::strong(chart.title(), ui::size::BODY)).truncate());
    }
    let drawn = chart.draw(wide, digits);
    let (rect, r) = ui.allocate_exact_size(vec2(drawn.size.x, drawn.size.y), Sense::hover());
    ui::names::name_text(&r, &format!("Chart: {}", chart.title()));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let view = View { room: rect, centre: Point::new(drawn.size.x / 2.0, drawn.size.y / 2.0), zoom: 1.0 };
    let pointed = r.hover_pos().and_then(|p| drawn.spots.iter().find(|s| view.shown_rect(s.at).contains(p)));
    if let Some(spot) = pointed {
        ui.painter().rect_filled(view.shown_rect(spot.at), ui::radius::S, ui::color::row_hover(ui));
    }
    paint(ui, &view, &drawn.picture.shapes);
    if let Some(spot) = pointed {
        r.on_hover_text_at_pointer(&spot.says);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_dont_repeat_their_section() {
        assert_eq!(page_name("R-square", "R-square"), "Table");
        assert_eq!(page_name("R-square", "R-square: intervals corrected for bias"), "Intervals corrected for bias");
        assert_eq!(page_name("R-square", "R-square: ältere less जवान"), "Ältere less जवान");
        assert_eq!(page_name("Path coefficients", "Standardized path coefficients"), "Standardized");
        assert_eq!(page_name("Path coefficients", "Unstandardized path coefficients: intervals corrected for bias"), "Unstandardized: intervals corrected for bias");
        assert_eq!(page_name("Covariances", "Standardized covariances of errors"), "Standardized covariances of errors");
        assert_eq!((page_name("R-square", "R-square adjusted"), page_name("Model fit", "Charts")), ("R-square adjusted".into(), "Charts".into()));
    }
}
