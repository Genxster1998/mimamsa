//! Projects on disk. Each is a folder that is named as the project is:
//!
//! ```text
//! ~/Mimamsa/Shop survey/project.json    all that is known, except the answers
//! ~/Mimamsa/Shop survey/data/1.arrow    answers, never changed once written
//! ~/Mimamsa/Shop survey/data/2.json     results, or a matrix
//! ```
//!
//! Every change is saved at once. As the answers never change, a step back is
//! nothing but an earlier `project.json`.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use mimamsa_data::{Column, Condition, Data, Group, Matrix, Scale, Variable, store, tidy};
use mimamsa_model::{Known, Model, trouble};
use mimamsa_report::Report;
use mimamsa_stats::{Antecedents, Bootstrap, CbSem, Estimator, Pls};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::analysis::Analysis;
use crate::board::Checked;
use crate::procedures::Stored;
use crate::tabs::{ALL_ROWS, Each, Which};

const FILE: &str = "project.json";
/// Versions of the app that need another kind of file count this up. Models
/// came with 2, results with 3, constraints and results of CB-SEM with 4, and
/// Gaussian copulas and all that builds on PLS-SEM with 5, other estimators
/// and several groups of CB-SEM with 6, methods that need no model with 7, and
/// starting weights, direct antecedents, copulas in regressions and several
/// groups one by one with 8, and comparisons of results with 9.
/// A project without them is still written as before, so that older versions
/// can open it.
const FORMAT: u32 = 9;
/// How many steps can be undone.
const STEPS: usize = 200;

/// All that is known about a project, except the answers themselves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    format: u32,
    /// Grows with every change, so that windows notice what others did.
    revision: u64,
    /// The highest number any data or model had so far.
    #[serde(default)]
    last: u64,
    #[serde(default)]
    pub data: Vec<DataSet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelSet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ResultSet>,
}

/// What was calculated, and how. The results themselves are in a file, and
/// stay as they are whatever happens to the model and its data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResultSet {
    /// Stays the same when the name changes. No data or model has the same.
    pub id: u64,
    pub name: String,
    /// The file with the report.
    pub file: u64,
    /// Such as "Bootstrapping".
    pub method: String,
    /// The model and data it is of. They may have been deleted. There is no
    /// model 0: that is what methods have that only work on data.
    pub model: u64,
    pub data: u64,
    /// When it was calculated, in seconds since 1970.
    pub made: u64,
    #[serde(flatten)]
    pub how: Calculation,
}

/// How a model is calculated.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Calculation {
    pub pls: Pls,
    /// For CB-SEM. Then the settings for PLS-SEM don't count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cbsem: Option<CbSem>,
    /// Nothing if the model was only estimated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<Bootstrap>,
    /// What was worked out from the model, if not its own results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<Analysis>,
    /// The method that worked on the data alone, if there is no model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub procedure: Option<Stored>,
    /// Which rows were chosen, and what that meant then.
    #[serde(default)]
    pub which: Which,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// Several groups that were calculated one by one, as they were then.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    /// All rows were calculated, too, beside these groups.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with_all: bool,
    /// Nothing was calculated: these are other results, side by side.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compared: Vec<u64>,
}

impl From<Which> for Calculation {
    fn from(which: Which) -> Self {
        Self { which, ..Self::default() }
    }
}

/// The groups have only names until it begins.
impl From<Each> for Calculation {
    fn from(each: Each) -> Self {
        let groups = each.groups.into_iter().map(|name| Group { name, conditions: Vec::new() }).collect();
        Self { which: each.which, groups, with_all: each.with_all, ..Self::default() }
    }
}

impl Calculation {
    /// The same for each of several groups, with what its results are called.
    /// Nothing if it isn't about several.
    pub fn parts(&self) -> Vec<(String, Self)> {
        if self.groups.is_empty() {
            return Vec::new();
        }
        let one = |group: Option<&Group>| {
            let of = group.map(|g| g.conditions.as_slice()).unwrap_or_default();
            let which = Which { group: group.map(|g| g.name.clone()), ..self.which };
            let how = Self { which, conditions: [of, &self.conditions].concat(), groups: Vec::new(), with_all: false, ..self.clone() };
            (group.map_or_else(|| ALL_ROWS.to_string(), |g| g.name.clone()), how)
        };
        self.with_all.then_some(None).into_iter().chain(self.groups.iter().map(Some)).map(one).collect()
    }

    /// Which rows were used, unless it was all of them.
    pub fn rows(&self) -> Option<String> {
        let words = || self.conditions.iter().map(|c| c.in_words(None)).collect::<Vec<_>>().join(" and ");
        let of = self.which.group.clone().or_else(|| (!self.conditions.is_empty()).then(words));
        let all = self.with_all.then_some(ALL_ROWS);
        let groups: Vec<&str> = all.into_iter().chain(self.analysis.iter().flat_map(Analysis::groups).chain(&self.groups).map(|g| g.name.as_str())).collect();
        if groups.is_empty() {
            return of;
        }
        let all = mimamsa_data::listed(&groups);
        Some(of.map_or(all.clone(), |of| format!("{all}, where {of}")))
    }
}

impl ResultSet {
    pub fn when(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(self.made)
    }
}

/// A model in a project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelSet {
    /// Stays the same when the name changes. No data has the same.
    pub id: u64,
    pub name: String,
    /// The data it is for. That may have been deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<u64>,
    pub model: Model,
}

/// Some data in a project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataSet {
    /// Stays the same when the name changes.
    pub id: u64,
    pub name: String,
    /// Where it came from, in words.
    #[serde(default)]
    pub source: String,
    /// What had to be changed or left out when it was imported.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub holds: Holds,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// People's answers, one row for each.
    Answers {
        rows: usize,
        variables: Vec<Kept>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        groups: Vec<Group>,
    },
    /// A covariance or correlation matrix, in a file of its own.
    Matrix { file: u64 },
}

/// A variable, and where its answers are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub file: u64,
    pub column: usize,
    #[serde(flatten)]
    pub variable: Variable,
}

impl DataSet {
    pub fn is_matrix(&self) -> bool {
        matches!(self.holds, Holds::Matrix { .. })
    }

    pub fn variables(&self) -> &[Kept] {
        if let Holds::Answers { variables, .. } = &self.holds { variables } else { &[] }
    }

    pub fn groups(&self) -> &[Group] {
        if let Holds::Answers { groups, .. } = &self.holds { groups } else { &[] }
    }

    fn files(&self) -> Vec<u64> {
        match &self.holds {
            Holds::Answers { variables, .. } => variables.iter().map(|v| v.file).collect(),
            Holds::Matrix { file } => vec![*file],
        }
    }
}

impl Document {
    pub fn find(&self, name: &str) -> Result<&DataSet, String> {
        self.data.iter().find(|d| d.name == name).ok_or_else(|| match self.data.iter().find(|d| d.name.eq_ignore_ascii_case(name.trim())) {
            Some(close) => format!("There is no data called {name} in this project. Did you mean {}?", close.name),
            None => format!("There is no data called {name} in this project."),
        })
    }

    pub fn get(&self, id: u64) -> Option<&DataSet> {
        self.data.iter().find(|d| d.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Result<&mut DataSet, String> {
        self.data.iter_mut().find(|d| d.id == id).ok_or_else(|| "This data isn't in the project any more.".into())
    }

    /// The variables and groups of some answers, to change them.
    pub fn answers_mut(&mut self, id: u64) -> Result<(&mut Vec<Kept>, &mut Vec<Group>), String> {
        match &mut self.get_mut(id)?.holds {
            Holds::Answers { variables, groups, .. } => Ok((variables, groups)),
            Holds::Matrix { .. } => Err(MATRIX.into()),
        }
    }

    /// The name that was asked for, if no other data has it. Without one, the
    /// other name, with a number behind it if that is taken.
    pub fn new_name(&self, asked: Option<&str>, otherwise: &str) -> Result<String, String> {
        let taken = |name: &str| self.data.iter().any(|d| d.name == name);
        if let Some(name) = asked.map(tidy).filter(|n| !n.is_empty()) {
            return if taken(&name) { Err(format!("There is already data called {name}. Choose another name.")) } else { Ok(name) };
        }
        let otherwise = Some(tidy(otherwise)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Data".into());
        if !taken(&otherwise) {
            return Ok(otherwise);
        }
        Ok((2..).map(|n| format!("{otherwise} {n}")).find(|n| !taken(n)).unwrap_or_default())
    }

    fn next(&mut self) -> u64 {
        let ids = self.data.iter().map(|d| d.id).chain(self.models.iter().map(|m| m.id)).chain(self.results.iter().map(|r| r.id));
        self.last = ids.max().unwrap_or(0).max(self.last) + 1;
        self.last
    }

    /// Adds data and says which number it got.
    pub fn add(&mut self, name: String, source: String, notes: Vec<String>, holds: Holds) -> u64 {
        let id = self.next();
        self.data.push(DataSet { id, name, source, notes, holds });
        id
    }

    pub fn find_model(&self, name: &str) -> Result<&ModelSet, String> {
        self.models.iter().find(|m| m.name == name).ok_or_else(|| match self.models.iter().find(|m| m.name.eq_ignore_ascii_case(name.trim())) {
            Some(close) => format!("There is no model called {name} in this project. Did you mean {}?", close.name),
            None => format!("There is no model called {name} in this project."),
        })
    }

    pub fn model(&self, id: u64) -> Option<&ModelSet> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn model_mut(&mut self, id: u64) -> Result<&mut ModelSet, String> {
        self.models.iter_mut().find(|m| m.id == id).ok_or_else(|| NO_MODEL.into())
    }

    /// The name that was asked for, if no other model has it. Without one, the
    /// other name, with a number behind it if that is taken.
    pub fn new_model_name(&self, asked: Option<&str>, otherwise: &str) -> Result<String, String> {
        let taken = |name: &str| self.models.iter().any(|m| m.name == name);
        if let Some(name) = asked.map(tidy).filter(|n| !n.is_empty()) {
            return if taken(&name) { Err(format!("There is already a model called {name}. Choose another name.")) } else { Ok(name) };
        }
        if !taken(otherwise) {
            return Ok(otherwise.into());
        }
        Ok((2..).map(|n| format!("{otherwise} {n}")).find(|n| !taken(n)).unwrap_or_default())
    }

    /// Adds a model and says which number it got.
    pub fn add_model(&mut self, name: String, data: Option<u64>, model: Model) -> u64 {
        let id = self.next();
        self.models.push(ModelSet { id, name, data, model });
        id
    }

    pub fn find_result(&self, name: &str) -> Result<&ResultSet, String> {
        self.results.iter().find(|r| r.name == name).ok_or_else(|| match self.results.iter().find(|r| r.name.eq_ignore_ascii_case(name.trim())) {
            Some(close) => format!("There are no results called {name} in this project. Did you mean {}?", close.name),
            None => format!("There are no results called {name} in this project."),
        })
    }

    pub fn result(&self, id: u64) -> Option<&ResultSet> {
        self.results.iter().find(|r| r.id == id)
    }

    /// The name that was asked for, if no other results have it. Without one,
    /// the other name, with a number behind it if that is taken.
    pub fn new_result_name(&self, asked: Option<&str>, otherwise: &str) -> Result<String, String> {
        let taken = |name: &str| self.results.iter().any(|r| r.name == name);
        if let Some(name) = asked.map(tidy).filter(|n| !n.is_empty()) {
            return if taken(&name) { Err(format!("There are already results called {name}. Choose another name.")) } else { Ok(name) };
        }
        if !taken(otherwise) {
            return Ok(otherwise.into());
        }
        Ok((2..).map(|n| format!("{otherwise} {n}")).find(|n| !taken(n)).unwrap_or_default())
    }
}

pub const NO_RESULT: &str = "These results aren't in the project any more.";

pub const NO_MODEL: &str = "This model isn't in the project any more.";

pub const MATRIX: &str = "This data is a matrix. It has no rows of answers to work with.";

/// What a name can't have in it if every system is to take it for a folder.
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// The name as a folder can have it.
pub fn folder_name(name: &str) -> Result<String, String> {
    let name = tidy(name);
    let reserved = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str());
    if name.is_empty() {
        Err("Give the project a name.".into())
    } else if let Some(c) = name.chars().find(|c| FORBIDDEN.contains(c) || c.is_control()) {
        Err(format!("A project's name can't have {c} in it."))
    } else if name.starts_with('.') || name.ends_with('.') {
        Err("A project's name can't start or end with a dot.".into())
    } else if name.len() > 120 || reserved {
        Err(if reserved { format!("A project can't be called {name}. Choose another name.") } else { "This name is too long.".into() })
    } else {
        Ok(name)
    }
}

/// The nearest name to this one that a new project in this folder can have.
pub fn free_name(projects: &Path, wanted: &str) -> String {
    let wanted: String = wanted.chars().map(|c| if FORBIDDEN.contains(&c) || c.is_control() { ' ' } else { c }).take(100).collect();
    let wanted = folder_name(wanted.trim_matches(['.', ' '])).unwrap_or_else(|_| "Project".into());
    if !projects.join(&wanted).exists() {
        return wanted;
    }
    (2..).map(|n| format!("{wanted} {n}")).find(|n| !projects.join(n).exists()).unwrap_or_default()
}

struct Step {
    /// What was done, such as "Rename QUAL1".
    what: String,
    /// How things were on the other side of it.
    document: Arc<Document>,
}

/// An open project.
pub struct Project {
    folder: PathBuf,
    pub document: Arc<Document>,
    before: Vec<Step>,
    after: Vec<Step>,
    /// The file as it was when it was last read or written here.
    seen: Option<(SystemTime, u64)>,
    columns: HashMap<u64, Arc<Vec<Column>>>,
    /// Answers put together for the document as it is now.
    ready: HashMap<u64, Arc<Data>>,
    matrices: HashMap<u64, Arc<Matrix>>,
    reports: HashMap<u64, Arc<Report>>,
    /// Held as long as the project is open, so that other windows leave its files alone.
    lock: Option<File>,
}

impl Project {
    /// Makes a new project in the folder for projects, and opens it.
    pub fn create(projects: &Path, name: &str) -> Result<Self, String> {
        let name = folder_name(name)?;
        let folder = projects.join(&name);
        if folder.exists() {
            return Err(format!("There is already a project called {name}. Choose another name."));
        }
        let trouble = |e: std::io::Error| format!("The project couldn't be made in {}: {e}", folder.display());
        fs::create_dir_all(folder.join("data")).map_err(trouble)?;
        let made = write(&folder, &Document { format: 1, revision: 1, ..Document::default() }).and_then(|()| Self::open(&folder));
        if made.is_err() {
            // The folder is new, so there is nothing of anyone's in it.
            let _ = fs::remove_dir_all(&folder);
        }
        made
    }

    pub fn open(folder: &Path) -> Result<Self, String> {
        let (document, seen) = read(folder)?;
        let mut project = Self {
            folder: folder.to_path_buf(),
            document: Arc::new(document),
            before: Vec::new(),
            after: Vec::new(),
            seen,
            columns: HashMap::new(),
            ready: HashMap::new(),
            matrices: HashMap::new(),
            reports: HashMap::new(),
            lock: File::create(folder.join("data").join(".open")).ok(),
        };
        project.sweep();
        Ok(project)
    }

    pub fn name(&self) -> String {
        name_of(&self.folder)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The folder's part that holds the answers, for jobs that write some.
    pub fn files(&self) -> Files {
        Files(self.folder.join("data"))
    }

    /// Deletes files that nothing needs any more, unless another window has
    /// the project open: it may still take a step back to them.
    fn sweep(&mut self) {
        let Some(lock) = &self.lock else { return };
        if lock.try_lock().is_ok() {
            let used: HashSet<u64> = self.document.data.iter().flat_map(DataSet::files).chain(self.document.results.iter().map(|r| r.file)).collect();
            for entry in fs::read_dir(self.folder.join("data")).into_iter().flatten().flatten() {
                let path = entry.path();
                let number = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u64>().ok());
                if number.is_some_and(|n| !used.contains(&n)) && path.extension().is_some_and(|e| ["arrow", "json", "new"].iter().any(|x| e == *x)) {
                    let _ = fs::remove_file(path);
                }
            }
            let _ = lock.unlock();
        }
        let _ = lock.try_lock_shared();
    }

    /// Takes over what another window changed. True if there was something.
    pub fn refresh(&mut self) -> Result<bool, String> {
        let now = stamp(&self.folder);
        if now.is_some() && now == self.seen {
            return Ok(false);
        }
        let (document, seen) = read(&self.folder)?;
        self.seen = seen;
        if document.revision == self.document.revision {
            return Ok(false);
        }
        self.document = Arc::new(document);
        // The steps taken here don't fit any more.
        (self.before, self.after) = (Vec::new(), Vec::new());
        self.ready.clear();
        Ok(true)
    }

    /// Changes something and saves it. An error leaves all as it was.
    pub fn change<T>(&mut self, what: impl Into<String>, edit: impl FnOnce(&mut Document) -> Result<T, String>) -> Result<T, String> {
        self.refresh()?;
        let mut new = (*self.document).clone();
        let result = edit(&mut new)?;
        if new != *self.document {
            let document = self.replace(new)?;
            self.after.clear();
            self.before.push(Step { what: what.into(), document });
            if self.before.len() > STEPS {
                self.before.remove(0);
            }
        }
        Ok(result)
    }

    /// Saves another document in place of this one, which is given back.
    fn replace(&mut self, mut new: Document) -> Result<Arc<Document>, String> {
        new.revision = self.document.revision + 1;
        new.last = new.last.max(self.document.last);
        let laid_down = |m: &ModelSet| !m.model.constraints.is_empty() || !m.model.error_covariances.is_empty();
        let copula = |m: &ModelSet| m.model.paths.iter().any(|p| p.copula);
        let builds_on = |r: &ResultSet| r.how.analysis.is_some() || r.how.pls.weight.is_some();
        // Who reads only older ones would take another estimator for maximum likelihood.
        let estimates = |r: &ResultSet| r.how.cbsem.as_ref().is_some_and(|cb| cb.estimator != Estimator::Ml) || r.how.analysis.as_ref().is_some_and(Analysis::is_covariance_based);
        // And would leave these out without a word.
        let further = |r: &ResultSet| {
            let of_data = r.how.procedure.as_ref().is_some_and(|p| p.settings.contains_key("copulas"));
            let of_model = match &r.how.analysis {
                Some(Analysis::Predict(p) | Analysis::Compare { predict: p, .. }) => p.antecedents != Antecedents::Earliest,
                Some(Analysis::Process(_)) => new.models.iter().any(|m| m.id == r.model && copula(m)),
                _ => false,
            };
            of_data || of_model || !r.how.pls.starting_weights.is_empty() || !r.how.groups.is_empty()
        };
        new.format = match (new.results.is_empty(), new.models.is_empty()) {
            _ if new.results.iter().any(|r| !r.how.compared.is_empty()) => FORMAT,
            _ if new.results.iter().any(further) => 8,
            _ if new.results.iter().any(|r| r.how.procedure.is_some()) => 7,
            _ if new.results.iter().any(estimates) => 6,
            _ if new.results.iter().any(builds_on) || new.models.iter().any(copula) => 5,
            _ if new.results.iter().any(|r| r.how.cbsem.is_some()) || new.models.iter().any(laid_down) => 4,
            (false, _) => 3,
            (true, false) => 2,
            (true, true) => 1,
        };
        write(&self.folder, &new)?;
        self.seen = stamp(&self.folder);
        self.ready.clear();
        Ok(std::mem::replace(&mut self.document, Arc::new(new)))
    }

    /// Adds results and says which number they got. That is no step of its own:
    /// taking back a change to a model doesn't take results away.
    pub fn add_results(&mut self, asked: Option<&str>, otherwise: &str, mut set: ResultSet) -> Result<u64, String> {
        self.refresh()?;
        let mut new = (*self.document).clone();
        set.name = new.new_result_name(asked, otherwise)?;
        set.id = new.next();
        new.results.push(set.clone());
        let last = new.last;
        self.replace(new)?;
        for step in self.before.iter_mut().chain(&mut self.after) {
            let document = Arc::make_mut(&mut step.document);
            document.last = document.last.max(last);
            document.results.push(set.clone());
        }
        Ok(set.id)
    }

    /// Takes the last change back and says which one that was.
    pub fn undo(&mut self) -> Result<String, String> {
        self.refresh()?;
        let step = self.before.pop().ok_or("There is nothing to undo.")?;
        let document = self.replace((*step.document).clone())?;
        self.after.push(Step { what: step.what.clone(), document });
        Ok(step.what)
    }

    pub fn redo(&mut self) -> Result<String, String> {
        self.refresh()?;
        let step = self.after.pop().ok_or("There is nothing to redo.")?;
        let document = self.replace((*step.document).clone())?;
        self.before.push(Step { what: step.what.clone(), document });
        Ok(step.what)
    }

    /// What would be undone and redone next.
    pub fn steps(&self) -> (Option<&str>, Option<&str>) {
        (self.before.last().map(|s| s.what.as_str()), self.after.last().map(|s| s.what.as_str()))
    }

    /// Gives the project another name, and so its folder.
    pub fn rename(&mut self, name: &str) -> Result<(), String> {
        let name = folder_name(name)?;
        let new = self.folder.with_file_name(&name);
        if new == self.folder {
            return Ok(());
        }
        // On most computers "survey" and "Survey" are the same folder.
        if new.exists() && !self.name().eq_ignore_ascii_case(&name) {
            return Err(format!("There is already a project called {name}. Choose another name."));
        }
        fs::rename(&self.folder, &new).map_err(|e| format!("The project's folder can't be renamed: {e}"))?;
        self.folder = new;
        Ok(())
    }

    /// Some answers with their variables, ready to work with.
    pub fn data(&mut self, id: u64) -> Result<Arc<Data>, String> {
        if let Some(data) = self.ready.get(&id) {
            return Ok(data.clone());
        }
        let set = self.document.get(id).ok_or("This data isn't in the project any more.")?;
        let Holds::Answers { rows, variables, .. } = &set.holds else { return Err(MATRIX.into()) };
        let mut data = Data { rows: *rows, variables: Vec::with_capacity(variables.len()), columns: Vec::with_capacity(variables.len()) };
        for kept in variables {
            let file = match self.columns.get(&kept.file) {
                Some(file) => file.clone(),
                None => {
                    let opened = Arc::new(store::open(&self.folder.join("data").join(format!("{}.arrow", kept.file)))?);
                    self.columns.insert(kept.file, opened.clone());
                    opened
                }
            };
            let column = file.get(kept.column).filter(|c| c.len() == *rows).ok_or_else(|| format!("The answers to {} are missing from the project's folder.", kept.variable.name))?;
            data.variables.push(kept.variable.clone());
            data.columns.push(column.clone());
        }
        let data = Arc::new(data);
        self.ready.insert(id, data.clone());
        Ok(data)
    }

    pub fn matrix(&mut self, id: u64) -> Result<Arc<Matrix>, String> {
        let set = self.document.get(id).ok_or("This data isn't in the project any more.")?;
        let Holds::Matrix { file } = set.holds else { return Err("This data has rows of answers. It isn't a matrix.".into()) };
        if let Some(matrix) = self.matrices.get(&file) {
            return Ok(matrix.clone());
        }
        let path = self.folder.join("data").join(format!("{file}.json"));
        let matrix: Arc<Matrix> = Arc::new(parse(&path)?);
        self.matrices.insert(file, matrix.clone());
        Ok(matrix)
    }

    /// What was calculated.
    pub fn report(&mut self, id: u64) -> Result<Arc<Report>, String> {
        let file = self.document.result(id).ok_or(NO_RESULT)?.file;
        if let Some(report) = self.reports.get(&file) {
            return Ok(report.clone());
        }
        let report: Report = parse(&self.folder.join("data").join(format!("{file}.json")))?;
        if report.format > mimamsa_report::FORMAT {
            return Err("These results were made with a newer version of Mimamsa. Update the app to see them.".into());
        }
        let report = Arc::new(report);
        self.reports.insert(file, report.clone());
        Ok(report)
    }

    /// The same, if it was read already.
    pub(crate) fn known_report(&self, id: u64) -> Option<Arc<Report>> {
        self.reports.get(&self.document.result(id)?.file).cloned()
    }

    /// The names of some data's variables, with their scales. What is in a
    /// matrix is metric.
    pub fn scales(&mut self, id: u64) -> Result<Vec<(String, Scale)>, String> {
        let set = self.document.get(id).ok_or("This data isn't in the project any more.")?;
        if set.is_matrix() {
            return Ok(self.matrix(id)?.names.iter().map(|n| (n.clone(), Scale::Metric)).collect());
        }
        Ok(set.variables().iter().map(|v| (v.variable.name.clone(), v.variable.scale)).collect())
    }

    /// What is in the way of calculating a model.
    pub(crate) fn check(&mut self, set: &ModelSet) -> Checked {
        let Some(id) = set.data.filter(|id| self.document.get(*id).is_some()) else { return Checked { problems: set.model.problems(None), ..Checked::default() } };
        let rows = self.document.get(id).is_some_and(|d| !d.is_matrix());
        let scales: HashMap<String, Scale> = self.scales(id).unwrap_or_default().into_iter().collect();
        let known = Known { scale: &|name| scales.get(name).copied(), rows };
        let names = set.model.constructs.iter().flat_map(|c| &c.indicators).map(|i| &i.name);
        let wrong = names.filter(|name| trouble(name, &known).is_some()).cloned().collect();
        Checked { problems: set.model.problems(Some(&known)), wrong }
    }
}

/// A new project for data that is still being saved. Unless it is kept, it
/// goes away again, so that a job that fails or is cancelled leaves nothing.
pub struct Fresh(Option<Project>);

impl Fresh {
    pub fn create(projects: &Path, name: &str) -> Result<Self, String> {
        Project::create(projects, name).map(|p| Self(Some(p)))
    }

    pub fn keep(mut self) -> Option<Project> {
        self.0.take()
    }
}

impl std::ops::Deref for Fresh {
    type Target = Project;

    fn deref(&self) -> &Project {
        self.0.as_ref().expect("only keeping it takes it out")
    }
}

impl Drop for Fresh {
    fn drop(&mut self) {
        if let Some(project) = self.0.take() {
            let folder = project.folder().to_path_buf();
            drop(project);
            let _ = fs::remove_dir_all(folder);
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        // The steps back end with the window, and so does the need for their files.
        if let Some(lock) = &self.lock {
            let _ = lock.unlock();
        }
        self.sweep();
    }
}

/// Where a project's answers are written. Jobs take a copy along.
#[derive(Clone, Debug)]
pub struct Files(PathBuf);

impl Files {
    pub fn of(folder: &Path) -> Self {
        Self(folder.join("data"))
    }

    /// Takes the next free number for a file with this ending.
    fn next(&self, ending: &str) -> Result<(u64, PathBuf), String> {
        let trouble = |e: std::io::Error| format!("The data can't be saved in {}: {e}", self.0.display());
        let numbers = fs::read_dir(&self.0).map_err(trouble)?.flatten().filter_map(|e| e.path().file_stem()?.to_str()?.parse::<u64>().ok());
        let mut number = numbers.max().unwrap_or(0) + 1;
        loop {
            let path = self.0.join(format!("{number}.{ending}"));
            // Another job may want the same one at this moment. Only one gets it.
            match File::create_new(&path) {
                Ok(_) => return Ok((number, path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(trouble(e)),
            }
        }
    }

    /// Writes variables to a new file and says where each of them is.
    pub fn save(&self, variables: Vec<Variable>, columns: &[Column]) -> Result<Vec<Kept>, String> {
        let (file, path) = self.next("arrow")?;
        let names: Vec<&str> = variables.iter().map(|v| v.name.as_str()).collect();
        store::save(&path, &names, columns).inspect_err(|_| drop(fs::remove_file(&path)))?;
        Ok(variables.into_iter().enumerate().map(|(column, variable)| Kept { file, column, variable }).collect())
    }

    pub fn save_matrix(&self, matrix: &Matrix) -> Result<u64, String> {
        let (file, path) = self.next("json")?;
        let text = serde_json::to_string(matrix).map_err(|e| e.to_string())?;
        fs::write(&path, text).map_err(|e| format!("The matrix can't be saved in {}: {e}", path.display()))?;
        Ok(file)
    }

    pub fn save_report(&self, report: &Report) -> Result<u64, String> {
        let (file, path) = self.next("json")?;
        let text = serde_json::to_string(report).map_err(|e| e.to_string())?;
        fs::write(&path, text).map_err(|e| format!("The results can't be saved in {}: {e}", path.display()))?;
        Ok(file)
    }
}

pub fn name_of(folder: &Path) -> String {
    folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn stamp(folder: &Path) -> Option<(SystemTime, u64)> {
    let about = fs::metadata(folder.join(FILE)).ok()?;
    Some((about.modified().ok()?, about.len()))
}

fn parse<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{} can't be opened: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} is damaged: {e}", path.display()))
}

fn read(folder: &Path) -> Result<(Document, Option<(SystemTime, u64)>), String> {
    #[derive(Deserialize)]
    struct Head {
        format: u32,
    }
    if !folder.join(FILE).exists() {
        return Err(format!("There is no project in {}. It may have been moved, renamed or deleted.", folder.display()));
    }
    // Looked at first, so that a change made while reading isn't missed.
    let seen = stamp(folder);
    let head: Head = parse(&folder.join(FILE))?;
    if head.format > FORMAT {
        return Err(format!("{} was made with a newer version of Mimamsa. Update the app to open it.", name_of(folder)));
    }
    Ok((parse(&folder.join(FILE))?, seen))
}

fn write(folder: &Path, document: &Document) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        // Written beside it first, so a crash can't leave half a file.
        let new = folder.join("project.new");
        fs::write(&new, serde_json::to_string_pretty(document)?)?;
        fs::rename(&new, folder.join(FILE))
    };
    write().map_err(|e| format!("The project couldn't be saved in {}: {e}", folder.display()))
}

/// A project in the folder for projects.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub name: String,
    pub folder: PathBuf,
    /// The names of its data.
    pub data: Vec<String>,
    /// The names of its models.
    pub models: Vec<String>,
    /// The names of its results.
    pub results: Vec<String>,
    pub changed: SystemTime,
}

/// The names of a project's data, models and results.
type Contents = [Vec<String>; 3];

/// The projects there are.
#[derive(Default)]
pub struct Shelf {
    /// Those looked at before, with how their files were then.
    known: HashMap<PathBuf, ((SystemTime, u64), Contents)>,
    pub list: Vec<Listed>,
}

impl Shelf {
    /// Looks again. Only files that have changed are read.
    pub fn look(&mut self, projects: &Path) {
        #[derive(Deserialize)]
        struct Named {
            name: String,
        }
        #[derive(Deserialize)]
        struct Names {
            #[serde(default)]
            data: Vec<Named>,
            #[serde(default)]
            models: Vec<Named>,
            #[serde(default)]
            results: Vec<Named>,
        }
        let mut list = Vec::new();
        for entry in fs::read_dir(projects).into_iter().flatten().flatten() {
            let folder = entry.path();
            let Some(now) = stamp(&folder) else { continue };
            let [data, models, results] = match self.known.get(&folder) {
                Some((then, names)) if *then == now => names.clone(),
                _ => {
                    let names: Names = parse(&folder.join(FILE)).unwrap_or(Names { data: Vec::new(), models: Vec::new(), results: Vec::new() });
                    let names: Contents = [names.data, names.models, names.results].map(|all| all.into_iter().map(|n| n.name).collect());
                    self.known.insert(folder.clone(), (now, names.clone()));
                    names
                }
            };
            list.push(Listed { name: name_of(&folder), folder, data, models, results, changed: now.0 });
        }
        list.sort_by_cached_key(|p| p.name.to_lowercase());
        self.list = list;
    }

    pub fn find(&self, name: &str) -> Result<&Listed, String> {
        let named = |same: fn(&str, &str) -> bool| self.list.iter().find(|p| same(&p.name, name.trim()));
        named(|a, b| a == b).ok_or_else(|| match named(|a, b| a.eq_ignore_ascii_case(b)) {
            Some(close) => format!("There is no project called {name}. Did you mean {}?", close.name),
            None => format!("There is no project called {name}."),
        })
    }
}

#[cfg(test)]
mod tests {
    use mimamsa_data::MatrixKind;

    use super::*;

    struct Place(PathBuf);

    impl Place {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("mimamsa-project-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn add(project: &mut Project, name: &str, values: &[f64]) -> u64 {
        let kept = project.files().save(vec![Variable::new("a")], &[Column::from_numbers(values)]).unwrap();
        project.change(format!("Add {name}"), |d| Ok(d.add(name.into(), String::new(), Vec::new(), Holds::Answers { rows: values.len(), variables: kept, groups: Vec::new() }))).unwrap()
    }

    fn files(project: &Project) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(project.folder().join("data")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n != ".open").collect();
        names.sort();
        names
    }

    #[test]
    fn a_new_project_stays_only_if_it_is_kept() {
        let place = Place::new("fresh");
        let given_up = Fresh::create(&place.0, "Given up").unwrap();
        given_up.files().save(vec![Variable::new("a")], &[Column::from_numbers(&[1.0])]).unwrap();
        let folder = given_up.folder().to_path_buf();
        assert!(folder.exists());
        drop(given_up);
        assert!(!folder.exists(), "nothing stays of a job that didn't end well");
        let kept = Fresh::create(&place.0, "Kept").unwrap().keep().unwrap();
        assert!(kept.folder().join(FILE).exists());
    }

    #[test]
    fn a_project_comes_back_as_it_was_left() {
        let place = Place::new("back");
        let mut p = Project::create(&place.0, " Shop  survey ").unwrap();
        assert_eq!(p.name(), "Shop survey");
        let id = add(&mut p, "answers", &[1.0, f64::NAN, 3.0]);
        p.change("Label a", |d| {
            d.answers_mut(id)?.0[0].variable.label = "How often?".into();
            Ok(())
        })
        .unwrap();
        let folder = p.folder().to_path_buf();
        drop(p);
        let mut p = Project::open(&folder).unwrap();
        let data = p.data(id).unwrap();
        assert_eq!((data.rows, data.variables[0].label.as_str(), data.columns[0].number(2)), (3, "How often?", 3.0));
        assert!(data.columns[0].number(1).is_nan());
        assert_eq!(p.steps(), (None, None));
        assert!(Project::create(&place.0, "Shop survey").is_err_and(|e| e.contains("already")));
    }

    #[test]
    fn steps_are_undone_and_redone() {
        let place = Place::new("steps");
        let mut p = Project::create(&place.0, "p").unwrap();
        let first = add(&mut p, "one", &[1.0]);
        let second = add(&mut p, "two", &[2.0]);
        assert_ne!(first, second);
        assert_eq!(p.steps(), (Some("Add two"), None));
        assert_eq!(p.undo().unwrap(), "Add two");
        assert_eq!((p.document.data.len(), p.steps()), (1, (Some("Add one"), Some("Add two"))));
        assert_eq!(p.redo().unwrap(), "Add two");
        assert_eq!(p.data(second).unwrap().columns[0].number(0), 2.0);
        assert!(p.redo().is_err());

        // Something else done in between ends what could be redone.
        p.undo().unwrap();
        let third = add(&mut p, "three", &[3.0]);
        assert!(third > second, "numbers aren't given twice");
        assert!(p.redo().is_err());
        assert!(p.change("Nothing", |_| Ok(())).is_ok());
        assert_eq!(p.steps().0, Some("Add three"), "what changes nothing is no step");
        assert!(
            p.change("Fail", |d| {
                d.data.clear();
                Err::<(), _>("no".into())
            })
            .is_err()
        );
        assert_eq!(p.document.data.len(), 2, "an error changes nothing");
    }

    #[test]
    fn files_go_when_no_step_leads_back_to_them() {
        let place = Place::new("files");
        let mut p = Project::create(&place.0, "p").unwrap();
        add(&mut p, "one", &[1.0]);
        add(&mut p, "two", &[2.0]);
        p.change("Delete one", |d| {
            d.data.remove(0);
            Ok(())
        })
        .unwrap();
        assert_eq!(files(&p), ["1.arrow", "2.arrow"], "it can still be undone");
        let folder = p.folder().to_path_buf();
        let other = Project::open(&folder).unwrap();
        assert_eq!(files(&p), ["1.arrow", "2.arrow"], "another window leaves them alone");
        p.undo().unwrap();
        assert_eq!(p.data(1).unwrap().columns[0].number(0), 1.0);
        p.redo().unwrap();
        drop(other);
        assert_eq!(files(&p), ["1.arrow", "2.arrow"]);
        drop(p);
        assert_eq!(files(&Project::open(&folder).unwrap()), ["2.arrow"]);
    }

    #[test]
    fn two_windows_see_each_others_changes() {
        let place = Place::new("windows");
        let mut a = Project::create(&place.0, "p").unwrap();
        let mut b = Project::open(a.folder()).unwrap();
        add(&mut a, "one", &[1.0]);
        assert_eq!(b.refresh(), Ok(true));
        assert_eq!((b.document.data.len(), b.refresh()), (1, Ok(false)));
        add(&mut b, "two", &[2.0]);
        // Without looking first, a still doesn't write over what b did.
        add(&mut a, "three", &[3.0]);
        assert_eq!(a.document.data.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["one", "two", "three"]);
        assert_eq!(a.steps().0, Some("Add three"));
        fs::remove_dir_all(a.folder()).unwrap();
        assert!(b.refresh().is_err_and(|e| e.contains("moved, renamed or deleted")));
    }

    #[test]
    fn projects_are_listed_and_renamed() {
        let place = Place::new("list");
        let mut p = Project::create(&place.0, "beta").unwrap();
        add(&mut p, "one", &[1.0]);
        drop(Project::create(&place.0, "Alpha").unwrap());
        fs::create_dir_all(place.0.join("no project")).unwrap();
        let mut shelf = Shelf::default();
        shelf.look(&place.0);
        assert_eq!(shelf.list.iter().map(|p| (p.name.as_str(), p.data.len())).collect::<Vec<_>>(), [("Alpha", 0), ("beta", 1)]);
        assert!(shelf.find("alpha").is_err_and(|e| e.contains("Did you mean Alpha")));

        assert!(p.rename("Alpha").is_err());
        p.rename("Gamma").unwrap();
        assert_eq!(p.data(1).unwrap().rows, 1);
        add(&mut p, "two", &[1.0]);
        p.rename("gamma").unwrap();
        shelf.look(&place.0);
        assert_eq!(shelf.list.iter().map(|p| (p.name.as_str(), p.data.len())).collect::<Vec<_>>(), [("Alpha", 0), ("gamma", 2)]);
        shelf.look(&place.0.join("nowhere"));
        assert!(shelf.list.is_empty());
    }

    #[test]
    fn names_fit_every_system() {
        assert_eq!(folder_name("  Müller & Söhne (2026) "), Ok("Müller & Söhne (2026)".into()));
        for wrong in ["", "a/b", "a:b", "..", ".hidden", "con", "what?"] {
            assert!(folder_name(wrong).is_err(), "{wrong}");
        }
        let place = Place::new("names");
        assert_eq!(free_name(&place.0, "survey: wave 1/2"), "survey wave 1 2");
        drop(Project::create(&place.0, "survey").unwrap());
        assert_eq!((free_name(&place.0, "survey"), free_name(&place.0, "...")), ("survey 2".into(), "Project".into()));
        let mut d = Document::default();
        d.add("a".into(), String::new(), Vec::new(), Holds::Matrix { file: 1 });
        assert_eq!((d.new_name(None, "a"), d.new_name(Some(" b "), "a")), (Ok("a 2".into()), Ok("b".into())));
        assert!(d.new_name(Some("a"), "x").is_err());
    }

    #[test]
    fn matrices_are_kept_too() {
        let place = Place::new("matrix");
        let mut p = Project::create(&place.0, "p").unwrap();
        let m = Matrix { kind: MatrixKind::Correlation, cases: 100, names: vec!["a".into(), "b".into()], values: vec![vec![1.0, 0.5], vec![0.5, 1.0]], means: None, deviations: None };
        let file = p.files().save_matrix(&m).unwrap();
        let id = p.change("Add m", |d| Ok(d.add("m".into(), String::new(), Vec::new(), Holds::Matrix { file }))).unwrap();
        assert_eq!(*p.matrix(id).unwrap(), m);
        assert!(p.data(id).is_err_and(|e| e.contains("matrix")));
    }

    #[test]
    fn models_are_kept_with_the_data() {
        let place = Place::new("models");
        let mut p = Project::create(&place.0, "p").unwrap();
        let data = add(&mut p, "one", &[1.0]);
        let format = |p: &Project| fs::read_to_string(p.folder().join(FILE)).unwrap().contains("\"format\": 1");
        assert!(format(&p), "older versions of the app can open it");
        let mut model = Model::default();
        model.add_construct(Some("A"), &["a".into()], None).unwrap();
        let id = p.change("New model", |d| Ok(d.add_model("m".into(), Some(data), model.clone()))).unwrap();
        assert!(id > data && !format(&p));
        let folder = p.folder().to_path_buf();
        drop(p);
        let mut p = Project::open(&folder).unwrap();
        assert_eq!(p.document.model(id).unwrap().model, model);
        assert_eq!((p.document.new_model_name(None, "m"), p.document.new_model_name(Some("m"), "x").is_err()), (Ok("m 2".into()), true));
        assert!(p.document.find_model("M").is_err_and(|e| e.contains("Did you mean m?")));
        assert_eq!(add(&mut p, "two", &[1.0]), id + 1, "data and models never have the same number");
        let mut shelf = Shelf::default();
        shelf.look(&place.0);
        assert_eq!(shelf.list[0].models, ["m"]);

        let set = p.document.model(id).unwrap().clone();
        assert_eq!(p.check(&set).problems.len(), 1, "it isn't connected to anything");
        p.change("Delete one", |d| {
            d.data.retain(|d| d.id != data);
            Ok(())
        })
        .unwrap();
        assert!(p.check(&set).problems[0].text.contains("no data"));
    }

    #[test]
    fn results_outlive_what_is_undone() {
        let place = Place::new("results");
        let mut p = Project::create(&place.0, "p").unwrap();
        let data = add(&mut p, "one", &[1.0]);
        let model = p.change("New model", |d| Ok(d.add_model("m".into(), Some(data), Model::default()))).unwrap();
        let report = Report { format: 1, method: "PLS-SEM".into(), ..Report::default() };
        let calculate = |p: &mut Project, asked: Option<&str>| {
            let file = p.files().save_report(&report).unwrap();
            let set = ResultSet { id: 0, name: String::new(), file, method: "PLS-SEM".into(), model, data, made: 1, how: Calculation::default() };
            p.add_results(asked, "m, PLS-SEM", set)
        };
        let first = calculate(&mut p, None).unwrap();
        let second = calculate(&mut p, None).unwrap();
        assert!(calculate(&mut p, Some("m, PLS-SEM")).is_err_and(|e| e.contains("already")));
        assert_eq!((first, second), (model + 1, model + 2));
        assert_eq!(p.document.results.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["m, PLS-SEM", "m, PLS-SEM 2"]);
        assert_eq!(p.undo().unwrap(), "New model", "calculating is no step");
        assert_eq!((p.document.models.len(), p.document.results.len()), (0, 2));
        assert_eq!(*p.report(first).unwrap(), report);
        p.redo().unwrap();
        assert_eq!((p.document.models.len(), p.document.results.len()), (1, 2));
        p.change("Delete results", |d| {
            d.results.retain(|r| r.id != first);
            Ok(())
        })
        .unwrap();
        assert!(p.report(first).is_err());
        p.undo().unwrap();
        assert!(p.report(first).is_ok(), "deleted ones come back");
        p.redo().unwrap();

        let folder = p.folder().to_path_buf();
        drop(p);
        let mut p = Project::open(&folder).unwrap();
        assert_eq!(*p.report(second).unwrap(), report);
        assert_eq!(files(&p), ["1.arrow", "3.json"], "what belongs to nothing any more is gone");
        assert!(fs::read_to_string(folder.join(FILE)).unwrap().contains("\"format\": 3"));
        let mut shelf = Shelf::default();
        shelf.look(&place.0);
        assert_eq!(shelf.list[0].results, ["m, PLS-SEM 2"]);
    }

    #[test]
    fn newer_and_damaged_projects_are_not_touched() {
        let place = Place::new("newer");
        let p = Project::create(&place.0, "p").unwrap();
        let folder = p.folder().to_path_buf();
        drop(p);
        fs::write(folder.join(FILE), format!(r#"{{"format": {}, "revision": 1, "something": "new"}}"#, FORMAT + 1)).unwrap();
        assert!(Project::open(&folder).is_err_and(|e| e.contains("newer version")));
        fs::write(folder.join(FILE), "{ half").unwrap();
        assert!(Project::open(&folder).is_err_and(|e| e.contains("damaged")));
        assert_eq!(fs::read_to_string(folder.join(FILE)).unwrap(), "{ half");
    }
}
