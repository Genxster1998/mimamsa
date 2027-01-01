//! Commands for variables.

use mimamsa_data::{Combine, Data, Made, Others, Progress, Recode, Scale, Value, ValueLabel, Variable, count, tidy};
use mimamsa_ui::Picked;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::given;
use crate::app::App;
use crate::command::{Command, Effect};
use crate::jobs::Later;
use crate::project::Kept;

pub(super) fn list() -> Vec<Command> {
    vec![
        Command::new(
            "change_variables",
            "Change variables",
            Effect::Changes,
            "Sets what is known about variables: their names, labels, scales, which values stand for a missing answer, the lowest and highest possible answer, and what values stand for. One call can change many variables, each in its own way.",
            change,
        ),
        Command::new(
            "select_variables",
            "Select variables",
            Effect::Changes,
            "Selects variables in the window, so that the right sidebar shows their details and dialogs start with them.",
            |app, a: SelectVariables| {
                let id = app.chosen(&a.data)?;
                let data = app.answers(id)?;
                let picked = if a.variables.is_empty() { Vec::new() } else { data.find_all(&a.variables)? };
                let tab = app.tab_for(id)?;
                tab.list.reveal(picked.first().copied(), None);
                tab.cells.select_none();
                tab.picked = Picked::these(picked.iter().copied());
                Ok(VariableList { variables: picked.into_iter().map(|v| data.variables[v].clone()).collect() })
            },
        ),
        Command::new("delete_variables", "Delete variables", Effect::Loses, "Removes variables from the data. `undo` brings them back as long as the project stays open.", delete),
        Command::long(
            "reverse_variables",
            "Reverse variables",
            Effect::Changes,
            "Makes new variables in which the scale is turned around, so that on a scale from 1 to 7 a 1 becomes a 7. For questions that ask the opposite of the others.",
            |app, a: ReverseVariables| {
                if let (Some(low), Some(high)) = (a.lowest, a.highest)
                    && low >= high
                {
                    return Err("The highest value has to be above the lowest.".into());
                }
                let id = app.chosen(&a.data)?;
                let places = app.answers(id)?.find_numbers(&needed(a.variables)?)?;
                only_one(a.name.as_deref(), places.len())?;
                let work = move |data: &Data, at: usize| {
                    let ends = if a.lowest.is_none() && a.highest.is_none() { None } else { data.ends(at).map(|[low, high]| [a.lowest.unwrap_or(low), a.highest.unwrap_or(high)]) };
                    Ok(vec![data.reversed(at, ends, a.name.as_deref())?])
                };
                app.make(id, places, "Reverse", work)
            },
        ),
        Command::long(
            "recode_variables",
            "Recode variables",
            Effect::Changes,
            "Makes new variables in which answers get new values, such as ages that become age groups. The first rule that fits an answer counts.",
            |app, a: RecodeVariables| {
                let id = app.chosen(&a.data)?;
                let places = app.answers(id)?.find_all(&needed(a.variables)?)?;
                only_one(a.name.as_deref(), places.len())?;
                app.make(id, places, "Recode", move |data, at| Ok(vec![data.recoded(at, &a.rules, a.others, a.name.as_deref())?]))
            },
        ),
        Command::long(
            "combine_variables",
            "Combine variables",
            Effect::Changes,
            "Makes one new variable from several, such as the average of all questions about trust, or from one and a fixed number, such as an income divided by 1000.",
            |app, a: CombineVariables| {
                let id = app.chosen(&a.data)?;
                let places = app.answers(id)?.find_numbers(&needed(a.variables)?)?;
                let all = places.clone();
                // Only the first one starts the work, which is for all of them.
                app.make(id, vec![places[0]], "Combine", move |data, _| Ok(vec![data.combined(&all, a.number, a.how, a.with_gaps, a.name.as_deref())?]))
            },
        ),
        Command::long(
            "make_dummies",
            "Make dummy variables",
            Effect::Changes,
            "Makes a variable of 0 and 1 for each different answer to a categorical variable, such as one for each region. Methods that need numbers can use those.",
            |app, a: MakeDummies| {
                let id = app.chosen(&a.data)?;
                let at = app.answers(id)?.find(&a.variable)?;
                app.make(id, vec![at], "Make dummies from", move |data, at| data.dummies(at, a.without.as_ref()))
            },
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct ChangeVariables {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// What to change.
    changes: Vec<Change>,
}

/// What is to change about one or more variables. Whatever is left out stays as it is.
#[derive(Deserialize, JsonSchema)]
struct Change {
    /// The names of the variables.
    variables: Vec<String>,
    /// A new name. Only for a single variable.
    #[serde(default)]
    name: Option<String>,
    /// What it asks or measures, in full.
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    scale: Option<Scale>,
    /// All values that stand for a missing answer, such as [-99]. An empty list for none.
    #[serde(default)]
    missing: Option<Vec<Value>>,
    /// All numbers from the first to the second also stand for a missing answer. `null` for none.
    #[serde(default, deserialize_with = "given")]
    #[schemars(with = "Option<[f64; 2]>")]
    missing_range: Option<Option<[f64; 2]>>,
    /// The lowest value that can be answered. `null` goes back to the lowest answer given.
    #[serde(default, deserialize_with = "given")]
    #[schemars(with = "Option<f64>")]
    min: Option<Option<f64>>,
    /// The highest value that can be answered. `null` goes back to the highest answer given.
    #[serde(default, deserialize_with = "given")]
    #[schemars(with = "Option<f64>")]
    max: Option<Option<f64>>,
    /// What all of its values stand for. An empty list for none.
    #[serde(default)]
    labels: Option<Vec<ValueLabel>>,
}

#[derive(Deserialize, JsonSchema)]
struct SelectVariables {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to select. An empty list for none.
    variables: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct DeleteVariables {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to delete.
    variables: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ReverseVariables {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to reverse.
    variables: Vec<String>,
    /// The lowest value of the scale. What the variable says about itself, or else the lowest answer given, if left out.
    #[serde(default)]
    lowest: Option<f64>,
    /// The highest value of the scale.
    #[serde(default)]
    highest: Option<f64>,
    /// What to call the new variable, if it is only one. Otherwise its name ends in `_reversed`.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct RecodeVariables {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to recode, all by the same rules.
    variables: Vec<String>,
    /// Which answers become which new one.
    rules: Vec<Recode>,
    /// What becomes of the answers that no rule names.
    #[serde(default)]
    others: Others,
    /// What to call the new variable, if it is only one. Otherwise its name ends in `_recoded`.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct CombineVariables {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to combine. For a difference or a quotient their order counts. One is enough with a `number`.
    variables: Vec<String>,
    /// A fixed number that comes after the variables: it is added, subtracted, or what they are multiplied or divided by. Not for averages.
    #[serde(default)]
    number: Option<f64>,
    /// How they become one.
    how: Combine,
    /// Uses the answers there are if some are missing. Without it, one missing answer leaves the result empty. Only for sums and averages.
    #[serde(default)]
    with_gaps: bool,
    /// What to call the new variable.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct MakeDummies {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variable whose answers get a new variable each.
    variable: String,
    /// The answer that gets none, as the others are compared with it.
    #[serde(default)]
    without: Option<Value>,
}

/// Variables as they are now.
#[derive(Serialize, JsonSchema)]
pub(super) struct VariableList {
    pub variables: Vec<Variable>,
}

/// An empty list means all variables to some commands. Not to these.
fn needed(variables: Vec<String>) -> Result<Vec<String>, String> {
    if variables.is_empty() { Err("Say which variables.".into()) } else { Ok(variables) }
}

fn only_one(name: Option<&str>, variables: usize) -> Result<(), String> {
    if name.is_some() && variables > 1 { Err("One name can't be given to several new variables. Leave it out, and each gets its own.".into()) } else { Ok(()) }
}

fn change(app: &mut App, a: ChangeVariables) -> Result<VariableList, String> {
    let id = app.chosen(&a.data)?;
    let names: Vec<&String> = a.changes.iter().flat_map(|c| &c.variables).collect();
    let what = match names.as_slice() {
        [] => return Err("Say which variables to change.".into()),
        [one] => format!("Change {one}"),
        many => format!("Change {}", count(many.len(), "variable", "variables")),
    };
    let mut renamed: Vec<(String, String)> = Vec::new();
    let changed = app.project_mut()?.change(what, |d| {
        let (variables, groups) = d.answers_mut(id)?;
        let mut changed: Vec<usize> = Vec::new();
        let first = renamed.len();
        for change in &a.changes {
            if change.variables.is_empty() {
                return Err("Say which variables to change.".into());
            }
            if change.name.is_some() && change.variables.len() > 1 {
                return Err("Variables can't share a name. Rename them one by one.".into());
            }
            for name in &change.variables {
                let at = variables.iter().position(|k| k.variable.name == *name).ok_or_else(|| format!("There is no variable `{name}`."))?;
                if let Some(new) = change.name.as_deref().map(tidy) {
                    if new.is_empty() {
                        return Err(format!("Give {name} a name."));
                    }
                    if variables.iter().enumerate().any(|(i, k)| i != at && k.variable.name == new) {
                        return Err(format!("There is already a variable called {new}. Choose another name."));
                    }
                    for condition in groups.iter_mut().flat_map(|g| &mut g.conditions).filter(|c| c.variable == *name) {
                        condition.variable.clone_from(&new);
                    }
                    renamed.push((name.clone(), new.clone()));
                    variables[at].variable.name = new;
                }
                apply(change, &mut variables[at].variable)?;
                if !changed.contains(&at) {
                    changed.push(at);
                }
            }
        }
        let changed = changed.into_iter().map(|at| variables[at].variable.clone()).collect::<Vec<_>>();
        for set in d.models.iter_mut().filter(|m| m.data == Some(id)) {
            renamed[first..].iter().for_each(|(old, new)| set.model.rename_variable(old, new));
        }
        Ok(changed)
    })?;
    if let Some(tab) = app.tabs.iter_mut().find(|t| t.data == id) {
        for (old, new) in renamed {
            tab.filter.iter_mut().filter(|c| c.variable == old).for_each(|c| c.variable.clone_from(&new));
            tab.sort.iter_mut().filter(|s| s.variable == old).for_each(|s| s.variable.clone_from(&new));
            tab.asked.variables.iter_mut().filter(|v| **v == old).for_each(|v| v.clone_from(&new));
        }
    }
    Ok(VariableList { variables: changed })
}

fn apply(change: &Change, v: &mut Variable) -> Result<(), String> {
    if let Some(label) = &change.label {
        v.label = tidy(label);
    }
    if let Some(scale) = change.scale {
        v.scale = scale;
    }
    if let Some(missing) = &change.missing {
        v.missing = missing.clone();
    }
    if let Some(range) = change.missing_range {
        v.missing_range = range.map(|[a, b]| [a.min(b), a.max(b)]);
    }
    if let Some(min) = change.min {
        v.min = min;
    }
    if let Some(max) = change.max {
        v.max = max;
    }
    if let (Some(low), Some(high)) = (v.min, v.max)
        && low >= high
    {
        return Err(format!("The highest value of {} has to be above the lowest.", v.name));
    }
    if let Some(labels) = &change.labels {
        for (i, l) in labels.iter().enumerate() {
            if labels[..i].iter().any(|other| other.value == l.value) {
                return Err(format!("The value {} of {} has two labels.", l.value, v.name));
            }
        }
        v.labels = labels.iter().filter(|l| !l.label.trim().is_empty()).cloned().collect();
    }
    Ok(())
}

fn delete(app: &mut App, a: DeleteVariables) -> Result<VariableList, String> {
    let id = app.chosen(&a.data)?;
    app.answers(id)?.find_all(&needed(a.variables.clone())?)?;
    let what = if let [one] = a.variables.as_slice() { format!("Delete {one}") } else { format!("Delete {}", count(a.variables.len(), "variable", "variables")) };
    let left = app.project_mut()?.change(what, |d| {
        let (variables, groups) = d.answers_mut(id)?;
        if let Some((group, name)) = groups.iter().find_map(|g| Some((g, g.conditions.iter().map(|c| &c.variable).find(|v| a.variables.contains(v))?))) {
            return Err(format!("The group {} needs {name}. Delete the group first.", group.name));
        }
        variables.retain(|k| !a.variables.contains(&k.variable.name));
        if variables.is_empty() {
            return Err("At least one variable has to stay. To get rid of all of them, delete the data.".into());
        }
        Ok(variables.iter().map(|k| k.variable.clone()).collect())
    })?;
    if let Some(tab) = app.tabs.iter_mut().find(|t| t.data == id) {
        tab.picked = Picked::default();
        tab.cells.select_none();
        tab.asked.variables.retain(|v| !a.variables.contains(v));
    }
    Ok(VariableList { variables: left })
}

impl App {
    /// Makes new variables from each of these, and adds them to the data.
    fn make(&mut self, id: u64, from: Vec<usize>, what: &str, work: impl Fn(&Data, usize) -> Result<Vec<Made>, String> + Send + 'static) -> Result<Later<VariableList>, String> {
        let data = self.answers(id)?;
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let names: Vec<&str> = from.iter().map(|&v| data.variables[v].name.as_str()).collect();
        let what = format!("{what} {}", mimamsa_data::listed(&names));
        let cells = data.rows * from.len() * 4;
        let title = what.clone();
        let work = move |progress: &Progress| {
            progress.begin(from.len() as u64 + 1);
            // Those made already take their names, too.
            let mut all = (*data).clone();
            let start = all.variables.len();
            for at in from {
                progress.check()?;
                for made in work(&all, at)? {
                    all.variables.push(made.variable);
                    all.columns.push(made.column);
                }
                progress.add(1);
            }
            files.save(all.variables.split_off(start), &all.columns[start..])
        };
        self.start(title, cells, work, move |app, kept| {
            let (first, new) = app.project_in(&folder)?.change(what, |d| {
                let (variables, _) = d.answers_mut(id)?;
                // Something else may have taken a name while this was made.
                if let Some(taken) = kept.iter().find(|k| variables.iter().any(|v| v.variable.name == k.variable.name)) {
                    return Err(format!("There is already a variable called {}. Choose another name.", taken.variable.name));
                }
                variables.extend(kept.iter().cloned());
                Ok((variables.len() - kept.len(), kept))
            })?;
            app.show_new(id, first, &new)?;
            Ok(VariableList { variables: new.into_iter().map(|k| k.variable).collect() })
        })
    }

    /// Selects variables that were just made and brings them into view.
    pub(crate) fn show_new(&mut self, id: u64, first: usize, new: &[Kept]) -> Result<(), String> {
        let tab = self.tab_for(id)?;
        tab.picked = Picked::these(first..first + new.len());
        tab.list.reveal(Some(first + new.len() - 1), None);
        tab.cells.select_none();
        tab.cells.reveal(None, Some(first + new.len()));
        Ok(())
    }
}
