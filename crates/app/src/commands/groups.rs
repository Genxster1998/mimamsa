//! Commands for groups of rows.

use mimamsa_data::{Condition, Group, Progress, count, matching, tidy};
use mimamsa_ui::Picked;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::data::OneData;
use crate::app::App;
use crate::command::{Command, Effect};
use crate::jobs::Later;

pub(super) fn list() -> Vec<Command> {
    vec![
        Command::long("list_groups", "List groups", Effect::Reads, "Lists the groups of some data, with their conditions and how many rows each has.", |app, a: OneData| {
            let id = app.chosen(&a.data)?;
            app.groups(id)
        }),
        Command::long(
            "add_group",
            "Add a group",
            Effect::Changes,
            "Adds a group: the rows that have something in common, such as all new customers. Analyses can then be run for it and compared with other groups.",
            |app, a: AddGroup| {
                let id = app.chosen(&a.data)?;
                app.set_group(id, None, a.name, a.conditions)
            },
        ),
        Command::long("change_group", "Change a group", Effect::Changes, "Changes the name or the conditions of a group.", |app, a: ChangeGroup| {
            let id = app.chosen(&a.data)?;
            let old = app.set(id)?.groups().iter().find(|g| g.name == a.group).cloned().ok_or_else(|| format!("There is no group called {}.", a.group))?;
            app.set_group(id, Some(a.group), a.new_name.unwrap_or(old.name), a.conditions.unwrap_or(old.conditions))
        }),
        Command::long(
            "make_groups",
            "Make groups from variables",
            Effect::Changes,
            "Makes a group for each different answer to a variable, or for each combination of the answers to several, such as one for every region.",
            make_groups,
        ),
        Command::new(
            "delete_groups",
            "Delete groups",
            Effect::Loses,
            "Deletes groups. Their rows stay in the data. `undo` brings the groups back as long as the project stays open.",
            |app, a: DeleteGroups| {
                let id = app.chosen(&a.data)?;
                let what = if let [one] = a.groups.as_slice() { format!("Delete the group {one}") } else { format!("Delete {}", count(a.groups.len(), "group", "groups")) };
                let left = app.project_mut()?.change(what, |d| {
                    let (_, groups) = d.answers_mut(id)?;
                    if let Some(unknown) = a.groups.iter().find(|name| !groups.iter().any(|g| g.name == **name)) {
                        return Err(format!("There is no group called {unknown}."));
                    }
                    groups.retain(|g| !a.groups.contains(&g.name));
                    Ok(groups.iter().map(|g| g.name.clone()).collect())
                })?;
                let tab = app.tab_for(id)?;
                tab.group = Picked::default();
                // Pages that showed one of them go back to all rows.
                for which in [&mut tab.asked.which, &mut tab.summaries.which] {
                    if which.group.as_ref().is_some_and(|g| a.groups.contains(g)) {
                        which.group = None;
                    }
                }
                Ok(GroupNames { groups: left })
            },
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct AddGroup {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// What to call the group.
    name: String,
    /// Rows for which all of these hold belong to it.
    conditions: Vec<Condition>,
}

#[derive(Deserialize, JsonSchema)]
struct ChangeGroup {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The group's name now.
    group: String,
    /// The name it gets. It stays the same if left out.
    #[serde(default)]
    new_name: Option<String>,
    /// All conditions it gets, in place of the old ones. They stay the same if left out.
    #[serde(default)]
    conditions: Option<Vec<Condition>>,
}

#[derive(Deserialize, JsonSchema)]
struct MakeGroups {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables whose answers make the groups.
    variables: Vec<String>,
    /// Leaves out groups with fewer rows than this.
    #[serde(default)]
    at_least: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct DeleteGroups {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The names of the groups to delete.
    groups: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct GroupNames {
    /// The groups that are left.
    groups: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Groups {
    groups: Vec<GroupStatus>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct GroupStatus {
    name: String,
    conditions: Vec<Condition>,
    /// The conditions as a sentence.
    in_words: String,
    /// How many rows it has.
    rows: usize,
}

impl App {
    fn groups(&mut self, id: u64) -> Result<Later<Groups>, String> {
        let data = self.answers(id)?;
        let groups = self.set(id)?.groups().to_vec();
        let cells = data.rows * groups.iter().map(|g| g.conditions.len()).sum::<usize>();
        let work = move |progress: &Progress| {
            let status = |g: Group| -> Result<GroupStatus, String> {
                let rows = matching(&data, &g.conditions, progress)?.len();
                let words: Vec<String> = g.conditions.iter().map(|c| c.in_words(data.find(&c.variable).ok().map(|v| &data.variables[v]))).collect();
                Ok(GroupStatus { name: g.name, conditions: g.conditions, in_words: words.join(" and "), rows })
            };
            Ok(Groups { groups: groups.into_iter().map(status).collect::<Result<_, _>>()? })
        };
        self.start("Counting the rows of each group", cells, work, |_, g| Ok(g))
    }

    /// Adds a group, or changes the one of this name.
    fn set_group(&mut self, id: u64, old: Option<String>, name: String, conditions: Vec<Condition>) -> Result<Later<GroupStatus>, String> {
        let name = tidy(&name);
        if name.is_empty() {
            return Err("Give the group a name.".into());
        }
        if conditions.is_empty() {
            return Err("Say which rows belong to the group.".into());
        }
        if self.set(id)?.groups().iter().any(|g| g.name == name && old.as_ref() != Some(&name)) {
            return Err(format!("There is already a group called {name}. Choose another name."));
        }
        let data = self.answers(id)?;
        let folder = self.project_mut()?.folder().to_path_buf();
        let (cells, wanted) = (data.rows * conditions.len(), conditions.clone());
        let work = move |progress: &Progress| Ok(matching(&data, &wanted, progress)?.len());
        self.start("Counting the rows", cells, work, move |app, rows| {
            if rows == 0 {
                return Err("No row fits these conditions. The group would be empty.".into());
            }
            let group = Group { name: name.clone(), conditions };
            let what = old.as_ref().map_or_else(|| format!("Add the group {name}"), |old| format!("Change the group {old}"));
            app.project_in(&folder)?.change(what, |d| {
                let (_, groups) = d.answers_mut(id)?;
                match old.as_ref().and_then(|old| groups.iter().position(|g| g.name == *old)) {
                    Some(at) => groups[at] = group.clone(),
                    None => groups.push(group.clone()),
                }
                Ok(())
            })?;
            let at = app.set(id)?.groups().iter().position(|g| g.name == name);
            let tab = app.tab_for(id)?;
            for which in [&mut tab.asked.which, &mut tab.summaries.which] {
                if which.group.is_some() && which.group == old {
                    which.group = Some(name.clone());
                }
            }
            if let Some(at) = at {
                tab.group = Picked::one(at);
                tab.groups.reveal(Some(at), None);
            }
            let data = app.answers(id)?;
            let words: Vec<String> = group.conditions.iter().map(|c| c.in_words(data.find(&c.variable).ok().map(|v| &data.variables[v]))).collect();
            Ok(GroupStatus { name: group.name, conditions: group.conditions, in_words: words.join(" and "), rows })
        })
    }
}

fn make_groups(app: &mut App, a: MakeGroups) -> Result<Later<Groups>, String> {
    let id = app.chosen(&a.data)?;
    if a.variables.is_empty() {
        return Err("Say which variables to make groups from.".into());
    }
    let data = app.answers(id)?;
    let places = data.find_all(&a.variables)?;
    let folder = app.project_mut()?.folder().to_path_buf();
    let cells = data.rows * places.len() * 4;
    let of = data.clone();
    app.start(
        "Making groups",
        cells,
        move |_| of.groups_from(&places, a.at_least.unwrap_or(1)),
        move |app, found| {
            let what = format!("Make groups from {}", mimamsa_data::listed(&a.variables));
            let (first, added) = app.project_in(&folder)?.change(what, |d| {
                let (_, groups) = d.answers_mut(id)?;
                // Those that are there already aren't made twice.
                let new: Vec<(Group, usize)> = found.into_iter().filter(|(g, _)| !groups.iter().any(|old| old.name == g.name)).collect();
                if new.is_empty() {
                    return Err("These groups are there already.".into());
                }
                groups.extend(new.iter().map(|(g, _)| g.clone()));
                Ok((groups.len() - new.len(), new))
            })?;
            let tab = app.tab_for(id)?;
            tab.group = Picked::these(first..first + added.len());
            tab.groups.reveal(Some(first), None);
            let status = |(g, rows): (Group, usize)| {
                let words: Vec<String> = g.conditions.iter().map(|c| c.in_words(data.find(&c.variable).ok().map(|v| &data.variables[v]))).collect();
                GroupStatus { name: g.name, in_words: words.join(" and "), conditions: g.conditions, rows }
            };
            Ok(Groups { groups: added.into_iter().map(status).collect() })
        },
    )
}
