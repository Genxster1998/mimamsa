//! Pop-up windows that make new variables out of others.

use mimamsa_data::{Combine, Others, Recode, Scale, Value, Variable, listed};
use mimamsa_ui::{self as ui, space};
use serde_json::json;

use super::{Subject, arguments, heading, or_null, picked, subject_data};
use crate::app::{App, Dialog};
use crate::glance::Shape;
use crate::tabs::Which;
use crate::view::fields::{self, choose_variables, number_field, pick_variable, typed_number, value_name};

#[derive(Default)]
pub(super) struct Drafts {
    reverse: Reverse,
    recode: Rules,
    combine: Sum,
    dummies: Dummies,
}

#[derive(Default)]
struct Reverse {
    variables: Vec<String>,
    lowest: String,
    highest: String,
    name: String,
}

#[derive(Default)]
struct Rules {
    variables: Vec<String>,
    rules: Vec<Rule>,
    others: Others,
    name: String,
}

#[derive(Clone, Default)]
struct Rule {
    from: String,
    to: String,
    label: String,
}

#[derive(Default)]
struct Sum {
    variables: Vec<String>,
    how: Combine,
    /// A fixed number that comes after the variables.
    number: String,
    with_gaps: bool,
    name: String,
}

#[derive(Default)]
struct Dummies {
    variable: String,
    without: Option<Value>,
}

fn numbers(v: &Variable) -> bool {
    v.scale != Scale::Text
}

impl App {
    pub(super) fn prepare_derive(&mut self, dialog: Dialog) {
        let Some((id, _)) = subject_data(self, dialog) else { return };
        let (all, some) = (picked(self, id, |_| true), picked(self, id, numbers));
        let few = picked(self, id, |v| v.scale != Scale::Metric);
        let d = &mut self.drafts.derive;
        match dialog {
            Dialog::ReverseVariables => d.reverse = Reverse { variables: some, ..Reverse::default() },
            Dialog::RecodeVariables => d.recode = Rules { variables: all, rules: vec![Rule::default(); 2], ..Rules::default() },
            Dialog::CombineVariables => d.combine = Sum { variables: some, how: Combine::Average, ..Sum::default() },
            _ => d.dummies = Dummies { variable: few.into_iter().next().unwrap_or_default(), without: None },
        }
    }

    pub(super) fn reverse_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::ReverseVariables, "flip-vertical-2", format!("Reverse variables of {}", on.name()), ui::width::MODAL_MD, |app, ui| {
            let d = &mut app.drafts.derive.reverse;
            ui.label("Turns the scale around: on a scale from 1 to 7, a 1 becomes a 7. The variables themselves stay as they are.");
            ui.add_space(space::S);
            choose_variables(ui, "reverse", on.set().variables(), &mut d.variables, numbers);
            // What the first one would use, to show it.
            let known = d.variables.first().and_then(|name| ends_of(on, name, app.tabs.iter().find(|t| t.data == on.id)?));
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                let hint = |n: usize| known.map_or_else(String::new, |k| mimamsa_data::short(k[n]));
                ui.label(ui::field_label("Scale from"));
                number_field(ui, "Lowest value of the scale", &mut d.lowest, &hint(0));
                ui.label(ui::field_label("to"));
                number_field(ui, "Highest value of the scale", &mut d.highest, &hint(1));
            });
            name_for_one(ui, &d.variables, "_reversed", &mut d.name);
            let ready = typed_number("The lowest value", &d.lowest).and_then(|low| Ok((low, typed_number("The highest value", &d.highest)?))).and_then(|(low, high)| {
                if d.variables.is_empty() {
                    return Err("Choose at least one variable.".into());
                }
                Ok(("reverse_variables", arguments(json!({ "data": on.name(), "variables": d.variables, "lowest": low, "highest": high, "name": one(&d.variables, &d.name) }))))
            });
            app.end("Reverse", false, ready);
        });
    }

    pub(super) fn recode_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::RecodeVariables, "replace", format!("Recode variables of {}", on.name()), ui::width::MODAL_LG, |app, ui| {
            let d = &mut app.drafts.derive.recode;
            ui.label("Makes new variables in which some answers become others. The variables themselves stay as they are.");
            ui.add_space(space::S);
            choose_variables(ui, "recode", on.set().variables(), &mut d.variables, |_| true);
            ui.add_space(space::S);
            let mut gone = None;
            const WIDTHS: [f32; 3] = [200.0, 110.0, 190.0];
            ui.horizontal(|ui| {
                for (title, width) in ["These answers", "Become", "Which stands for"].into_iter().zip(WIDTHS) {
                    ui.allocate_ui(egui::vec2(width, ui::ROW), |ui| {
                        ui.set_min_width(width);
                        ui.label(ui::field_label(title));
                    });
                }
            });
            for (i, rule) in d.rules.iter_mut().enumerate() {
                let n = i + 1;
                ui.horizontal(|ui| {
                    ui.add(ui::TextEdit::singleline(&mut rule.from).name(format!("Answers of rule {n}")).hint_text("1, 2 or 18 to 39").desired_width(WIDTHS[0]));
                    ui.add(ui::TextEdit::singleline(&mut rule.to).name(format!("New answer of rule {n}")).hint_text("Missing").desired_width(WIDTHS[1]));
                    ui.add(ui::TextEdit::singleline(&mut rule.label).name(format!("Label of rule {n}")).hint_text("Younger").desired_width(WIDTHS[2]));
                    if ui::row_icon(ui, "x", &format!("Remove rule {n}")).clicked() {
                        gone = Some(i);
                    }
                });
            }
            if let Some(i) = gone {
                d.rules.remove(i);
            }
            if ui.button(ui::icons::with("plus", "Add rule")).clicked() {
                d.rules.push(Rule::default());
            }
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                ui.label(ui::field_label("All other answers"));
                ui::segmented(ui, "All other answers", &mut d.others, &[(Others::Keep, "Stay as they are"), (Others::Missing, "Are missing")]);
            });
            name_for_one(ui, &d.variables, "_recoded", &mut d.name);
            let ready = rules(&d.rules).and_then(|rules| {
                if d.variables.is_empty() {
                    return Err("Choose at least one variable.".into());
                }
                if rules.is_empty() {
                    return Err("Say which answers change.".into());
                }
                Ok(("recode_variables", arguments(json!({ "data": on.name(), "variables": d.variables, "rules": rules, "others": d.others, "name": one(&d.variables, &d.name) }))))
            });
            app.end("Recode", false, ready);
        });
    }

    pub(super) fn combine_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::CombineVariables, "sigma", format!("Combine variables of {}", on.name()), ui::width::MODAL_MD, |app, ui| {
            let d = &mut app.drafts.derive.combine;
            ui.label("Makes one new variable out of several, or out of one and a fixed number.");
            ui.add_space(space::S);
            choose_variables(ui, "combine", on.set().variables(), &mut d.variables, numbers);
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                ui.label(ui::field_label("As their"));
                ui::segments(ui, "Combine as", |s| {
                    for how in Combine::ALL {
                        if s.add(d.how == how, how.name()).clicked() {
                            d.how = how;
                        }
                    }
                });
            });
            let Some((first, others)) = d.variables.split_first() else {
                app.end("Combine", false, Err("Choose at least one variable.".into()));
                return;
            };
            // An average is only made of answers.
            let fixed = match d.how {
                Combine::Average => None,
                Combine::Sum => Some("Plus"),
                Combine::Difference => Some("Less"),
                Combine::Product => Some("Times"),
                Combine::Quotient => Some("Divided by"),
            };
            if let Some(word) = fixed {
                ui.add_space(space::S);
                ui.horizontal(|ui| {
                    ui.label(ui::field_label(word));
                    number_field(ui, "Fixed number", &mut d.number, "A number");
                });
            }
            let number = if fixed.is_some() { typed_number("The fixed number", &d.number) } else { Ok(None) };
            let rest: Vec<String> = others.iter().cloned().chain(number.iter().flatten().map(|n| mimamsa_data::short(*n))).collect();
            match d.how {
                Combine::Sum | Combine::Average if !others.is_empty() => drop(ui.checkbox(&mut d.with_gaps, "Use the answers there are if some are missing")),
                Combine::Difference if !rest.is_empty() => drop(ui.label(ui::hint(format!("{first} less {}", listed(&rest))))),
                Combine::Quotient if !rest.is_empty() => drop(ui.label(ui::hint(format!("{first} divided by {}", listed(&rest))))),
                _ => {}
            }
            heading(ui, "Name of the new variable");
            ui.add(ui::TextEdit::singleline(&mut d.name).name("Name of the new variable").hint_text(d.how.name_for(&d.variables)).desired_width(f32::INFINITY));
            let ready = match number {
                Err(problem) => Err(problem),
                Ok(None) if others.is_empty() => Err(if fixed.is_some() { "Choose another variable, or type a fixed number." } else { "Choose at least two variables." }.into()),
                Ok(number) => {
                    let gaps = d.with_gaps && !others.is_empty() && matches!(d.how, Combine::Sum | Combine::Average);
                    Ok(("combine_variables", arguments(json!({ "data": on.name(), "variables": d.variables, "number": number, "how": d.how, "with_gaps": gaps, "name": or_null(&d.name) }))))
                }
            };
            app.end("Combine", false, ready);
        });
    }

    pub(super) fn dummies_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::MakeDummies, "binary", format!("Make dummy variables in {}", on.name()), ui::width::MODAL_MD, |app, ui| {
            ui.label("Makes a new variable for each answer, which is 1 where that answer was given and 0 elsewhere.");
            ui.add_space(space::S);
            let mut d = std::mem::take(&mut app.drafts.derive.dummies);
            let shape = if d.variable.is_empty() { None } else { app.shape(on.id, &d.variable, &Which::default()) };
            let variables = on.set().variables();
            ui::form_grid(ui, "dummies", |ui| {
                ui.label(ui::field_label("Variable"));
                let id = ui.scope_id().with("dummies");
                if pick_variable(ui, id, "Variable", ui::width::INPUT_MD, variables, &mut d.variable, |_| true) {
                    d.without = None;
                }
                ui.end_row();
                let variable = variables.iter().find(|v| v.variable.name == d.variable).map(|v| &v.variable);
                if let (Some(variable), Some(Shape::Values(tally))) = (variable, shape.as_deref()) {
                    ui.label(ui::field_label("None for"));
                    let shown = d.without.as_ref().map_or_else(|| "Every answer gets one".into(), |v| value_name(variable, v));
                    let field = ui::select("without", "Answer that gets none").selected_text(shown).width(ui::width::INPUT_MD).truncate().show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.without, None, "Every answer gets one");
                        for counted in &tally.values {
                            ui.selectable_value(&mut d.without, Some(counted.value.clone()), value_name(variable, &counted.value));
                        }
                    });
                    field.response.on_hover_text("Leave one out if you want to compare the others with it.");
                    ui.end_row();
                }
            });
            let ready = match shape.as_deref() {
                _ if d.variable.is_empty() => Err("Choose a variable.".into()),
                Some(Shape::Steps(_)) => Err("It has too many different answers. Recode it first.".into()),
                _ => Ok(("make_dummies", arguments(json!({ "data": on.name(), "variable": d.variable, "without": d.without })))),
            };
            app.drafts.derive.dummies = d;
            app.end("Make variables", false, ready);
        });
    }
}

/// The lowest and highest answer to a variable, if they are known.
fn ends_of(on: &Subject, name: &str, tab: &crate::tabs::Tab) -> Option<[f64; 2]> {
    let kept = on.set().variables().iter().find(|v| v.variable.name == name)?;
    let summary = tab.summary(kept)?;
    Some([kept.variable.min.or(summary.min)?, kept.variable.max.or(summary.max)?])
}

/// A field for the new name if there is one new variable, and otherwise what
/// the names will end in.
fn name_for_one(ui: &mut egui::Ui, variables: &[String], ending: &str, name: &mut String) {
    match variables {
        [] => {}
        [one] => {
            heading(ui, "Name of the new variable");
            ui.add(ui::TextEdit::singleline(name).name("Name of the new variable").hint_text(format!("{one}{ending}")).desired_width(f32::INFINITY));
        }
        [first, ..] => {
            ui.add_space(space::S);
            ui.label(ui::hint(format!("The new names end in {ending}, such as {first}{ending}.")));
        }
    }
}

/// The new name, if there is only one new variable.
fn one(variables: &[String], name: &str) -> serde_json::Value {
    if variables.len() == 1 { or_null(name) } else { json!(null) }
}

/// The rules that are filled in. Empty lines don't count.
fn rules(drafts: &[Rule]) -> Result<Vec<Recode>, String> {
    let filled = drafts.iter().filter(|r| !(r.from.trim().is_empty() && r.to.trim().is_empty() && r.label.trim().is_empty()));
    filled
        .map(|rule| {
            let (values, range) = fields::values(&rule.from)?;
            if values.is_empty() && range.is_none() {
                return Err("Say which answers each rule is for.".into());
            }
            let to = Some(rule.to.trim()).filter(|t| !t.is_empty()).map(Value::typed);
            Ok(Recode { values, range, to, label: mimamsa_data::tidy(&rule.label) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_read_from_their_fields() {
        let rule = |from: &str, to: &str, label: &str| Rule { from: from.into(), to: to.into(), label: label.into() };
        let read = rules(&[rule("18 to 39", "1", " Young  people "), rule("", "", ""), rule("99", "", "")]).unwrap();
        assert_eq!(read[0], Recode { values: vec![], range: Some([18.0, 39.0]), to: Some(Value::Number(1.0)), label: "Young people".into() });
        assert_eq!((read.len(), &read[1].values, &read[1].to), (2, &vec![Value::Number(99.0)], &None));
        assert!(rules(&[rule("", "2", "")]).is_err());
    }
}
