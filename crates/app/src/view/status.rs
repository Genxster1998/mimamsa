//! The bar at the bottom: which project and data, model or results are open, what is selected,
//! and what is going on.

use std::time::Duration;

use mimamsa_data::{Scale, count, grouped};
use mimamsa_ui::{self as ui, space};
use serde_json::json;

use super::actions::{PROJECTS, SETTINGS};
use super::plain;
use crate::app::App;
use crate::glance::part_of;
use crate::project::{DataSet, Holds, ModelSet};
use crate::results::DECIMALS;
use crate::tabs::{Page, Tab, Which};

const HEIGHT: f32 = 22.0;
/// Jobs that are over sooner than this aren't shown, so that nothing flickers.
const SOON: Duration = Duration::from_millis(300);
/// The sum and mean of more selected cells than this aren't worked out.
const MANY: usize = 200_000;
/// In a window that is narrower, only the most important is there.
const ROOMY: f32 = 900.0;

impl App {
    pub(super) fn status(&mut self, ui: &mut egui::Ui) {
        let frame = ui::top_bar_frame(ui.style()).inner_margin(egui::Margin::symmetric(space::S as i8 + 2, 0));
        egui::Panel::bottom("status").frame(frame).show(ui, |ui| {
            ui.set_height(HEIGHT);
            ui.spacing_mut().interact_size.y = HEIGHT - 2.0;
            ui.spacing_mut().button_padding = egui::vec2(space::S, 0.0);
            ui.spacing_mut().item_spacing.x = space::M;
            ui.horizontal_centered(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.connected(ui);
                    self.running(ui);
                    self.facts(ui);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| self.standing(ui));
                });
            });
        });
    }

    /// The project, the data, and what is selected.
    fn standing(&mut self, ui: &mut egui::Ui) {
        let Some(project) = &self.project else {
            ui.label(ui::hint("No project open"));
            return;
        };
        let (name, document) = (project.name(), project.document.clone());
        if small_button(ui, "folder", &name, "The open project. Shows all projects.").clicked() {
            self.press(&PROJECTS);
        }
        if let Some(set) = self.board().and_then(|b| document.model(b.model)) {
            return self.about_the_model(ui, set);
        }
        if let Some(set) = self.binder().and_then(|b| document.result(b.result)) {
            if let Ok(report) = self.report_of(set.id) {
                let all = [report.method.as_str(), &report.model_name, &report.data_name];
                let all: Vec<&str> = all.into_iter().filter(|a| !a.is_empty()).collect();
                ui.add(egui::Label::new(ui::hint(all.join(" · "))).truncate());
            }
            return;
        }
        let Some(tab) = self.tab() else { return };
        let Some(set) = document.get(tab.data) else { return };
        let (id, filtered, page) = (tab.data, !tab.filter.is_empty(), tab.page);
        if set.is_matrix() {
            if let Ok(matrix) = self.project_mut().and_then(|p| p.matrix(id)) {
                ui.label(ui::hint(format!("{} · {}", count(matrix.names.len(), "variable", "variables"), count(matrix.cases as usize, "case", "cases"))));
            }
            return;
        }
        let Ok(data) = self.answers(id) else { return };
        let Some(tab) = self.tab() else { return };
        ui.label(ui::hint(format!("{} × {}", count(data.rows, "row", "rows"), count(data.variables.len(), "variable", "variables"))));
        if filtered {
            let shown = if tab.is_arranging() { "Filtering…".into() } else { format!("{} shown", part_of(tab.rows.len(), data.rows)) };
            let words: Vec<String> = tab.filter.iter().map(|c| c.in_words(data.variables.iter().find(|v| v.name == c.variable))).collect();
            if small_button(ui, "funnel-x", &shown, &format!("{}\nPress to show all rows again.", words.join(" and "))).clicked() {
                self.ask("filter_data", json!({ "conditions": [] }));
            }
        }
        let Some(tab) = self.tab() else { return };
        let selected = match page {
            Page::Answers => tab.cells.selected().map(|(rows, columns)| {
                let columns = columns.start().max(&1) - 1..*columns.end();
                let (high, wide) = (rows.end() + 1 - rows.start(), columns.len());
                if high * wide < 2 {
                    return String::new();
                }
                let mut text = format!("{} selected", count(high * wide, "cell", "cells"));
                if high * wide <= MANY {
                    let (mut n, mut sum) = (0usize, 0.0);
                    for v in columns.filter(|v| data.variables.get(*v).is_some_and(|v| v.scale != Scale::Text)) {
                        let answers = data.answers(v);
                        for place in rows.clone().take_while(|p| *p < tab.rows.len()) {
                            let value = answers.number(tab.rows.at(place));
                            if !value.is_nan() {
                                (n, sum) = (n + 1, sum + value);
                            }
                        }
                    }
                    if n > 0 {
                        text += &format!(" · sum {} · mean {}", plain(Some(sum)), plain(Some((sum / n as f64 * 1e6).round() / 1e6)));
                    }
                }
                text
            }),
            Page::Variables | Page::Correlations => Some(tab.picked.len()).filter(|n| *n > 0).map(|n| format!("{} selected", count(n, "variable", "variables"))),
            Page::Groups => Some(tab.group.len()).filter(|n| *n > 1).map(|n| format!("{} selected", count(n, "group", "groups"))),
        };
        if let Some(text) = selected.filter(|t| !t.is_empty()) {
            ui.add(egui::Label::new(ui::hint(text)).truncate());
        }
    }

    /// What is good to know about what is in front, from the right to the left.
    fn facts(&mut self, ui: &mut egui::Ui) {
        let Some(project) = &self.project else { return };
        let (folder, document) = (project.folder().display().to_string(), project.document.clone());
        // In a small window, what is selected matters more.
        let roomy = ui.ctx().content_rect().width() >= ROOMY;
        if roomy {
            fact(ui, format!("{} Saved", ui::icons::icon("check"))).on_hover_text(format!("Every change is saved at once, in {folder}."));
        }
        if let Some(set) = self.binder().and_then(|b| document.result(b.result)) {
            self.choose_decimals(ui);
            if let Some(took) = self.took.get(&set.id).filter(|_| roomy) {
                fact(ui, format!("Calculated in {}", how_long(*took)));
            }
            let Ok(report) = self.shown_report(set.id) else { return };
            if let Some(used) = report.rows() {
                let text = match document.get(set.data).map(|d| &d.holds) {
                    Some(Holds::Answers { rows, .. }) if used < *rows => format!("{} used", part_of(used, *rows)),
                    Some(Holds::Matrix { .. }) => format!("{} used", count(used, "case", "cases")),
                    _ => format!("{} used", count(used, "row", "rows")),
                };
                fact(ui, text).on_hover_text("Rows are left out by a group or a filter, or because answers are missing. The settings of the results say how those were treated.");
            }
        } else if let Some(model) = self.board().and_then(|b| document.model(b.model)) {
            if let Some(data) = model.data.and_then(|d| document.get(d)).filter(|_| roomy)
                && small_button(ui, "database", &data.name, "The data of this model. Press to open it.").clicked()
            {
                self.ask("open_data", json!({ "data": data.name }));
            }
        } else if let Some(text) = self.tab().and_then(|tab| missing(tab, document.get(tab.data)?))
            && small_button(ui, "circle-dashed", &text[0], &text[1]).clicked()
        {
            self.ask("open_data", json!({ "page": "variables" }));
        }
    }

    fn choose_decimals(&mut self, ui: &mut egui::Ui) {
        let now = self.settings.decimals;
        let named = |n: u8| count(usize::from(n), "decimal", "decimals");
        let button = egui::Button::new(egui::RichText::new(named(now)).size(ui::size::SMALL).color(ui::color::ink_secondary(ui))).frame_when_inactive(false);
        let menu = ui::menu_with(ui, button, false, |ui| {
            for n in 0..=DECIMALS {
                if ui.selectable_label(n == now, named(n)).clicked() {
                    self.ask("set_decimals", json!({ "decimals": n }));
                    ui.close();
                }
            }
        });
        menu.response.on_hover_text("How many decimals results are shown with. They are kept in full.");
    }

    fn about_the_model(&mut self, ui: &mut egui::Ui, set: &ModelSet) {
        let m = &set.model;
        let all = [m.kind.name().to_string(), count(m.constructs.len(), "construct", "constructs"), count(m.variables(), "indicator", "indicators"), count(m.paths.len(), "path", "paths")];
        ui.label(ui::hint(all.join(" · ")));
        let checked = self.checked(set.id);
        match checked.problems.as_slice() {
            [] => drop(ui.label(ui::hint("Complete"))),
            some => {
                let text = count(some.len(), "thing to fix", "things to fix");
                let tip = some.iter().map(|p| p.text.as_str()).take(12).collect::<Vec<_>>().join("\n");
                if small_button(ui, "triangle-alert", &text, &tip).clicked() {
                    self.ask("select_in_model", json!({ "parts": {} }));
                    self.ask("show_sidebars", json!({ "right": true }));
                }
            }
        }
        if let Some(board) = self.board().filter(|b| b.picked.len() > 1) {
            ui.add(egui::Label::new(ui::hint(format!("{} selected", board.picked.in_words()))).truncate());
        }
    }

    fn running(&mut self, ui: &mut egui::Ui) {
        let jobs: Vec<(u64, String, Option<f32>)> = self.jobs.running.iter().filter(|j| j.started.elapsed() > SOON).map(|j| (j.id, j.title.clone(), j.progress.part())).collect();
        if jobs.len() > 2 {
            ui.label(ui::hint(format!("and {} more", grouped(jobs.len() - 2))));
        }
        for (id, title, part) in jobs.into_iter().take(2) {
            if ui::row_icon(ui, "x", &format!("Cancel: {title}")).clicked() {
                self.ask("cancel_job", json!({ "job": id }));
            }
            progress(ui, &title, part, 80.0);
            ui.add(egui::Label::new(ui::hint(title)).truncate());
        }
    }

    fn connected(&mut self, ui: &mut egui::Ui) {
        let (text, tip) = match self.ai.connected {
            0 if self.settings.ai_may_join => ("AI may connect", "AI apps may use this window. Press to change that."),
            0 => return,
            1 => ("AI connected", "An AI app is using this window. Press for its settings."),
            _ => ("AI connected", "AI apps are using this window. Press for their settings."),
        };
        if small_button(ui, "bot", text, tip).clicked() {
            self.press(&SETTINGS);
        }
    }
}

/// Words with the same room around them as a button has.
fn fact(ui: &mut egui::Ui, text: String) -> egui::Response {
    let around = egui::Margin::symmetric(ui.spacing().button_padding.x as i8, 0);
    egui::Frame::new().inner_margin(around).show(ui, |ui| ui.label(ui::hint(text))).inner
}

/// How many answers are missing, and in how many variables. Nothing while that
/// isn't known, or if it was counted for some rows only.
fn missing(tab: &Tab, set: &DataSet) -> Option<[String; 2]> {
    let Holds::Answers { variables, .. } = &set.holds else { return None };
    if tab.summaries.which != Which::default() {
        return None;
    }
    let each: Vec<usize> = variables.iter().map(|v| tab.summary(v).map(|s| s.missing)).collect::<Option<_>>()?;
    let (all, some) = (each.iter().sum::<usize>(), each.iter().filter(|n| **n > 0).count());
    let of = count(variables.len(), "variable", "variables");
    (all > 0).then(|| [count(all, "missing answer", "missing answers"), format!("In {} of {of}. Press to see how many each has.", grouped(some))])
}

/// A time in words.
fn how_long(time: Duration) -> String {
    match time.as_secs_f64() {
        s if s < 0.01 => "less than 0.01 s".into(),
        s if s < 10.0 => format!("{s:.2} s"),
        s if s < 60.0 => format!("{s:.0} s"),
        _ => format!("{} min {} s", time.as_secs() / 60, time.as_secs() % 60),
    }
}

fn small_button(ui: &mut egui::Ui, icon: &str, text: &str, tip: &str) -> egui::Response {
    let ink = ui::color::ink_secondary(ui);
    let text = egui::RichText::new(format!("{} {text}", ui::icons::icon(icon))).size(ui::size::SMALL).color(ink);
    ui.add(egui::Button::new(text).frame_when_inactive(false)).on_hover_text(tip)
}

/// How far a job is. Moves to and fro while that isn't known.
pub(super) fn progress(ui: &mut egui::Ui, title: &str, part: Option<f32>, width: f32) {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(width, 6.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, ui.visuals().widgets.inactive.weak_bg_fill);
    let (from, to) = match part {
        Some(part) => (0.0, part.clamp(0.02, 1.0)),
        None => {
            let place = (ui.input(|i| i.time) * 0.7).fract() as f32;
            let place = 1.0 - (2.0 * place - 1.0).abs();
            (place * 0.7, place * 0.7 + 0.3)
        }
    };
    let x = |t: f32| rect.left() + rect.width() * t;
    painter.rect_filled(egui::Rect::from_x_y_ranges(x(from)..=x(to), rect.y_range()), 3.0, ui::color::chart(ui));
    let text = part.map_or_else(|| title.to_string(), |p| format!("{title}: {:.0}%", p * 100.0));
    ui::names::name_text(&r, &text);
    r.on_hover_text(text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short() {
        let of = |s: f64| how_long(Duration::from_secs_f64(s));
        assert_eq!([of(0.001), of(0.034), of(12.4), of(125.0)], ["less than 0.01 s", "0.03 s", "12 s", "2 min 5 s"]);
    }
}
