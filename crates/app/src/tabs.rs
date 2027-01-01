//! The data that is open: which rows are shown, what is selected, and what
//! has been worked out about it.

use std::collections::HashMap;
use std::sync::Arc;

use mimamsa_data::{Condition, Data, Gaps, Rows, SortBy, Summary, Value, describe_all, matching, relations, sorted};
use mimamsa_ui::{GridState, Picked};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::glance::check;
use crate::jobs::{Later, Who};
use crate::project::Kept;
use crate::settings::View;

/// The pages of some data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    /// One row for each variable, with its statistics.
    #[default]
    Variables,
    /// The answers themselves.
    Answers,
    /// How the variables go together.
    Correlations,
    /// Rows with something in common.
    Groups,
}

/// Which rows count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Which {
    /// Only the rows of this group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Only the rows that the filter in the window leaves.
    #[serde(default)]
    pub filtered: bool,
}

/// Which rows a calculation is made from, or several groups one by one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Each {
    #[serde(flatten)]
    pub which: Which,
    /// The names of several groups. Each of them is calculated by itself, and the results have them side by side. To test whether groups differ, use `permute_groups`, `compare_groups` or `compare_cbsem_groups` instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// Also calculates all rows together, beside `groups`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with_all: bool,
}

/// What a page of results with all rows is called, beside those of groups.
pub(crate) const ALL_ROWS: &str = "All rows";

/// What stands for a missing answer to a variable.
pub(crate) type Marks = (Vec<Value>, Option<[f64; 2]>);

/// Statistics that are known already.
#[derive(Default)]
pub struct Summaries {
    /// Of which rows.
    pub which: Which,
    conditions: Vec<Condition>,
    /// The data they are of, if not all rows count: then every change matters.
    data: Option<Arc<Data>>,
    /// By the file and the column of the variable.
    known: HashMap<(u64, usize), (Marks, Summary)>,
    job: Option<u64>,
    /// How many rows count.
    pub rows: usize,
}

/// What is asked about how variables go together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asked {
    /// None stands for all that hold numbers.
    pub variables: Vec<String>,
    pub gaps: Gaps,
    pub covariances: bool,
    pub which: Which,
}

pub struct Related {
    pub asked: Asked,
    data: Arc<Data>,
    conditions: Vec<Condition>,
    pub names: Vec<String>,
    pub values: Vec<Vec<f64>>,
    pub cases: usize,
}

/// Data that is open.
pub struct Tab {
    pub data: u64,
    pub page: Page,
    pub filter: Vec<Condition>,
    pub sort: Vec<SortBy>,
    /// The rows that the filter leaves, sorted.
    pub rows: Rows,
    /// What they were worked out from.
    of: Option<Arc<Data>>,
    arranging: Option<u64>,
    /// Shows what values stand for, such as "Never" instead of 1.
    pub labels: bool,
    pub picked: Picked,
    pub cells: GridState,
    pub list: GridState,
    pub summaries: Summaries,
    pub asked: Asked,
    pub related: Option<Arc<Related>>,
    relating: Option<u64>,
    pub relations: GridState,
    pub matrix: GridState,
    /// How many rows each group has, by its name.
    pub counts: HashMap<String, (Vec<Condition>, Arc<Data>, usize)>,
    counting: Option<u64>,
    pub groups: GridState,
    pub group: Picked,
}

/// More variables than this aren't compared with each other unless asked to.
pub const MANY: usize = 300;

impl Tab {
    pub fn new(data: u64) -> Self {
        Self {
            data,
            page: Page::default(),
            filter: Vec::new(),
            sort: Vec::new(),
            rows: Rows::default(),
            of: None,
            arranging: None,
            labels: false,
            picked: Picked::default(),
            cells: GridState::default(),
            list: GridState::default(),
            summaries: Summaries::default(),
            asked: Asked::default(),
            related: None,
            relating: None,
            relations: GridState::default(),
            matrix: GridState::default(),
            counts: HashMap::new(),
            counting: None,
            groups: GridState::default(),
            group: Picked::default(),
        }
    }

    pub fn summary(&self, kept: &Kept) -> Option<&Summary> {
        self.summaries.known.get(&(kept.file, kept.column)).filter(|(marks, _)| *marks == marks_of(kept)).map(|(_, s)| s)
    }

    /// Whether the rows are being sorted or filtered.
    pub(crate) fn is_arranging(&self) -> bool {
        self.arranging.is_some()
    }
}

pub(crate) fn marks_of(kept: &Kept) -> Marks {
    (kept.variable.missing.clone(), kept.variable.missing_range)
}

/// Which rows are shown after sorting and filtering.
#[derive(Serialize, JsonSchema)]
pub struct Shown {
    pub data: String,
    /// How many rows are shown.
    pub rows: usize,
    /// Out of how many.
    pub of: usize,
    /// The filter in words.
    pub filter: Vec<String>,
    pub sorted_by: Vec<SortBy>,
}

impl App {
    /// Shows only some rows of the data, in some order.
    pub(crate) fn arrange(&mut self, id: u64, filter: Vec<Condition>, sort: Vec<SortBy>) -> Result<Later<Shown>, String> {
        let data = self.answers(id)?;
        // Wrong names and values are found before any work is done.
        check(&data, &filter)?;
        for by in &sort {
            data.find(&by.variable)?;
        }
        let (of, conditions, by) = (data.clone(), filter.clone(), sort.clone());
        let title = if sort.is_empty() { "Filtering rows" } else { "Sorting rows" };
        let work = move |progress: &mimamsa_data::Progress| sorted(&of, &matching(&of, &conditions, progress)?, &by, progress);
        let cells = if filter.is_empty() && sort.is_empty() { 0 } else { data.rows * (filter.len() + sort.len() * 4) };
        let later = self.start(title, cells, work, move |app, rows| {
            let tab = app.tab_for(id)?;
            let new = (&tab.filter, &tab.sort) != (&filter, &sort);
            (tab.filter, tab.sort, tab.rows, tab.of) = (filter, sort, rows, Some(data));
            if new {
                tab.cells.to_top();
                tab.cells.select_none();
            }
            app.shown(id)
        })?;
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.data == id) {
            tab.arranging = Some(later.job);
        }
        Ok(later)
    }

    pub(crate) fn shown(&mut self, id: u64) -> Result<Shown, String> {
        let data = self.answers(id)?;
        let name = self.set(id)?.name.clone();
        let tab = self.tab_for(id)?;
        let filter = tab.filter.iter().map(|c| c.in_words(data.find(&c.variable).ok().map(|v| &data.variables[v]))).collect();
        Ok(Shown { data: name, rows: tab.rows.len(), of: data.rows, filter, sorted_by: tab.sort.clone() })
    }

    /// The conditions that choose these rows.
    pub(crate) fn conditions(&self, id: u64, which: &Which) -> Result<Vec<Condition>, String> {
        let mut conditions = Vec::new();
        if let Some(name) = &which.group {
            let group = self.set(id)?.groups().iter().find(|g| g.name == *name).ok_or_else(|| format!("There is no group called {name}."))?;
            conditions.extend(group.conditions.iter().cloned());
        }
        if which.filtered
            && let Some(tab) = self.tabs.iter().find(|t| t.data == id)
        {
            conditions.extend(tab.filter.iter().cloned());
        }
        Ok(conditions)
    }

    /// Works out what the window shows where it isn't known or not right any
    /// more. Called on every frame.
    pub(crate) fn keep_up(&mut self) {
        let asker = std::mem::replace(&mut self.who, Who::Window);
        self.look_again();
        self.who = asker;
    }

    fn look_again(&mut self) {
        let Some(tab) = self.tab() else { return };
        let (id, page) = (tab.data, tab.page);
        let Some(at) = self.tabs.iter().position(|t| t.data == id) else { return };
        // A matrix is all there is to know.
        let Ok(data) = self.answers(id) else { return };
        let done = |app: &Self, job: Option<u64>| job.filter(|id| app.jobs.running.iter().any(|j| j.id == *id));
        let (arranging, describing, relating, counting) = {
            let tab = &self.tabs[at];
            (done(self, tab.arranging), done(self, tab.summaries.job), done(self, tab.relating), done(self, tab.counting))
        };
        let tab = &mut self.tabs[at];
        (tab.arranging, tab.summaries.job, tab.relating, tab.counting) = (arranging, describing, relating, counting);

        if arranging.is_none() && !tab.of.as_ref().is_some_and(|of| Arc::ptr_eq(of, &data)) {
            if tab.filter.is_empty() && tab.sort.is_empty() {
                (tab.rows, tab.of) = (Rows::All(data.rows), Some(data.clone()));
            } else {
                let (filter, sort) = (tab.filter.clone(), tab.sort.clone());
                if self.arrange(id, filter, sort).is_err() {
                    // A variable it needs is gone.
                    let tab = &mut self.tabs[at];
                    (tab.filter, tab.sort, tab.rows, tab.of) = (Vec::new(), Vec::new(), Rows::All(data.rows), Some(data.clone()));
                }
            }
        }
        let result = match page {
            Page::Correlations if relating.is_none() => self.relate(id, &data),
            _ => Ok(()),
        };
        // The left sidebar says how many rows each group has, too.
        let counted = page == Page::Groups || self.sides()[0] && self.settings.view == View::Data;
        let result = result.and_then(|()| if counted && counting.is_none() { self.count_groups(id, &data) } else { Ok(()) });
        let result = result.and_then(|()| if describing.is_none() { self.describe_missing(id, &data) } else { Ok(()) });
        if let Err(problem) = result {
            // Asked for in a way that can't work: back to what always does.
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.data == id) {
                (tab.asked, tab.summaries.which) = (Asked::default(), Which::default());
            }
            self.report(problem);
        }
    }

    /// Describes the variables whose statistics aren't known yet.
    fn describe_missing(&mut self, id: u64, data: &Arc<Data>) -> Result<(), String> {
        let kept: Vec<Kept> = self.set(id)?.variables().to_vec();
        let Some(which) = self.tabs.iter().find(|t| t.data == id).map(|t| t.summaries.which.clone()) else { return Ok(()) };
        let conditions = self.conditions(id, &which)?;
        let tab = self.tab_for(id)?;
        let s = &mut tab.summaries;
        let same = s.conditions == conditions && (conditions.is_empty() || s.data.as_ref().is_some_and(|d| Arc::ptr_eq(d, data)));
        if !same {
            s.known.clear();
            s.conditions = conditions.clone();
        }
        (s.data, s.rows) = (Some(data.clone()), if conditions.is_empty() { data.rows } else { s.rows });
        let wanted: Vec<usize> = (0..kept.len()).filter(|&v| tab.summary(&kept[v]).is_none()).collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let (of, places) = (data.clone(), wanted.clone());
        let later = self.start(
            "Describing the answers",
            data.rows * wanted.len(),
            move |progress| {
                let rows = matching(&of, &conditions, progress)?;
                Ok((describe_all(&of, &places, &rows, progress)?, rows.len()))
            },
            move |app, (summaries, rows)| {
                let Some(tab) = app.tabs.iter_mut().find(|t| t.data == id) else { return Ok(()) };
                tab.summaries.rows = rows;
                for (v, summary) in wanted.into_iter().zip(summaries) {
                    tab.summaries.known.insert((kept[v].file, kept[v].column), (marks_of(&kept[v]), summary));
                }
                Ok(())
            },
        )?;
        self.tab_for(id)?.summaries.job = Some(later.job);
        Ok(())
    }

    /// Works out how variables go together, for the page that shows it.
    fn relate(&mut self, id: u64, data: &Arc<Data>) -> Result<(), String> {
        let Some(tab) = self.tabs.iter().find(|t| t.data == id) else { return Ok(()) };
        let asked = tab.asked.clone();
        let conditions = self.conditions(id, &asked.which)?;
        if self.tabs.iter().any(|t| t.data == id && t.related.as_ref().is_some_and(|r| r.asked == asked && r.conditions == conditions && Arc::ptr_eq(&r.data, data))) {
            return Ok(());
        }
        let later = self.related(id, data, asked, conditions, |app, id, related| {
            if let Some(tab) = app.tabs.iter_mut().find(|t| t.data == id) {
                tab.related = Some(Arc::new(related));
            }
            Ok(())
        })?;
        self.tab_for(id)?.relating = Some(later.job);
        Ok(())
    }

    /// Works out how variables go together, and then does something with it.
    pub(crate) fn related<O: Serialize + 'static>(
        &mut self,
        id: u64,
        data: &Arc<Data>,
        asked: Asked,
        conditions: Vec<Condition>,
        then: impl FnOnce(&mut App, u64, Related) -> Result<O, String> + Send + 'static,
    ) -> Result<Later<O>, String> {
        let mut variables = data.find_numbers(&asked.variables)?;
        if asked.variables.is_empty() {
            variables.truncate(MANY);
        }
        if variables.len() < 2 {
            return Err("Comparing takes at least two variables that hold numbers.".into());
        }
        let of = data.clone();
        let work = move |progress: &mimamsa_data::Progress| {
            let rows = matching(&of, &conditions, progress)?;
            let found = relations(&of, &variables, &rows, asked.gaps, asked.covariances, progress)?;
            let names = variables.iter().map(|&v| of.variables[v].name.clone()).collect();
            Ok(Related { asked, data: of, conditions, names, values: found.values, cases: found.cases })
        };
        let wanted = data.variables.len().min(MANY);
        self.start("Comparing variables", data.rows * wanted * wanted.div_ceil(16), work, move |app, related| then(app, id, related))
    }

    /// Counts the rows of the groups that aren't counted yet.
    fn count_groups(&mut self, id: u64, data: &Arc<Data>) -> Result<(), String> {
        let groups = self.set(id)?.groups().to_vec();
        let tab = self.tab_for(id)?;
        tab.counts.retain(|name, (conditions, of, _)| Arc::ptr_eq(of, data) && groups.iter().any(|g| g.name == *name && g.conditions == *conditions));
        let wanted: Vec<_> = groups.into_iter().filter(|g| !tab.counts.contains_key(&g.name)).collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let (of, cells) = (data.clone(), data.rows * wanted.iter().map(|g| g.conditions.len()).sum::<usize>());
        let work = move |progress: &mimamsa_data::Progress| {
            progress.begin(wanted.len() as u64);
            let count = |group: mimamsa_data::Group| {
                let rows = matching(&of, &group.conditions, progress)?.len();
                progress.add(1);
                Ok((group.name, (group.conditions, of.clone(), rows)))
            };
            wanted.into_iter().map(count).collect::<Result<Vec<_>, String>>()
        };
        let later = self.start("Counting the rows of each group", cells, work, move |app, counts| {
            if let Some(tab) = app.tabs.iter_mut().find(|t| t.data == id) {
                tab.counts.extend(counts);
            }
            Ok(())
        })?;
        self.tab_for(id)?.counting = Some(later.job);
        Ok(())
    }
}
