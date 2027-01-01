//! Results: calculating them, and how those that are open are looked at.

use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;
use std::time::SystemTime;

use mimamsa_data::{Column, Condition, Data, Matrix, Progress, Rows, Scale, Variable, matching};
use mimamsa_model::{Kind, Model, Point};
use mimamsa_report::{About, Chosen, Report, bootstrap_report, pls_report};
use mimamsa_stats::{Plan, Pls, Sample, bootstrap, estimate, fit, scores};
use mimamsa_ui::GridState;
use serde::Serialize;

use crate::app::{App, Front};
use crate::jobs::Later;
use crate::project::{Calculation, Kept, MATRIX, NO_RESULT, ResultSet};
use crate::settings::View;
use crate::tabs::{Page, Which};

/// What the model with its results is called among the sections.
pub const MODEL: &str = "Model";
/// What a section's charts are called among its tables.
pub const CHARTS: &str = "Charts";
/// More decimals than this aren't shown.
pub const DECIMALS: u8 = 8;

/// Results that are open.
pub struct Binder {
    pub result: u64,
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
    pub(crate) grid: GridState,
}

impl Binder {
    fn new(result: u64) -> Self {
        Self { result, section: None, page: 0, chosen: Chosen::FIRST, fit: true, zoom: 1.0, centre: Point::default(), grid: GridState::default() }
    }

    /// Turns to another page.
    pub(crate) fn turn(&mut self, section: Option<usize>, page: usize) {
        if (self.section, self.page) != (section, page) {
            (self.section, self.page) = (section, page);
            self.grid = GridState::default();
        }
    }
}

/// What a model is calculated from.
enum Source {
    Rows(Arc<Data>),
    Matrix(Arc<Matrix>),
}

/// Work on a whole number of cells, or as much as there can be.
fn cells(rows: usize, how: &Calculation, variables: usize) -> usize {
    let once = rows.saturating_mul(variables);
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
        let before = self.binder().filter(|s| self.result(s.result).is_ok_and(|r| r.method == method)).map(|s| (s.section, s.page, s.chosen));
        let new = !self.binders.iter().any(|s| s.result == id);
        let sections = self.report_of(id)?.sections.len();
        let binder = self.binder_for(id)?;
        if let Some((section, page, chosen)) = before.filter(|(section, ..)| new && section.is_none_or(|s| s < sections)) {
            (binder.section, binder.page, binder.chosen) = (section, page, chosen);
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
        if set.model.kind != Kind::PlsSem {
            return Err(format!("{} is a CB-SEM model, which this version can't calculate yet. Make a copy of it for PLS-SEM to calculate that.", set.name));
        }
        let problems = self.project_mut()?.check(&set).problems;
        if !problems.is_empty() {
            let all: Vec<&str> = problems.iter().map(|p| p.text.as_str()).take(6).collect();
            return Err(format!("{} can't be calculated yet. {}", set.name, all.join(" ")));
        }
        in_range(&how)?;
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
        let group = match (&how.which.group, &source) {
            (Some(group), _) => Some(group.clone()),
            (None, Source::Rows(data)) if how.which.filtered => Some(in_words(&how.conditions, data)),
            _ => None,
        };
        let about = About { model_name: set.name.clone(), data_name: self.set(data)?.name.clone(), group };
        let plan = Plan::new(&set.model)?;
        let rows = if let Source::Rows(data) = &source { data.rows } else { 0 };
        let size = cells(rows, &how, plan.variables.len());
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let title = format!("{} of {}", if how.bootstrap.is_some() { "Bootstrapping" } else { "PLS-SEM" }, set.name);
        let asked = name.filter(|n| !n.trim().is_empty());
        if let Some(name) = &asked {
            project.document.new_result_name(Some(name), "")?;
        }
        let of = how.clone();
        let work = move |progress: &Progress| {
            let report = work_out(&about, &set.model, &plan, &source, &of, progress)?;
            progress.check()?;
            Ok((files.save_report(&report)?, report))
        };
        self.start(title, size, work, move |app, (file, report)| {
            let project = app.project_in(&folder)?;
            // The very same again only brings up what is there.
            let same: Vec<u64> = project.document.results.iter().filter(|r| asked.is_none() && r.model == model && r.how == how).map(|r| r.id).collect();
            for old in same {
                if project.report(old).is_ok_and(|r| *r == report) {
                    app.show_result(old)?;
                    return done(app, old);
                }
            }
            let made = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let set = ResultSet { id: 0, name: String::new(), file, method: report.method.clone(), model, data, made, how };
            let id = project.add_results(asked.as_deref(), &report.name(), set)?;
            app.show_result(id)?;
            done(app, id)
        })
    }

    /// Adds the scores of the constructs to the data that results are of, as new variables.
    pub(crate) fn add_scores<O: Serialize + 'static>(&mut self, result: u64, done: fn(Vec<Variable>) -> O) -> Result<Later<O>, String> {
        let set = self.result(result)?.clone();
        let data = self.answers(set.data).map_err(|e| if self.set(set.data).is_ok() { e } else { "The data of these results isn't in the project any more.".into() })?;
        let model = self.report_of(result)?.model.clone();
        let plan = Plan::new(&model)?;
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let cells = data.rows * plan.variables.len() * 2;
        let work = move |progress: &Progress| {
            let (new, columns) = scored(&data, &plan, &set, progress)?;
            files.save(new, &columns)
        };
        let id = self.result(result)?.data;
        self.start("Adding scores to the data", cells, work, move |app, kept: Vec<Kept>| {
            let first = app.project_in(&folder)?.change("Add scores of constructs", |d| {
                let (variables, _) = d.answers_mut(id)?;
                if let Some(taken) = kept.iter().find(|k| variables.iter().any(|v| v.variable.name == k.variable.name)) {
                    return Err(format!("There is already a variable called {}.", taken.variable.name));
                }
                variables.extend(kept.iter().cloned());
                Ok(variables.len() - kept.len())
            })?;
            app.show_data(id, Some(Page::Variables))?;
            app.show_new(id, first, &kept)?;
            Ok(done(kept.into_iter().map(|k| k.variable).collect()))
        })
    }
}

fn in_range(how: &Calculation) -> Result<(), String> {
    if !(1..=12).contains(&how.pls.stop) {
        return Err("The stop criterion has to be between 1 and 12.".into());
    }
    match &how.bootstrap {
        Some(b) if !(100..=100_000).contains(&b.samples) => Err("Draw between 100 and 100,000 samples.".into()),
        Some(b) if !(0.001..=0.5).contains(&b.level) => Err("The significance level has to be between 0.001 and 0.5.".into()),
        _ => Ok(()),
    }
}

/// Conditions as a sentence.
fn in_words(conditions: &[Condition], data: &Data) -> String {
    conditions.iter().map(|c| c.in_words(data.variables.iter().find(|v| v.name == c.variable))).collect::<Vec<_>>().join(" and ")
}

fn work_out(about: &About, model: &Model, plan: &Plan, source: &Source, how: &Calculation, progress: &Progress) -> Result<Report, String> {
    let sample = match source {
        Source::Rows(data) => Sample::new(data, &matching(data, &how.conditions, progress)?, plan, how.pls.missing, progress)?,
        Source::Matrix(matrix) => Sample::of_matrix(matrix, plan)?,
    };
    progress.check()?;
    let found = estimate(plan, &sample, &how.pls)?;
    Ok(match &how.bootstrap {
        None => pls_report(about, model, plan, &sample, &how.pls, &found, &fit(plan, &found, &sample.correlations, sample.cases)),
        Some(settings) => {
            // Short enough to be copied by hand.
            let seed = settings.seed.unwrap_or_else(|| std::hash::RandomState::new().build_hasher().finish() % 1_000_000_000);
            let tested = bootstrap(plan, &sample, &how.pls, settings, seed, &found, progress)?;
            bootstrap_report(about, model, plan, &sample, &how.pls, settings, &found, &tested)
        }
    })
}

/// The scores as new variables. Rows that weren't used have none.
fn scored(data: &Data, plan: &Plan, set: &ResultSet, progress: &Progress) -> Result<(Vec<Variable>, Vec<Column>), String> {
    let how: &Pls = &set.how.pls;
    let sample = Sample::new(data, &matching(data, &set.how.conditions, progress)?, plan, how.missing, progress)?;
    let found = estimate(plan, &sample, how)?;
    let used: &Rows = sample.used().ok_or(MATRIX)?;
    let mut names: Vec<String> = data.variables.iter().map(|v| v.name.clone()).collect();
    let mut new = Vec::new();
    let mut columns = Vec::new();
    for (construct, values) in plan.names.iter().zip(scores(plan, &sample, how.units, &found)?) {
        progress.check()?;
        let mut all = vec![f64::NAN; data.rows];
        values.iter().enumerate().for_each(|(place, v)| all[used.at(place)] = *v);
        let free = |name: &String| !names.contains(name);
        let score = format!("{construct} score");
        let name = [construct.clone(), score.clone()].into_iter().chain((2..).map(|n| format!("{score} {n}"))).find(free).unwrap_or(score);
        names.push(name.clone());
        new.push(Variable { label: format!("Score of {construct}"), scale: Scale::Metric, made: format!("From {}", set.name), ..Variable::new(name) });
        columns.push(Column::from_numbers(&all));
    }
    Ok((new, columns))
}
