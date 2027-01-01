//! What comes of results and goes into the data: who is in which segment, and
//! the scores that a model with higher-order constructs needs for its second
//! stage.

use mimamsa_data::{Column, Condition, Group, Progress, Scale, Test, Value, ValueLabel, Variable, listed};
use mimamsa_model::{Ends, Kind, Model};
use mimamsa_stats::{Plan, Pls, Units, estimate, scores};
use serde::Serialize;

use crate::app::App;
use crate::jobs::Later;
use crate::project::{Calculation, Kept, MATRIX};
use crate::results::{Source, as_variables, sampled, starts_fit};
use crate::tabs::Page;

/// Adds new variables to those there are, unless one of their names was taken
/// in the meantime. Gives the place of the first one.
pub(crate) fn add_variables(all: &mut Vec<Kept>, new: &[Kept]) -> Result<usize, String> {
    if let Some(taken) = new.iter().find(|k| all.iter().any(|v| v.variable.name == k.variable.name)) {
        return Err(format!("There is already a variable called {}.", taken.variable.name));
    }
    all.extend(new.iter().cloned());
    Ok(all.len() - new.len())
}

impl App {
    /// Adds who is in which segment to the data that results are of, and a
    /// group for each segment.
    pub(crate) fn add_segments<O: Serialize + 'static>(&mut self, result: u64, count: Option<usize>, done: fn(Variable, Vec<String>) -> O) -> Result<Later<O>, String> {
        let set = self.result(result)?.clone();
        let report = self.report_of(result)?;
        let counts: Vec<String> = report.segments.iter().map(|s| s.count.to_string()).collect();
        let found = match (report.segments.as_slice(), count) {
            ([], _) => return Err("These results have no segments. Look for some with FIMIX-PLS or PLS-POS first.".into()),
            (all, Some(n)) => all.iter().find(|s| s.count == n).ok_or_else(|| format!("There is no solution with {n} segments. There are some with {}.", listed(&counts)))?,
            ([one], None) => one,
            (_, None) => return Err(format!("Say how many segments you want: {}.", counts.join(", "))),
        }
        .clone();
        let data = self.answers(set.data).map_err(|e| if self.set(set.data).is_ok() { e } else { "The data of these results isn't in the project any more.".into() })?;
        let (id, rows) = (set.data, data.rows);
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let of = self.set(id)?;
        let n = found.count;
        let names = |again: &str| (format!("Segment of {n}{again}"), (1..=n).map(|i| format!("Segment {i} of {n}{again}")).collect::<Vec<_>>());
        let free = |(name, groups): &(String, Vec<String>)| !of.variables().iter().any(|v| v.variable.name == *name) && !of.groups().iter().any(|g| groups.contains(&g.name));
        let (name, groups) = std::iter::once(names("")).chain((2..).map(|i| names(&format!(" ({i})")))).find(free).unwrap_or_default();
        let value = |i: usize| Value::Number(i as f64 + 1.0);
        let labels = groups.iter().enumerate().map(|(i, _)| ValueLabel { value: value(i), label: format!("Segment {}", i + 1) }).collect();
        let new = Variable { label: format!("Segments of {}", set.name), scale: Scale::Categorical, labels, made: format!("From {}", set.name), ..Variable::new(name.clone()) };
        let condition = |i: usize| Condition { variable: name.clone(), test: Test::Is, values: vec![value(i)] };
        let groups: Vec<Group> = groups.into_iter().enumerate().map(|(i, name)| Group { name, conditions: vec![condition(i)] }).collect();
        let work = move |_: &Progress| files.save(vec![new], &[Column::from_numbers(&found.numbers(rows))]);
        self.start("Adding segments to the data", rows, work, move |app, kept: Vec<Kept>| {
            let first = app.project_in(&folder)?.change("Add segments", |d| {
                let (variables, all) = d.answers_mut(id)?;
                let first = add_variables(variables, &kept)?;
                all.extend(groups.iter().cloned());
                Ok(first)
            })?;
            app.show_data(id, Some(Page::Variables))?;
            app.show_new(id, first, &kept)?;
            let variable = kept.into_iter().next().ok_or("Nothing was saved.")?.variable;
            Ok(done(variable, groups.into_iter().map(|g| g.name).collect()))
        })
    }

    /// Makes the models of two stages from one with constructs of higher order.
    /// The scores that the second one needs are worked out from the first, and
    /// become variables of the data.
    pub(crate) fn make_stages<O: Serialize + 'static>(
        &mut self,
        model: u64,
        asked: Option<String>,
        embedded: bool,
        pls: Pls,
        done: fn(&mut App, u64, Vec<Ends>) -> Result<O, String>,
    ) -> Result<Later<O>, String> {
        let set = self.model(model)?.clone();
        if set.model.kind != Kind::PlsSem {
            return Err("Two stages are for PLS-SEM models.".into());
        }
        self.complete(&set)?;
        // In the embedded approach, the whole model is the first stage.
        let first = if embedded { set.model.clone() } else { set.model.first_stage()? };
        starts_fit(&first, &pls)?;
        set.model.second_stage(&str::to_string, embedded)?;
        let higher = set.model.higher();
        let parts: Vec<String> = higher.iter().flat_map(|(_, lower)| lower.clone()).collect();
        let wanted = |name: &String| if embedded { !higher.iter().any(|(whole, _)| whole == name) } else { parts.contains(name) };
        let constructs: Vec<String> = set.model.constructs.iter().map(|c| c.name.clone()).filter(wanted).collect();
        let id = set.data.ok_or("The model has no data. Choose the data it is for first.")?;
        if self.set(id)?.is_matrix() {
            return Err(MATRIX.into());
        }
        let data = self.answers(id)?;
        let plan = Plan::new(&first)?;
        let project = self.project_mut()?;
        if let Some(name) = asked.as_ref().filter(|n| !n.trim().is_empty()) {
            project.document.new_model_name(Some(name), "")?;
        }
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let cells = data.rows.saturating_mul(plan.variables.len()) * 2;
        let left_out = set.model.paths_of_parts();
        let (title, whole) = (format!("Making two stages of {}", set.name), set.model.clone());
        let made = format!("From the first stage of {}", set.name);
        let plan_names = plan.names.clone();
        let work = move |progress: &Progress| -> Result<(Vec<Kept>, Model), String> {
            let how = Calculation { pls: Pls { units: Units::Standardized, consistent: false, ..pls }, ..Calculation::default() };
            let sample = sampled(&plan.variables, &Source::Rows(data.clone()), &how, progress)?;
            let all = scores(&plan, &sample, Units::Standardized, &estimate(&plan, &sample, &how.pls)?)?;
            let some = plan_names.iter().zip(all).filter(|(name, _)| constructs.contains(name));
            let (new, columns) = as_variables(&data, sample.used().ok_or(MATRIX)?, some, &made, progress)?;
            let names: Vec<(String, String)> = plan_names.iter().filter(|n| constructs.contains(n)).cloned().zip(new.iter().map(|v| v.name.clone())).collect();
            let score = |name: &str| names.iter().find(|(c, _)| c == name).map_or_else(|| name.to_string(), |(_, v)| v.clone());
            let mut second = whole.second_stage(&score, embedded)?;
            second.arrange();
            Ok((files.save(new, &columns)?, second))
        };
        self.start(title, cells, work, move |app, (kept, second)| {
            let new = app.project_in(&folder)?.change(format!("Make two stages of {}", set.name), |d| {
                add_variables(d.answers_mut(id)?.0, &kept)?;
                if !embedded {
                    let name = d.new_model_name(None, &format!("{}, stage 1", set.name))?;
                    let mut first = first;
                    first.arrange();
                    d.add_model(name, Some(id), first);
                }
                let name = d.new_model_name(asked.as_deref(), &format!("{}, stage 2", set.name))?;
                Ok(d.add_model(name, Some(id), second))
            })?;
            app.show_model(new)?;
            done(app, new, left_out)
        })
    }
}
