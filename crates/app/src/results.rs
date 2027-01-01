//! Results: calculating them, and how those that are open are looked at.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use mimamsa_data::{Column, Condition, Data, Matrix, Progress, Rows, Scale, Variable, matching};
use mimamsa_model::{Kind, Model, Point};
use mimamsa_report::{About, Arrangement, Chosen, Grouped, Report, Table, bootstrap_report, cb_bootstrap_report, cbsem_report, compared, pls_report, side_by_side};
use mimamsa_stats::{Layout, Plan, Pls, Sample, Scheme, Units, bootstrap, bootstrap_cb, estimate, estimate_cb, explained_by, factor_scores, fit, mean_scores, scores};
use mimamsa_ui::GridState;
use serde::Serialize;

use crate::analysis::{self, Analysis, Method, any_seed};
use crate::app::{App, Front};
use crate::jobs::Later;
use crate::procedures;
use crate::project::{Calculation, Kept, MATRIX, ModelSet, NO_RESULT, ResultSet};
use crate::settings::View;
use crate::stages::add_variables;
use crate::tabs::{Page, Which};
use crate::together::{self, Together};

/// What the model with its results is called among the sections.
pub const MODEL: &str = "Model";
/// What a section's charts are called among its tables.
pub const CHARTS: &str = "Charts";
/// More decimals than this aren't shown.
pub const DECIMALS: u8 = 8;

/// Why nothing about rows can be taken from a comparison.
pub const COMPARISON: &str = "These are other results side by side. Open one of them by itself first.";
/// More results than this can't be read side by side.
const MOST_COMPARED: usize = 8;

/// Which table of results: of which group, if it isn't of all of them side by
/// side, in which section, and which of its tables. All by their places.
pub type TablePlace = (Option<usize>, usize, usize);

/// A table as someone wants to see it.
pub struct Arranged {
    pub how: Arrangement,
    pub table: Arc<Table>,
}

/// Results that are open.
pub struct Binder {
    pub result: u64,
    /// Which of several groups is shown, by its place. Without one, all of them
    /// side by side.
    pub group: Option<usize>,
    /// The section that is shown, by its place. Without one, it is the model.
    pub section: Option<usize>,
    /// Which of its tables is shown. After them come its charts.
    pub page: usize,
    /// What is written on the model.
    pub chosen: Chosen,
    /// How the model is looked at. All of it, until someone moves it.
    pub fit: bool,
    pub zoom: f32,
    pub centre: Point,
    /// The tables that someone sorted, filtered or hid columns of.
    pub arranged: HashMap<TablePlace, Arranged>,
    pub(crate) grid: GridState,
}

impl Binder {
    fn new(result: u64) -> Self {
        Self { result, group: None, section: None, page: 0, chosen: Chosen::FIRST, fit: true, zoom: 1.0, centre: Point::default(), arranged: HashMap::new(), grid: GridState::default() }
    }

    /// Turns to another page.
    pub(crate) fn turn(&mut self, section: Option<usize>, page: usize) {
        if (self.section, self.page) != (section, page) {
            (self.section, self.page) = (section, page);
            self.grid = GridState::default();
        }
    }

    /// The table that is shown, unless it is the model or a chart.
    pub(crate) fn place(&self) -> Option<TablePlace> {
        Some((self.group, self.section?, self.page))
    }

    /// How the table that is shown is arranged, if it is.
    pub(crate) fn arranged_now(&self) -> Option<&Arranged> {
        self.arranged.get(&self.place()?)
    }

    /// Arranges a table of these results. It has to fit.
    pub(crate) fn arrange(&mut self, place: TablePlace, table: &Table, how: Arrangement) {
        if self.place() == Some(place) {
            // Other cells stand where the selected ones were.
            self.grid.select_none();
            if self.arranged.get(&place).is_some_and(|a| a.how.hidden_columns == how.hidden_columns) {
                self.grid.to_top();
            }
        }
        if how.is_none() {
            self.arranged.remove(&place);
        } else {
            self.arranged.insert(place, Arranged { table: Arc::new(table.arranged(&how)), how });
        }
    }
}

/// A report as its tables are arranged in the window.
fn as_arranged(report: &Report, arranged: &HashMap<TablePlace, Arranged>) -> Report {
    let mut report = report.clone();
    for ((group, section, page), one) in arranged {
        let of = match group {
            None => Some(&mut report),
            Some(g) => report.groups.get_mut(*g).map(|g| Arc::make_mut(&mut g.report)),
        };
        if let Some(table) = of.and_then(|r| r.sections.get_mut(*section)).and_then(|s| s.tables.get_mut(*page)) {
            *table = Table::clone(&one.table);
        }
    }
    report
}

/// What a model is calculated from.
pub(crate) enum Source {
    Rows(Arc<Data>),
    Matrix(Arc<Matrix>),
}

/// What has to be worked out for a model.
enum Task {
    Pls(Plan),
    CbSem(Layout),
    /// What builds on a PLS-SEM model.
    More(Method),
    /// What builds on a CB-SEM model.
    Together(Together),
}

impl Task {
    /// `other` is the model that this one is compared with.
    fn new(model: &Model, other: Option<&Model>, how: &Calculation) -> Result<Self, String> {
        match (&how.cbsem, &how.analysis) {
            (cb, Some(analysis)) if analysis.is_covariance_based() => Together::new(model, other, &cb.clone().unwrap_or_default(), analysis).map(Self::Together),
            (_, Some(_)) => Method::new(model, other).map(Self::More),
            (Some(cb), _) => Layout::new(model, cb).map(Self::CbSem),
            (None, _) => Plan::new(model).map(Self::Pls),
        }
    }

    fn variables(&self) -> &[String] {
        match self {
            Self::Pls(plan) => &plan.variables,
            Self::CbSem(layout) => &layout.variables,
            Self::More(method) => &method.variables,
            Self::Together(together) => together.variables(),
        }
    }

    /// The answers that it is made from.
    fn sample(&self, source: &Source, how: &Calculation, progress: &Progress) -> Result<Sample, String> {
        if let Self::CbSem(layout) = self { sampled_cb(layout, source, how, progress) } else { sampled(self.variables(), source, how, progress) }
    }

    /// Those that get scores.
    fn constructs(&self) -> &[String] {
        match self {
            Self::Pls(plan) => &plan.names,
            // Products come after the constructs of the model itself.
            Self::CbSem(layout) => &layout.names[..(0..layout.constructs).take_while(|c| !layout.is_product(*c)).count()],
            Self::More(method) => &method.plans[0].names,
            Self::Together(_) => &[],
        }
    }
}

/// Work on a whole number of cells, or as much as there can be.
fn cells(rows: usize, how: &Calculation, variables: usize) -> usize {
    let once = rows.saturating_mul(variables);
    if let Some(analysis) = &how.analysis {
        return if analysis.is_short() { once.saturating_mul(20) } else { usize::MAX };
    }
    let Some(b) = &how.bootstrap else { return once };
    let times = if b.interval == mimamsa_stats::Interval::Studentized { 50 } else { 1 };
    once.max((rows.max(200) * variables).saturating_mul(b.samples as usize * times) / 100)
}

impl App {
    pub fn result(&self, id: u64) -> Result<&ResultSet, String> {
        self.project.as_ref().and_then(|p| p.document.result(id)).ok_or_else(|| NO_RESULT.into())
    }

    /// What was calculated, in full.
    pub(crate) fn report_of(&mut self, id: u64) -> Result<Arc<Report>, String> {
        self.project_mut()?.report(id)
    }

    /// What is shown of them: one of several groups, or else all there is.
    pub(crate) fn shown_report(&mut self, id: u64) -> Result<Arc<Report>, String> {
        let group = self.binders.iter().find(|b| b.result == id).and_then(|b| b.group);
        let report = self.report_of(id)?;
        Ok(group.and_then(|g| report.groups.get(g)).map_or_else(|| report.clone(), |g| g.report.clone()))
    }

    /// Turns to one of several groups, or to all of them side by side. Stays at
    /// the same part, if that is there, too.
    pub(crate) fn turn_to_group(&mut self, id: u64, name: Option<&str>) -> Result<(), String> {
        let whole = self.report_of(id)?;
        let group = name.map(|name| group_in(&whole, name)).transpose()?;
        let before = self.shown_report(id)?;
        let after = group.map_or_else(|| whole.clone(), |g| whole.groups[g].report.clone());
        let binder = self.binder_for(id)?;
        let title = binder.section.and_then(|s| before.sections.get(s)).map(|s| &s.title);
        let section = title.and_then(|t| after.sections.iter().position(|s| s.title == *t));
        let page = if section.is_some() { binder.page } else { 0 };
        // Side by side, tables are wider, and a page may be a chart there.
        let pages = section.and_then(|s| after.sections.get(s)).map_or(0, |s| s.tables.len() + usize::from(!s.charts.is_empty()));
        // All of them side by side have no model to show.
        let section = section.or((!after.has_picture()).then_some(0));
        binder.turn(section, if page < pages { page } else { 0 });
        self.turn_to_place(id, group)
    }

    /// Turns to one of several groups by its place, or to all of them.
    pub(crate) fn turn_to_place(&mut self, id: u64, group: Option<usize>) -> Result<(), String> {
        let binder = self.binder_for(id)?;
        if binder.group != group {
            (binder.group, binder.grid) = (group, GridState::default());
        }
        Ok(())
    }

    /// Results as the window has arranged their tables, or as they are.
    pub(crate) fn arranged_report(&self, id: u64, report: Arc<Report>) -> Arc<Report> {
        let binder = self.binders.iter().find(|b| b.result == id).filter(|b| !b.arranged.is_empty());
        binder.map_or_else(|| report.clone(), |b| Arc::new(as_arranged(&report, &b.arranged)))
    }

    /// The results in front.
    pub fn binder(&self) -> Option<&Binder> {
        let Front::Results(id) = self.front? else { return None };
        self.binders.iter().find(|s| s.result == id)
    }

    pub(crate) fn binder_mut(&mut self) -> Option<&mut Binder> {
        let Front::Results(id) = self.front? else { return None };
        self.binders.iter_mut().find(|s| s.result == id)
    }

    /// The results of this name, or else those in front.
    pub(crate) fn chosen_result(&self, name: &Option<String>) -> Result<u64, String> {
        let project = self.project.as_ref().ok_or("No project is open. Open or make one first.")?;
        match name {
            Some(name) => project.document.find_result(name).map(|r| r.id),
            None => self.binder().map(|s| s.result).ok_or_else(|| "No results are open. Open some first, or say which ones you mean.".into()),
        }
    }

    /// The model of this name, or else the one in front: also that of the results
    /// in front, or the only one there is.
    pub(crate) fn to_calculate(&self, name: &Option<String>) -> Result<u64, String> {
        let behind = || self.binder().and_then(|s| self.result(s.result).ok()).map(|r| r.model).filter(|id| self.model(*id).is_ok());
        // Nobody can mean another one where there is only one.
        let only = || match self.project.as_ref().map(|p| p.document.models.as_slice()) {
            Some([one]) => Some(one.id),
            _ => None,
        };
        match name {
            Some(_) => self.chosen_model(name),
            None => self.chosen_model(name).or_else(|problem| behind().or_else(only).ok_or(problem)),
        }
    }

    /// How these results are looked at. Opens them if they aren't open.
    pub(crate) fn binder_for(&mut self, id: u64) -> Result<&mut Binder, String> {
        self.result(id)?;
        let at = self.binders.iter().position(|s| s.result == id).unwrap_or_else(|| {
            self.binders.push(Binder::new(id));
            self.binders.len() - 1
        });
        self.add_to_row(Front::Results(id));
        Ok(&mut self.binders[at])
    }

    /// Brings results to the front.
    pub(crate) fn show_result(&mut self, id: u64) -> Result<(), String> {
        // Who calculates again wants to see the same part as before.
        let method = self.result(id)?.method.clone();
        let before = self.binder().filter(|s| self.result(s.result).is_ok_and(|r| r.method == method)).map(|s| (s.section, s.page, s.chosen, s.group));
        let arranged: Vec<(TablePlace, Arrangement)> = self.binder().filter(|_| before.is_some()).map(|b| b.arranged.iter().map(|(at, a)| (*at, a.how.clone())).collect()).unwrap_or_default();
        let new = !self.binders.iter().any(|s| s.result == id);
        let report = self.report_of(id)?;
        let groups = report.groups.len();
        // Side by side if it has several groups, unless one of them was shown.
        let same = before.and_then(|(.., g)| g).filter(|g| *g < groups);
        let sections = same.map_or(report.sections.len(), |g| report.groups[g].report.sections.len());
        // The methods that build on PLS-SEM have a finding of their own, which the
        // model doesn't show. A map is there to be looked at.
        let how = &self.result(id)?.how;
        let first = how.analysis.as_ref().map(|a| if matches!(a, Analysis::Importance { .. }) { report.sections.first().map_or(0, |s| s.tables.len()) } else { 0 });
        let first = first.or(how.procedure.as_ref().map(|_| 0));
        let all = report.clone();
        let binder = self.binder_for(id)?;
        if let Some(page) = first.filter(|_| new) {
            (binder.section, binder.page) = (Some(0), page);
        }
        if let Some((section, page, chosen, group)) = before.filter(|(section, ..)| new && section.is_none_or(|s| s < sections)) {
            // The sections of one group aren't those of all of them.
            if group.is_some() == same.is_some() {
                (binder.section, binder.page) = (section, page);
            }
            (binder.chosen, binder.group) = (chosen, same);
        }
        let of = |group: Option<usize>| group.map_or(Some(&*all), |g| all.groups.get(g).map(|g| &*g.report));
        if binder.section.is_none() && of(binder.group).is_some_and(|r| !r.has_picture()) {
            binder.section = Some(0);
        }
        // And to see it in the same way, as far as it has the same columns.
        for (place, how) in arranged.into_iter().filter(|_| new) {
            if let Some(table) = of(place.0).and_then(|r| r.sections.get(place.1)?.tables.get(place.2))
                && let Ok(how) = how.fitted(table)
            {
                binder.arrange(place, table, how);
            }
        }
        self.front = Some(Front::Results(id));
        if matches!(self.settings.view, View::Data | View::Models) {
            self.settings.view = View::Results;
            self.write_settings();
        }
        Ok(())
    }

    /// Calculates a model and keeps the results in the project. `done` gets their number.
    pub(crate) fn calculate<O: Serialize + 'static>(&mut self, model: u64, name: Option<String>, mut how: Calculation, done: fn(&mut App, u64) -> Result<O, String>) -> Result<Later<O>, String> {
        let set = self.model(model)?.clone();
        match (set.model.kind, &how.cbsem) {
            _ if how.analysis.as_ref().is_some_and(|a| a.fits(set.model.kind)) => {}
            (Kind::CbSem, None) => return Err(format!("{} is a CB-SEM model. Calculate it with CB-SEM, or make a copy of it for PLS-SEM.", set.name)),
            (Kind::PlsSem, Some(_)) => return Err(format!("{} is a PLS-SEM model. Calculate it with PLS-SEM, or make a copy of it for CB-SEM.", set.name)),
            _ => {}
        }
        self.complete(&set)?;
        in_range(&how)?;
        starts_fit(&set.model, &how.pls)?;
        let other = match how.analysis.as_ref().and_then(|a| a.other()) {
            Some(name) => Some(self.other_model(&set, name)?),
            None => None,
        };
        let data = set.data.ok_or("The model has no data. Choose the data it is for first.")?;
        let source = if self.set(data)?.is_matrix() {
            if how.which != Which::default() {
                return Err(MATRIX.into());
            }
            Source::Matrix(self.project_mut()?.matrix(data)?)
        } else {
            Source::Rows(self.answers(data)?)
        };
        how.conditions = self.conditions(data, &how.which)?;
        // A filter that leaves everything is none.
        how.which.filtered &= how.which.group.is_some() || !how.conditions.is_empty();
        self.find_groups(data, &mut how)?;
        let group = match (&how.which.group, &source) {
            (Some(group), _) => Some(group.clone()),
            (None, Source::Rows(data)) if how.which.filtered => Some(in_words(&how.conditions, data)),
            _ => None,
        };
        let about = About { model_name: set.name.clone(), data_name: self.set(data)?.name.clone(), group };
        let task = Task::new(&set.model, other.as_ref(), &how)?;
        let rows = if let Source::Rows(data) = &source { data.rows } else { 0 };
        let size = cells(rows, &how, task.variables().len()).saturating_mul(how.parts().len().max(1));
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let method = match &how.analysis {
            Some(analysis) => analysis.title(),
            None if how.bootstrap.is_some() => "Bootstrapping",
            None if how.cbsem.is_none() && how.pls.scheme == Scheme::Gsca => "GSCA",
            None => set.model.kind.name(),
        };
        let title = format!("{method} of {}", set.name);
        let asked = name.filter(|n| !n.trim().is_empty());
        if let Some(name) = &asked {
            project.document.new_result_name(Some(name), "")?;
        }
        let of = how.clone();
        let work = move |progress: &Progress| {
            let report = for_each(&about, &of, progress, |about, how| work_out(about, &set.model, &task, &source, how, progress))?;
            progress.check()?;
            Ok((files.save_report(&report)?, report))
        };
        let begun = Instant::now();
        self.start(title, size, work, move |app, (file, report)| {
            let id = app.keep_results(&folder, asked.as_deref(), (model, data), how, file, &report, begun.elapsed())?;
            done(app, id)
        })
    }

    /// Adds what was calculated to the project and shows it. The very same again
    /// only brings up what is there.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn keep_results(&mut self, folder: &Path, asked: Option<&str>, (model, data): (u64, u64), how: Calculation, file: u64, report: &Report, took: Duration) -> Result<u64, String> {
        let project = self.project_in(folder)?;
        let same: Vec<u64> = project.document.results.iter().filter(|r| asked.is_none() && r.model == model && r.data == data && r.how == how).map(|r| r.id).collect();
        let id = match same.into_iter().find(|old| project.report(*old).is_ok_and(|r| *r == *report)) {
            Some(old) => old,
            None => {
                let made = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let set = ResultSet { id: 0, name: String::new(), file, method: report.method.clone(), model, data, made, how };
                project.add_results(asked, &report.name(), set)?
            }
        };
        self.took.insert(id, took);
        self.show_result(id)?;
        Ok(id)
    }

    /// Puts results that are there side by side, and keeps that as results, too.
    pub(crate) fn compare_results<O: Serialize + 'static>(&mut self, of: Vec<u64>, name: Option<String>, done: fn(&mut App, u64) -> Result<O, String>) -> Result<Later<O>, String> {
        if of.len() < 2 {
            return Err("Choose two or more results to compare.".into());
        }
        let mut found: Vec<Grouped> = Vec::new();
        for (i, id) in of.iter().enumerate() {
            let set = self.result(*id)?;
            let name = set.name.clone();
            if of[..i].contains(id) {
                return Err(format!("{name} is there twice. Choose each of them once."));
            }
            if !set.how.compared.is_empty() {
                return Err(format!("{name} is a comparison itself. Choose the results that it compares."));
            }
            let report = self.report_of(*id)?;
            if report.groups.is_empty() {
                found.push(Grouped { name, report });
            } else {
                found.extend(report.groups.iter().map(|g| Grouped { name: format!("{name}: {}", g.name), report: g.report.clone() }));
            }
        }
        if found.len() > MOST_COMPARED {
            return Err(format!("{} results, counting each group, are too many to read side by side. Choose up to {MOST_COMPARED}.", found.len()));
        }
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let asked = name.filter(|n| !n.trim().is_empty());
        if let Some(name) = &asked {
            project.document.new_result_name(Some(name), "")?;
        }
        let work = move |progress: &Progress| {
            let report = compared(found);
            progress.check()?;
            if report.sections.iter().all(|s| s.title == "Settings") {
                return Err("These results have no tables in common. Compare results of similar methods.".into());
            }
            Ok((files.save_report(&report)?, report))
        };
        let begun = Instant::now();
        self.start("Comparing results", usize::MAX, work, move |app, (file, report)| {
            let id = app.keep_results(&folder, asked.as_deref(), (0, 0), Calculation { compared: of, ..Calculation::default() }, file, &report, begun.elapsed())?;
            done(app, id)
        })
    }

    /// Looks up the groups that are calculated one by one. A single one is the
    /// same as choosing its rows.
    pub(crate) fn find_groups(&self, data: u64, how: &mut Calculation) -> Result<(), String> {
        if how.groups.is_empty() {
            how.with_all = false;
            return Ok(());
        }
        if how.which.group.is_some() {
            return Err("Choose a single `group`, or several `groups`, but not both.".into());
        }
        if how.analysis.as_ref().is_some_and(|a| !a.is_for_each_group()) {
            return Err("This method looks at groups itself. Choose all rows, or a single group.".into());
        }
        if let Some(twice) = how.groups.iter().enumerate().find_map(|(i, g)| how.groups[..i].iter().any(|o| o.name == g.name).then_some(&g.name)) {
            return Err(format!("{twice} is there twice. Choose each group once."));
        }
        let all = self.set(data)?.groups();
        for group in &mut how.groups {
            *group = all.iter().find(|g| g.name == group.name).cloned().ok_or_else(|| format!("There is no group called {}.", group.name))?;
        }
        if let ([one], false) = (how.groups.as_slice(), how.with_all) {
            how.which.group = Some(one.name.clone());
            how.conditions.splice(0..0, one.conditions.iter().cloned());
            how.groups.clear();
        }
        Ok(())
    }

    /// Whether a model is ready to be calculated, or else what it lacks.
    pub(crate) fn complete(&mut self, set: &ModelSet) -> Result<(), String> {
        let problems = self.project_mut()?.check(set).problems;
        if problems.is_empty() {
            return Ok(());
        }
        let all: Vec<&str> = problems.iter().map(|p| p.text.as_str()).take(6).collect();
        Err(format!("{} can't be calculated yet. {}", set.name, all.join(" ")))
    }

    /// Another model that this one can be compared with.
    fn other_model(&mut self, set: &ModelSet, name: &str) -> Result<Model, String> {
        let other = self.project_mut()?.document.find_model(name)?.clone();
        if other.id == set.id {
            return Err(format!("{name} can't be compared with itself. Choose another model."));
        }
        if other.model.kind != set.model.kind || other.data != set.data {
            return Err(format!("{} and {name} can only be compared if both are {} models of the same data.", set.name, set.model.kind.name()));
        }
        self.complete(&other)?;
        Ok(other.model)
    }

    /// Adds the scores of the constructs to the data that results are of, as new variables.
    /// Of several groups it is the one that is named, or else shown.
    pub(crate) fn add_scores<O: Serialize + 'static>(&mut self, result: u64, group: Option<String>, done: fn(Vec<Variable>) -> O) -> Result<Later<O>, String> {
        let mut set = self.result(result)?.clone();
        if !set.how.compared.is_empty() {
            return Err(COMPARISON.into());
        }
        let whole = self.report_of(result)?;
        let shown = self.binders.iter().find(|b| b.result == result).and_then(|b| b.group);
        let group = group.map(|name| group_in(&whole, &name)).transpose()?.or(shown);
        if !set.how.groups.is_empty() {
            let (name, how) = group.and_then(|g| set.how.parts().into_iter().nth(g)).ok_or("These results are of several groups. Turn to one of them first.")?;
            (set.name, set.how) = (format!("{}, {name}", set.name), how);
        }
        let data = self.answers(set.data).map_err(|e| if self.set(set.data).is_ok() { e } else { "The data of these results isn't in the project any more.".into() })?;
        let of_data = set.how.procedure.as_ref().map(|p| p.offer()).transpose()?;
        if of_data.is_some_and(|o| o.adds.is_empty()) {
            return Err(procedures::NOTHING_TO_ADD.into());
        }
        let model = whole.model.clone();
        let means = matches!(set.how.analysis, Some(Analysis::Process(_)));
        // Scores are those of the model itself, whatever was worked out from it.
        let set = ResultSet { how: Calculation { analysis: None, ..set.how }, ..set };
        let task = if of_data.is_some() { None } else { Some(Task::new(&model, None, &set.how)?) };
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let cells = data.rows * task.as_ref().map_or(20, |t| t.variables().len()) * 2;
        let work = move |progress: &Progress| {
            let (new, columns) = match &task {
                Some(Task::Pls(plan)) if means => {
                    let (table, all) = mean_scores(plan, &data, &matching(&data, &set.how.conditions, progress)?, progress)?;
                    as_variables(&data, &table.used, plan.names.iter().zip(all), &format!("From {}", set.name), progress)?
                }
                Some(task) => scored(&data, task, &set, progress)?,
                None => procedures::additions(&data, &set, progress)?,
            };
            files.save(new, &columns)
        };
        let id = self.result(result)?.data;
        let what = if of_data.is_some() { "Add predictions" } else { "Add scores of constructs" };
        self.start("Adding to the data", cells, work, move |app, kept: Vec<Kept>| {
            let first = app.project_in(&folder)?.change(what, |d| add_variables(d.answers_mut(id)?.0, &kept))?;
            app.show_data(id, Some(Page::Variables))?;
            app.show_new(id, first, &kept)?;
            Ok(done(kept.into_iter().map(|k| k.variable).collect()))
        })
    }
}

/// Whether the starting weights are of indicators that are there.
pub(crate) fn starts_fit(model: &Model, pls: &Pls) -> Result<(), String> {
    for s in &pls.starting_weights {
        let construct = model.constructs.iter().find(|c| c.name == s.construct).ok_or_else(|| format!("The model has no construct {}, so it can't have a starting weight.", s.construct))?;
        if !construct.indicators.iter().any(|i| i.name == s.indicator) {
            return Err(format!("{} has no indicator {}, so it can't have a starting weight.", s.construct, s.indicator));
        }
        if !s.weight.is_finite() {
            return Err(format!("The starting weight of {} has to be a number.", s.indicator));
        }
        let of = |variable: &str| pls.starting_weights.iter().rfind(|s| s.construct == construct.name && s.indicator == variable).map_or(1.0, |s| s.weight);
        if construct.indicators.iter().all(|i| of(&i.name) == 0.0) {
            return Err(format!("At least one indicator of {} has to start with a weight other than 0.", construct.name));
        }
    }
    Ok(())
}

fn in_range(how: &Calculation) -> Result<(), String> {
    if !(1..=12).contains(&how.pls.stop) {
        return Err("The stop criterion has to be between 1 and 12.".into());
    }
    if let Some(cb) = &how.cbsem {
        if !(1..=100_000).contains(&cb.iterations) {
            return Err("The most rounds have to be between 1 and 100,000.".into());
        }
        if !(3..=10).contains(&cb.stop) {
            return Err("The stop criterion has to be between 3 and 10.".into());
        }
        if !cb.changes_from.is_finite() || cb.changes_from < 0.0 {
            return Err("Modification indices can only be listed from zero or more.".into());
        }
    }
    if let Some(analysis) = &how.analysis {
        analysis.in_range()?;
        if !analysis.is_flexible() && (how.pls.consistent || how.pls.units != Units::Standardized) {
            return Err(format!("{} always works with standardized scores of the usual PLS-SEM. Leave `consistent` and `units` out.", analysis.title()));
        }
    }
    match &how.bootstrap {
        Some(b) if !(100..=100_000).contains(&b.samples) => Err("Draw between 100 and 100,000 samples.".into()),
        Some(b) if !(0.001..=0.5).contains(&b.level) => Err("The significance level has to be between 0.001 and 0.5.".into()),
        _ => Ok(()),
    }
}

/// The place of a group in a report of several.
pub(crate) fn group_in(report: &Report, name: &str) -> Result<usize, String> {
    let all = || mimamsa_data::listed(&report.groups.iter().map(|g| &g.name).collect::<Vec<_>>());
    match report.groups.iter().position(|g| g.name.eq_ignore_ascii_case(name.trim())) {
        Some(at) => Ok(at),
        None if report.groups.is_empty() => Err("These results aren't of several groups.".into()),
        None => Err(format!("These results have no group called {name}. They have {}.", all())),
    }
}

/// Works something out once, or for each of several groups.
pub(crate) fn for_each(about: &About, how: &Calculation, progress: &Progress, one: impl Fn(&About, &Calculation) -> Result<Report, String>) -> Result<Report, String> {
    let parts = how.parts();
    if parts.is_empty() {
        return one(about, how);
    }
    progress.rounds(parts.len() as u64);
    let mut groups = Vec::with_capacity(parts.len());
    for (name, how) in parts {
        let about = About { group: Some(name.clone()), ..about.clone() };
        let report = one(&about, &how).map_err(|e| if progress.stopped() { e } else { format!("{name}: {e}") })?;
        groups.push(Grouped { name, report: Arc::new(report) });
        progress.round();
    }
    Ok(side_by_side(groups))
}

/// Conditions as a sentence.
pub(crate) fn in_words(conditions: &[Condition], data: &Data) -> String {
    conditions.iter().map(|c| c.in_words(data.variables.iter().find(|v| v.name == c.variable))).collect::<Vec<_>>().join(" and ")
}

/// The answers that a calculation is made from.
pub(crate) fn sampled(variables: &[String], source: &Source, how: &Calculation, progress: &Progress) -> Result<Sample, String> {
    let (missing, weight) = match &how.cbsem {
        Some(cb) => (cb.missing, None),
        None => (how.pls.missing, how.pls.weight.as_deref()),
    };
    match source {
        Source::Rows(data) => Sample::weighted(data, &matching(data, &how.conditions, progress)?, variables, missing, weight, progress),
        Source::Matrix(_) if weight.is_some() => Err("A matrix has no rows that could be weighted. Take the weighting variable out of the settings.".into()),
        Source::Matrix(matrix) => Sample::of_matrix(matrix, variables),
    }
}

/// The same for a CB-SEM model, with the products that its moderators need.
pub(crate) fn sampled_cb(layout: &Layout, source: &Source, how: &Calculation, progress: &Progress) -> Result<Sample, String> {
    let Source::Rows(data) = source else { return sampled(&layout.variables, source, how, progress) };
    if layout.times.is_empty() {
        return sampled(&layout.variables, source, how, progress);
    }
    let missing = how.cbsem.as_ref().map(|cb| cb.missing).unwrap_or_default();
    let rows = matching(data, &how.conditions, progress)?;
    let data = layout.data(data, std::slice::from_ref(&rows), missing, progress)?;
    Sample::new(&data, &rows, &layout.variables, missing, progress)
}

fn work_out(about: &About, model: &Model, task: &Task, source: &Source, how: &Calculation, progress: &Progress) -> Result<Report, String> {
    match (task, &how.analysis) {
        (Task::More(method), Some(analysis)) => return analysis::work_out(about, model, method, source, how, analysis, progress),
        (Task::Together(together), Some(analysis)) => return together::work_out(about, model, together, source, how, analysis, progress),
        _ => {}
    }
    let sample = task.sample(source, how, progress)?;
    progress.check()?;
    let drawn = how.bootstrap.as_ref().map(|settings| (settings, settings.seed.unwrap_or_else(any_seed)));
    Ok(match task {
        Task::More(_) | Task::Together(_) => return Err("There is nothing to work out.".into()),
        Task::Pls(plan) => {
            let mut plan = plan.clone();
            plan.look_at(&[&sample]);
            let plan = &plan;
            let found = estimate(plan, &sample, &how.pls)?;
            match drawn {
                None => {
                    let (r, cases) = (&sample.correlations, sample.cases);
                    let whole = if how.pls.scheme == Scheme::Gsca { Some(explained_by(plan, &found, r, cases)?) } else { None };
                    pls_report(about, model, plan, &sample, &how.pls, &found, &fit(plan, &found, r, cases), whole.as_ref())
                }
                Some((settings, seed)) => {
                    let tested = bootstrap(plan, &sample, &how.pls, settings, seed, &found, progress)?;
                    bootstrap_report(about, model, plan, &sample, &how.pls, settings, &found, &tested)
                }
            }
        }
        Task::CbSem(layout) => {
            let cb = how.cbsem.clone().unwrap_or_default();
            let mut layout = layout.clone();
            layout.look_at(&[&sample]);
            let layout = &layout;
            let found = estimate_cb(layout, &sample, &cb, progress)?;
            match drawn {
                None => cbsem_report(about, model, layout, &sample, &cb, &found),
                Some((settings, seed)) => {
                    let tested = bootstrap_cb(layout, &sample, &cb, settings, seed, &found, progress)?;
                    cb_bootstrap_report(about, model, layout, &sample, &cb, settings, &found, &tested)
                }
            }
        }
    })
}

/// The scores as new variables. Rows that weren't used have none.
fn scored(data: &Arc<Data>, task: &Task, set: &ResultSet, progress: &Progress) -> Result<(Vec<Variable>, Vec<Column>), String> {
    let sample = task.sample(&Source::Rows(data.clone()), &set.how, progress)?;
    let all_scores = match task {
        Task::More(_) | Task::Together(_) => return Err("These results have no scores.".into()),
        Task::Pls(plan) => scores(plan, &sample, set.how.pls.units, &estimate(plan, &sample, &set.how.pls)?)?,
        Task::CbSem(layout) => factor_scores(layout, &sample, &estimate_cb(layout, &sample, &set.how.cbsem.clone().unwrap_or_default(), progress)?)?,
    };
    as_variables(data, sample.used().ok_or(MATRIX)?, task.constructs().iter().zip(all_scores), &format!("From {}", set.name), progress)
}

/// Scores of some constructs as new variables, with names that aren't taken.
pub(crate) fn as_variables<'a>(data: &Data, used: &Rows, scores: impl Iterator<Item = (&'a String, Vec<f64>)>, made: &str, progress: &Progress) -> Result<(Vec<Variable>, Vec<Column>), String> {
    let mut names: Vec<String> = data.variables.iter().map(|v| v.name.clone()).collect();
    let mut new = Vec::new();
    let mut columns = Vec::new();
    for (construct, values) in scores {
        progress.check()?;
        let mut all = vec![f64::NAN; data.rows];
        values.iter().enumerate().for_each(|(place, v)| all[used.at(place)] = *v);
        let free = |name: &String| !names.contains(name);
        let score = format!("{construct} score");
        let name = [construct.clone(), score.clone()].into_iter().chain((2..).map(|n| format!("{score} {n}"))).find(free).unwrap_or(score);
        names.push(name.clone());
        new.push(Variable { label: format!("Score of {construct}"), scale: Scale::Metric, made: made.into(), ..Variable::new(name) });
        columns.push(Column::from_numbers(&all));
    }
    Ok((new, columns))
}
