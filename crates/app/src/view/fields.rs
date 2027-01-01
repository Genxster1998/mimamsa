//! Fields that several pop-up windows and the sidebar share: for variables,
//! for values, and for conditions.

use std::sync::Arc;

use mimamsa_data::{Condition, Data, Group, Scale, Test, Value, Variable, count, listed};
use mimamsa_ui::{self as ui, GRID_ROW, IconRow, space};

use crate::app::App;
use crate::glance::{Shape, part_of};
use crate::project::Kept;
use crate::tabs::Which;

/// More variables than this get a search field.
const MANY: usize = 12;

pub(super) fn scale_icon(scale: Scale) -> &'static str {
    match scale {
        Scale::Metric => "ruler",
        Scale::Ordinal => "list-ordered",
        Scale::Binary => "toggle-left",
        Scale::Categorical => "shapes",
        Scale::Text => "type",
    }
}

/// Text that is kept only while something is on the screen.
fn kept_text<R>(ui: &mut egui::Ui, id: egui::Id, add: impl FnOnce(&mut egui::Ui, &mut String) -> R) -> R {
    let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let r = add(ui, &mut text);
    ui.data_mut(|d| d.insert_temp(id, text));
    r
}

/// The places of the variables whose name or label has these words in it.
pub(super) fn search(variables: &[Kept], words: &str, fits: impl Fn(&Variable) -> bool) -> Vec<usize> {
    let words = words.to_lowercase();
    let words: Vec<&str> = words.split_whitespace().collect();
    let has = |v: &Variable| {
        words.is_empty() || {
            let text = format!("{} {}", v.name, v.label).to_lowercase();
            words.iter().all(|w| text.contains(w))
        }
    };
    (0..variables.len()).filter(|&v| fits(&variables[v].variable) && has(&variables[v].variable)).collect()
}

/// Chooses one variable from a list that drops down.
pub(super) fn pick_variable(ui: &mut egui::Ui, id: egui::Id, name: &str, width: f32, variables: &[Kept], now: &mut String, fits: impl Fn(&Variable) -> bool) -> bool {
    pick_variable_or(ui, id, name, width, variables, now, "Choose a variable", fits)
}

/// The same for what can do without one. `none` says so.
#[allow(clippy::too_many_arguments)]
pub(super) fn pick_variable_or(ui: &mut egui::Ui, id: egui::Id, name: &str, width: f32, variables: &[Kept], now: &mut String, none: &str, fits: impl Fn(&Variable) -> bool) -> bool {
    let mut picked = None;
    let shown = if now.is_empty() { none } else { now.as_str() };
    let list = ui::select(id, name).selected_text(shown).width(width).truncate().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    list.show_ui(ui, |ui| {
        ui.set_min_width(width.max(ui::width::INPUT_MD));
        let words = id.with("words");
        let mut text: String = ui.data(|d| d.get_temp(words)).unwrap_or_default();
        if variables.len() > MANY {
            let field = ui::search_field(ui, &mut text, "Search variables", f32::INFINITY);
            if !ui.memory(|m| m.focused().is_some()) {
                field.request_focus();
            }
        }
        let found = search(variables, &text, fits);
        if found.is_empty() {
            ui.label(ui::hint("No variable fits."));
        }
        ui::Scroll::vertical().max_height(GRID_ROW * 11.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui::virtual_rows(ui, GRID_ROW, found.len(), |ui, i| {
                let v = &variables[found[i]].variable;
                if ui::icon_row(ui, IconRow { icon: scale_icon(v.scale), text: &v.name, note: &v.label, selected: v.name == *now, ..Default::default() }).clicked() {
                    picked = Some(v.name.clone());
                }
            });
        });
        // The next time it opens, all are listed again.
        ui.data_mut(|d| d.insert_temp(words, if picked.is_some() { String::new() } else { text }));
        if picked.is_some() {
            ui.close();
        }
    });
    if let Some(name) = picked {
        *now = name;
        return true;
    }
    false
}

/// Chooses any number of variables from a list that drops down.
pub(super) fn pick_variables(ui: &mut egui::Ui, id: egui::Id, name: &str, width: f32, variables: &[Kept], chosen: &mut Vec<String>, fits: impl Fn(&Variable) -> bool) {
    let shown = if chosen.is_empty() { "None".into() } else { listed(chosen) };
    let list = ui::select(id, name).selected_text(shown).width(width).truncate().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    list.show_ui(ui, |ui| {
        ui.set_min_width(width.max(ui::width::INPUT_MD));
        kept_text(ui, id.with("words"), |ui, words| {
            if variables.len() > MANY {
                ui::search_field(ui, words, "Search variables", f32::INFINITY);
            }
            let found = search(variables, words, fits);
            if found.is_empty() {
                ui.label(ui::hint("No variable fits."));
            }
            ui::Scroll::vertical().max_height(GRID_ROW * 11.0).show(ui, |ui| check_rows(ui, variables, &found, chosen));
        });
    });
}

/// Variables that can be switched on and off.
fn check_rows(ui: &mut egui::Ui, variables: &[Kept], found: &[usize], chosen: &mut Vec<String>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui::virtual_rows(ui, GRID_ROW, found.len(), |ui, i| {
        let v = &variables[found[i]].variable;
        let at = chosen.iter().position(|c| *c == v.name);
        let row = IconRow { icon: if at.is_some() { "square-check" } else { "square" }, text: &v.name, note: &v.label, selected: at.is_some(), ..Default::default() };
        if ui::icon_row(ui, row).clicked() {
            match at {
                Some(at) => drop(chosen.remove(at)),
                None => chosen.push(v.name.clone()),
            }
        }
    });
}

/// Chooses any number of variables, in the order in which they were pressed.
pub(super) fn choose_variables(ui: &mut egui::Ui, salt: &str, variables: &[Kept], chosen: &mut Vec<String>, fits: impl Fn(&Variable) -> bool) {
    let id = ui.scope_id().with(("choose", salt));
    kept_text(ui, id, |ui, words| {
        ui.horizontal(|ui| {
            ui::search_field(ui, words, "Search variables", ui::width::INPUT_MD);
            if !chosen.is_empty() && ui::row_icon(ui, "x", "Choose none").clicked() {
                chosen.clear();
            }
            let text = if chosen.is_empty() { "None chosen".into() } else { format!("{} chosen: {}", chosen.len(), listed(chosen)) };
            ui.add(egui::Label::new(ui::hint(text)).truncate());
        });
        let found = search(variables, words, fits);
        egui::Frame::new().fill(ui.visuals().extreme_bg_color).stroke(ui.visuals().widgets.noninteractive.bg_stroke).corner_radius(ui::radius::M).inner_margin(space::XS).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui::Scroll::vertical().id_salt(id).max_height(GRID_ROW * 7.0).auto_shrink([false, true]).show(ui, |ui| {
                if found.is_empty() {
                    ui.label(ui::hint("No variable fits."));
                }
                check_rows(ui, variables, &found, chosen);
            });
        });
    });
}

/// Values and a range as they are typed: `1, 2, 7 to 9`. What has a comma in
/// it stands between quotes.
pub(super) fn values(text: &str) -> Result<(Vec<Value>, Option<[f64; 2]>), String> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' | ';' if !quoted => parts.push(String::new()),
            c => parts.last_mut().expect("there is always one").push(c),
        }
    }
    let (mut values, mut range) = (Vec::new(), None);
    for part in parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        let ends = part.split_once(" to ").and_then(|(low, high)| Some([number(low)?, number(high)?]));
        match ends {
            Some(_) if range.is_some() => return Err("There can only be one range, such as 7 to 9.".into()),
            Some([low, high]) => range = Some([low.min(high), low.max(high)]),
            None => values.push(Value::typed(part)),
        }
    }
    Ok((values, range))
}

/// The same, written out.
pub(super) fn values_text(values: &[Value], range: Option<[f64; 2]>) -> String {
    let plain = |v: &Value| {
        let text = v.exact();
        if text.contains([',', ';', '"']) || text.contains(" to ") { format!("\"{}\"", text.replace('"', "")) } else { text }
    };
    let range = range.map(|[low, high]| format!("{} to {}", mimamsa_data::exact(low), mimamsa_data::exact(high)));
    values.iter().map(plain).chain(range).collect::<Vec<_>>().join(", ")
}

/// A number as people type it, or nothing.
pub(super) fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace('\u{2212}', "-");
    text.parse().ok().or_else(|| if text.contains('.') { None } else { text.replacen(',', ".", 1).parse().ok() }).filter(|v: &f64| v.is_finite())
}

/// A field for a number that can be left out.
pub(super) fn number_field(ui: &mut egui::Ui, name: &str, text: &mut String, hint: &str) -> egui::Response {
    let wrong = !text.trim().is_empty() && number(text).is_none();
    let color = wrong.then(|| ui::error(ui));
    ui::flagged(ui, color, |ui| ui.add(ui::TextEdit::singleline(text).name(name).hint_text(hint).desired_width(ui::width::NUM_MD)))
}

/// The number in such a field, nothing if it is empty, or what is wrong with it.
pub(super) fn typed_number(name: &str, text: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() { Ok(None) } else { number(text).map(Some).ok_or_else(|| format!("{name} has to be a number.")) }
}

/// What a value is called in lists: `1 · Never`.
pub(super) fn value_name(variable: &Variable, value: &Value) -> String {
    match variable.label_of(value) {
        Some(label) => format!("{} · {label}", value.exact()),
        None => value.exact(),
    }
}

/// A condition while it is filled in.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Draft {
    variable: String,
    test: Option<Test>,
    typed: String,
}

impl Draft {
    pub fn new(variable: &str) -> Self {
        Self { variable: variable.into(), ..Self::default() }
    }

    pub fn of(condition: &Condition) -> Self {
        let typed = match (condition.test, condition.values.as_slice()) {
            (Test::Between, [Value::Number(low), Value::Number(high)]) => values_text(&[], Some([*low, *high])),
            (_, values) => values_text(values, None),
        };
        Self { variable: condition.variable.clone(), test: Some(condition.test), typed }
    }

    fn test(&self) -> Test {
        self.test.unwrap_or(Test::Is)
    }

    fn condition(&self) -> Result<Condition, String> {
        if self.variable.is_empty() {
            return Err("Choose a variable for each condition.".into());
        }
        let test = self.test();
        let (mut values, range) = if test.values().1 == 0 { Default::default() } else { values(&self.typed)? };
        values.extend(range.into_iter().flatten().map(Value::Number));
        if values.len() < test.values().0 {
            return Err(if test == Test::Between {
                format!("Say between which numbers {} has to be, such as 18 to 39.", self.variable)
            } else {
                format!("Say which value {} is compared with.", self.variable)
            });
        }
        Ok(Condition { variable: self.variable.clone(), test, values })
    }
}

/// All of them, or what is still missing.
pub(super) fn conditions(drafts: &[Draft]) -> Result<Vec<Condition>, String> {
    drafts.iter().map(Draft::condition).collect()
}

pub(super) fn drafts_of(group: &Group) -> Vec<Draft> {
    group.conditions.iter().map(Draft::of).collect()
}

impl App {
    /// Edits conditions, and says how many rows they leave. Gives them back
    /// once they are complete.
    pub(super) fn edit_conditions(&mut self, ui: &mut egui::Ui, id: u64, data: &Arc<Data>, variables: &[Kept], drafts: &mut Vec<Draft>) -> Result<Vec<Condition>, String> {
        let mut gone = None;
        for (i, draft) in drafts.iter_mut().enumerate() {
            let n = i + 1;
            ui.horizontal(|ui| {
                let salt = ui.scope_id().with(("condition", i));
                if pick_variable(ui, salt.with("variable"), &format!("Variable of condition {n}"), 150.0, variables, &mut draft.variable, |_| true) {
                    draft.typed.clear();
                }
                let variable = variables.iter().find(|v| v.variable.name == draft.variable).map(|v| &v.variable);
                let text = variable.is_some_and(|v| v.scale == Scale::Text);
                if !draft.test().suits(text) {
                    draft.test = Some(Test::Is);
                }
                let mut test = draft.test();
                ui::select(salt.with("test"), &format!("Test of condition {n}")).selected_text(test.name()).width(124.0).truncate().show_ui(ui, |ui| {
                    for t in Test::ALL.into_iter().filter(|t| t.suits(text)) {
                        ui.selectable_value(&mut test, t, t.name());
                    }
                });
                draft.test = Some(test);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::row_icon(ui, "x", &format!("Remove condition {n}")).clicked() {
                        gone = Some(i);
                    }
                    if test.values().1 > 0 {
                        self.value_field(ui, id, n, variable, test, &mut draft.typed);
                    }
                });
            });
        }
        if let Some(i) = gone {
            drafts.remove(i);
        }
        if ui.button(ui::icons::with("plus", "Add condition")).clicked() {
            drafts.push(Draft::default());
        }
        let wanted = conditions(drafts)?;
        let left = self.count_rows(data, &wanted)?;
        ui.horizontal(|ui| match left {
            Some(rows) => drop(ui.label(ui::hint(part_of(rows, data.rows)))),
            None => ui::loading_row(ui, "Counting rows"),
        });
        if left == Some(0) { Err("No rows are left.".into()) } else { Ok(wanted) }
    }

    /// Where a value to compare with is typed, or chosen if there are only some.
    fn value_field(&mut self, ui: &mut egui::Ui, id: u64, n: usize, variable: Option<&Variable>, test: Test, typed: &mut String) {
        let several = matches!(test, Test::Is | Test::IsNot);
        let shape = if several { variable.and_then(|v| self.shape(id, &v.name, &Which::default())) } else { None };
        if let (Some(variable), Some(Shape::Values(tally))) = (variable, shape.as_deref())
            && !tally.values.is_empty()
        {
            let name = format!("Values of condition {n}");
            ui::select(ui.scope_id().with(("values", n)), &name).selected_text(ui::icons::icon("list")).width(space::XL).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(
                ui,
                |ui| {
                    let (mut chosen, range) = values(typed).unwrap_or_default();
                    ui.set_min_width(ui::width::INPUT_SM);
                    let before = chosen.len();
                    ui::Scroll::vertical().max_height(GRID_ROW * 10.0).show(ui, |ui| {
                        for counted in &tally.values {
                            let mut on = chosen.contains(&counted.value);
                            if ui.checkbox(&mut on, value_name(variable, &counted.value)).on_hover_text(count(counted.count, "row", "rows")).changed() {
                                if on { chosen.push(counted.value.clone()) } else { chosen.retain(|v| *v != counted.value) }
                            }
                        }
                    });
                    if chosen.len() != before {
                        *typed = values_text(&chosen, range);
                    }
                },
            );
        }
        let hint = match test {
            Test::Between => "18 to 39",
            Test::Contains => "Words",
            _ if several => "One or more, with commas",
            _ => "Number",
        };
        ui.add(ui::TextEdit::singleline(typed).name(format!("Value of condition {n}")).hint_text(hint).desired_width(f32::INFINITY));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_as_people_type_them() {
        let number = Value::Number;
        assert_eq!(values(" -99 , 2;3.5 ").unwrap(), (vec![number(-99.0), number(2.0), number(3.5)], None));
        assert_eq!(values("97 to 99, -1").unwrap(), (vec![number(-1.0)], Some([97.0, 99.0])));
        assert_eq!(values("9 to 7").unwrap().1, Some([7.0, 9.0]));
        assert_eq!(values("\"New York, NY\", Boston").unwrap().0, [Value::Text("New York, NY".into()), Value::Text("Boston".into())]);
        assert_eq!(values("man to man").unwrap().0, [Value::Text("man to man".into())]);
        assert!(values("1 to 2, 3 to 4").is_err());
        assert_eq!(values("").unwrap(), (vec![], None));
        for text in ["-99, 2, 3.5", "1, 7 to 9", "\"New York, NY\", Boston"] {
            let (some, range) = values(text).unwrap();
            assert_eq!(values_text(&some, range), text);
        }
        assert_eq!((super::number("1,5"), super::number("\u{2212}3"), super::number("x"), super::number("")), (Some(1.5), Some(-3.0), None, None));
    }

    #[test]
    fn a_condition_comes_back_as_it_was() {
        let between = Condition { variable: "age".into(), test: Test::Between, values: vec![Value::Number(18.0), Value::Number(39.0)] };
        let is = Condition { variable: "region".into(), test: Test::Is, values: vec![Value::Number(1.0), Value::Number(2.0)] };
        let missing = Condition { variable: "age".into(), test: Test::IsMissing, values: vec![] };
        for condition in [between, is, missing] {
            assert_eq!(conditions(&[Draft::of(&condition)]), Ok(vec![condition]));
        }
        assert!(conditions(&[Draft::new("")]).unwrap_err().contains("Choose a variable"));
        assert!(conditions(&[Draft::new("age")]).unwrap_err().contains("age is compared with"));
        let open = Draft { test: Some(Test::Between), typed: "18".into(), ..Draft::new("age") };
        assert!(conditions(&[open]).unwrap_err().contains("18 to 39"));
    }
}
