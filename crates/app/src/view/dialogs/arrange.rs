//! Pop-up windows for how a table of results is shown, and for results side by side.

use std::sync::Arc;

use mimamsa_report::{Arrangement, Cell, Limit, Report, Sorted, Table, Test};
use mimamsa_ui::{self as ui, GRID_ROW, IconRow, space};
use serde_json::{Value, json};

use super::{heading, new_name};
use crate::app::{App, Dialog};
use crate::results::TablePlace;
use crate::view::actions::LACKS_RESULTS;
use crate::view::fields::{number_field, typed_number};
use crate::when;

/// How wide the name of a column is.
const COLUMN: f32 = 190.0;

#[derive(Default)]
pub(super) struct Drafts {
    /// The results with the table, and which one it is.
    of: u64,
    place: TablePlace,
    how: Arrangement,
    /// What the numbers of the limits are compared with, as it was typed.
    typed: Vec<String>,
    /// The results to compare, in the order in which they were chosen.
    chosen: Vec<u64>,
    name: String,
}

/// Chooses one of some columns. Nothing is chosen at first.
fn pick_column(ui: &mut egui::Ui, salt: impl egui::AsIdSalt, name: &str, titles: &[&str], now: &mut String) -> bool {
    let before = now.clone();
    let shown = if now.is_empty() { "Choose a column" } else { now.as_str() };
    ui::select(ui.scope_id().with(salt), name).selected_text(shown).width(COLUMN).truncate().show_ui(ui, |ui| {
        for title in titles {
            ui.selectable_value(now, title.to_string(), *title);
        }
    });
    *now != before
}

impl App {
    pub(super) fn prepare_arrange(&mut self) -> Result<(), String> {
        let binder = self.binder().ok_or("Open some results first.")?;
        let (of, place) = (binder.result, binder.place().ok_or("Turn to a table first.")?);
        let how = binder.arranged_now().map(|a| a.how.clone()).unwrap_or_default();
        let (_, _, table) = self.table_at(of, place).ok_or("Turn to a table first.")?;
        // Something to begin with, as most come to sort.
        let sort_by = if how.sort_by.is_empty() { vec![Sorted::default()] } else { how.sort_by.clone() };
        let typed = how.limits.iter().map(|l| l.value.map(mimamsa_data::short).unwrap_or_default()).collect();
        log::debug!("Arranging {}", table.title);
        let d = &mut self.drafts.arrange;
        (d.of, d.place, d.how, d.typed) = (of, place, Arrangement { sort_by, ..how }, typed);
        Ok(())
    }

    /// The name of the group, if it is of one, the title of the section, and the table.
    fn table_at(&mut self, of: u64, (group, section, page): TablePlace) -> Option<(Option<String>, Arc<Report>, Table)> {
        let whole = self.report_of(of).ok()?;
        let (name, report) = match group {
            Some(g) => whole.groups.get(g).map(|g| (Some(g.name.clone()), g.report.clone()))?,
            None => (None, whole),
        };
        let table = report.sections.get(section)?.tables.get(page)?.clone();
        Some((name, report, table))
    }

    pub(super) fn arrange_dialog(&mut self, ctx: &egui::Context) {
        let (of, place) = (self.drafts.arrange.of, self.drafts.arrange.place);
        let names = self.result(of).map(|r| r.name.clone()).ok().zip(self.table_at(of, place));
        let Some((results, (group, report, table))) = names else { return self.close_dialog(Some(Dialog::ArrangeTable)) };
        let section = report.sections[place.1].title.clone();
        self.sheet(ctx, Dialog::ArrangeTable, "list-filter", format!("Arrange {}", table.title), ui::width::MODAL_LG, |app, ui| {
            let d = &mut app.drafts.arrange;
            let titles: Vec<&str> = table.columns.iter().map(|c| c.title.as_str()).collect();
            ui.label(ui::field_label("Sort by"));
            sorting(ui, &mut d.how.sort_by, &table.of, &titles);

            heading(ui, "Only rows that contain");
            ui.add(ui::TextEdit::singleline(&mut d.how.containing).name("Only rows that contain").hint_text("Part of a name, such as that of a construct").desired_width(f32::INFINITY));
            heading(ui, "Only rows for which all of this is true");
            limits(ui, &mut d.how.limits, &mut d.typed, &table);

            if titles.len() > 1 {
                heading(ui, "Columns");
                ui::flow(ui, "columns", |line| {
                    for title in &titles {
                        let hidden = d.how.hidden_columns.iter().position(|h| h == title);
                        let mut shown = hidden.is_none();
                        if line.piece(|ui| ui.checkbox(&mut shown, *title).changed()) {
                            match hidden {
                                Some(at) => drop(d.how.hidden_columns.remove(at)),
                                None => d.how.hidden_columns.push(title.to_string()),
                            }
                        }
                    }
                });
            }

            let about = |how: &Arrangement| json!({ "results": results, "group": group, "section": section, "table": table.title, "sort_by": how.sort_by, "containing": how.containing, "limits": how.limits, "hidden_columns": how.hidden_columns });
            let filled = filled(&d.how, &d.typed).and_then(|how| how.fitted(&table));
            if let Ok(how) = &filled
                && how.is_filter()
            {
                ui.add_space(space::S);
                let left = table.arranged(how).rows.len();
                ui.label(ui::hint(format!("{left} of {}", mimamsa_data::count(table.rows.len(), "row", "rows"))));
            }
            let ready = filled.map(|how| ("arrange_table", about(&how)));
            app.end("Show it like this", true, ready);
            if let Some(ending) = app.drafts.ending.as_mut().filter(|_| app.binders.iter().any(|b| b.result == of && b.arranged.contains_key(&place))) {
                ending.also = Some(("Show it as calculated", "arrange_table", about(&Arrangement::default())));
            }
        });
    }

    pub(super) fn prepare_compare(&mut self) -> Result<(), String> {
        let front = self.binder().map(|b| b.result);
        let all = &self.project_mut()?.document.results;
        let single: Vec<&crate::project::ResultSet> = all.iter().filter(|r| r.how.compared.is_empty()).collect();
        if single.len() < 2 {
            return Err(LACKS_RESULTS.into());
        }
        // Those in front, or what they compare, and the last ones that were made in the same way.
        let here = front.and_then(|id| all.iter().find(|r| r.id == id));
        let chosen = match here {
            Some(here) if here.how.compared.is_empty() => {
                let other = |same: bool| single.iter().rev().find(|r| r.id != here.id && (!same || r.method == here.method)).map(|r| r.id);
                other(true).or_else(|| other(false)).into_iter().chain([here.id]).collect()
            }
            Some(here) => here.how.compared.iter().copied().filter(|id| single.iter().any(|r| r.id == *id)).collect(),
            None => single[single.len() - 2..].iter().map(|r| r.id).collect(),
        };
        (self.drafts.arrange.chosen, self.drafts.arrange.name) = (chosen, String::new());
        Ok(())
    }

    pub(super) fn compare_dialog(&mut self, ctx: &egui::Context) {
        let Some(document) = self.project.as_ref().map(|p| p.document.clone()) else { return self.close_dialog(Some(Dialog::CompareResults)) };
        self.sheet(ctx, Dialog::CompareResults, "columns-2", "Compare results", ui::width::MODAL_MD, |app, ui| {
            let d = &mut app.drafts.arrange;
            ui.label("Puts the tables of these results side by side. With two, a column says how much they differ.");
            ui.add_space(space::S);
            let all: Vec<_> = document.results.iter().rev().filter(|r| r.how.compared.is_empty()).collect();
            d.chosen.retain(|id| all.iter().any(|r| r.id == *id));
            egui::Frame::new().fill(ui.visuals().extreme_bg_color).stroke(ui.visuals().widgets.noninteractive.bg_stroke).corner_radius(ui::radius::M).inner_margin(space::XS).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui::Scroll::vertical().id_salt("results").max_height(GRID_ROW * 9.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui::virtual_rows(ui, GRID_ROW, all.len(), |ui, i| {
                        let set = all[i];
                        let at = d.chosen.iter().position(|id| *id == set.id);
                        let note = match at {
                            // In the order of the columns.
                            Some(at) => (at + 1).to_string(),
                            None => when::ago(set.when()),
                        };
                        let icon = if at.is_some() { "square-check" } else { "square" };
                        if ui::icon_row(ui, IconRow { icon, text: &set.name, note: &note, selected: at.is_some(), ..Default::default() }).clicked() {
                            match at {
                                Some(at) => drop(d.chosen.remove(at)),
                                None => d.chosen.push(set.id),
                            }
                        }
                    });
                });
            });
            heading(ui, "Name");
            ui.add(ui::TextEdit::singleline(&mut d.name).name("Name of the comparison").hint_text("Says what is compared, if left empty").desired_width(f32::INFINITY));
            let names: Vec<&str> = d.chosen.iter().filter_map(|id| all.iter().find(|r| r.id == *id)).map(|r| r.name.as_str()).collect();
            let ready = if names.len() < 2 {
                Err("Choose two or more results.".into())
            } else {
                let mut asked = json!({ "results": names });
                if let Some(name) = new_name(&d.name) {
                    asked["name"] = Value::String(name);
                }
                Ok(("compare_results", asked))
            };
            app.end("Compare", false, ready);
        });
    }
}

/// What the rows are sorted by, one below the other.
fn sorting(ui: &mut egui::Ui, keys: &mut Vec<Sorted>, of: &str, titles: &[&str]) {
    let all: Vec<&str> = std::iter::once(of).chain(titles.iter().copied()).collect();
    let (mut gone, several) = (None, keys.len() > 1);
    for (i, by) in keys.iter_mut().enumerate() {
        let n = i + 1;
        ui.horizontal(|ui| {
            pick_column(ui, ("sort", i), &format!("Sort by, {n}"), &all, &mut by.column);
            ui::segmented(ui, &format!("Order {n}"), &mut by.descending, &[(false, "Lowest first"), (true, "Highest first")]);
            if (several || !by.column.is_empty()) && ui::row_icon(ui, "x", &format!("Remove {n}")).clicked() {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = gone {
        keys.remove(i);
    }
    if ui.button(ui::icons::with("plus", "Add column")).clicked() {
        keys.push(Sorted::default());
    }
}

/// What has to be true of the rows that are shown.
fn limits(ui: &mut egui::Ui, limits: &mut Vec<Limit>, typed: &mut Vec<String>, table: &Table) {
    let numbers = |at: usize| table.rows.iter().any(|r| matches!(r.cells.get(at), Some(Some(Cell::Number(_)))));
    let titles: Vec<&str> = table.columns.iter().enumerate().filter(|(at, _)| numbers(*at)).map(|(_, c)| c.title.as_str()).collect();
    typed.resize(limits.len(), String::new());
    let mut gone = None;
    for (i, (limit, typed)) in limits.iter_mut().zip(typed.iter_mut()).enumerate() {
        let n = i + 1;
        ui.horizontal(|ui| {
            pick_column(ui, ("limit", i), &format!("Column of condition {n}"), &titles, &mut limit.column);
            let coloured = table.columns.iter().any(|c| c.title == limit.column && c.rule.is_some());
            if !coloured && !limit.test.compares() {
                limit.test = Test::default();
            }
            ui::select(ui.scope_id().with(("test", i)), &format!("Test of condition {n}")).selected_text(limit.test.name()).width(140.0).truncate().show_ui(ui, |ui| {
                for test in Test::ALL.into_iter().filter(|t| coloured || t.compares()) {
                    ui.selectable_value(&mut limit.test, test, test.name());
                }
            });
            if limit.test.compares() {
                number_field(ui, &format!("Number of condition {n}"), typed, "0.05");
            }
            if ui::row_icon(ui, "x", &format!("Remove condition {n}")).clicked() {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = gone {
        limits.remove(i);
        typed.remove(i);
    }
    if !titles.is_empty() && ui.button(ui::icons::with("plus", "Add condition")).clicked() {
        limits.push(Limit { column: String::new(), test: Test::default(), value: None });
        typed.push(String::new());
    }
}

/// What was filled in. A column to sort by that wasn't chosen counts for nothing.
fn filled(how: &Arrangement, typed: &[String]) -> Result<Arrangement, String> {
    let mut how = how.clone();
    how.sort_by.retain(|s| !s.column.is_empty());
    for (limit, typed) in how.limits.iter_mut().zip(typed) {
        if limit.column.is_empty() {
            return Err("Choose a column for the condition.".into());
        }
        limit.value = if limit.test.compares() { typed_number("What it is compared with", typed)? } else { None };
    }
    Ok(how)
}
