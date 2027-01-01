//! Methods that work on the variables of some data, without a model that is
//! drawn first. Each one describes itself as a [`Procedure`]: its settings,
//! and which field stands for each of them. Its command, its pop-up window,
//! its place in menus and search, and calculating it again all come from that.
//!
//! To add one, implement [`Procedure`] for its settings, give it a [`Dialog`]
//! of the same name, and list it in [`OFFERS`].

mod basics;
mod factors;
mod necessity;
mod panel;
mod regression;
mod variance;

use std::sync::Arc;
use std::time::SystemTime;

use mimamsa_data::{Column, Data, Progress, Rows, Scale, Variable, matching};
use mimamsa_report::{About, Report};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::app::{App, Dialog, Front};
use crate::command::{Command, Effect, Object};
use crate::jobs::Later;
use crate::project::{Calculation, MATRIX, ResultSet};
use crate::results::{for_each, in_words};
use crate::tabs::Each;

pub(crate) use basics::{CompareMeans, Correlate, CrossTabulate, Describe, Frequencies};
pub(crate) use factors::{CheckReliability, FindFactors};
pub(crate) use necessity::Necessity;
pub(crate) use panel::RegressPanel;
pub(crate) use regression::{BootstrapRegression, Logistic, Regression};
pub(crate) use variance::{AnalyzeVariance, CompareMeasures};

/// Which variables a field offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fits {
    /// Those with numbers.
    Numbers,
    /// Those that put people into groups, as far as their kind says so.
    Groups,
    Any,
}

impl Fits {
    pub fn has(self, variable: &Variable) -> bool {
        match self {
            Self::Numbers => variable.scale != Scale::Text,
            Self::Groups => variable.scale != Scale::Metric,
            Self::Any => true,
        }
    }
}

/// What a setting is filled in with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// One variable. The text says what it means to choose none, if that may be.
    Variable(Fits, Option<&'static str>),
    /// Any number of variables, in a list.
    Variables(Fits),
    /// The same in a list that drops down, for what is often left empty.
    Others(Fits),
    /// Some of those that were chosen in another field.
    Among(&'static str),
    /// A value of the variable of another field, or of the two values that it has.
    Value(&'static str, &'static str),
    Number {
        from: f64,
        to: f64,
        step: f64,
    },
    Whole {
        from: u32,
        to: u32,
        step: f64,
    },
    /// Ten to the power of minus this.
    Power(u32, u32),
    /// One of a few: what the command calls them, and what people do.
    Choice(&'static [(&'static str, &'static str)]),
    /// Off and on, in words.
    Either(&'static str, &'static str),
    /// A number to begin chance with, or none.
    Seed,
}

/// A field of a pop-up window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Field {
    /// The argument of the command that it fills in.
    pub key: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub kind: Kind,
    /// Folded away with other settings that few people change.
    pub fine: bool,
    /// Only there while another field has one of these values.
    pub when: Option<(&'static str, &'static [&'static str])>,
}

impl Field {
    pub const fn new(key: &'static str, title: &'static str, about: &'static str, kind: Kind) -> Self {
        Self { key, title, about, kind, fine: false, when: None }
    }

    pub const fn fine(mut self) -> Self {
        self.fine = true;
        self
    }

    pub const fn when(mut self, key: &'static str, values: &'static [&'static str]) -> Self {
        self.when = Some((key, values));
        self
    }
}

const TAILS: Field = Field::new("one_tailed", "Test", "In one direction only if theory says whether effects are positive or negative.", Kind::Either("Two-tailed", "One-tailed"));
const LEVEL: Field = Field::new("level", "Significance level", "0.05 gives intervals of 95%.", Kind::Number { from: 0.001, to: 0.5, step: 0.01 });
const ADJUST: Field = Field::new(
    "adjust",
    "Adjustment for many tests",
    "The more tests, the more small p values by chance alone. Holm's method makes up for that.",
    Kind::Choice(&[("none", "None"), ("holm", "Holm"), ("bonferroni", "Bonferroni")]),
);
const SEED: Field = Field::new("seed", "Seed", "The same seed gives the same results again. Without one, a new one is chosen and noted in the results.", Kind::Seed);

/// New variables for the data, and for which rows they are.
pub(crate) type Made = (Rows, Vec<(Variable, Vec<f64>)>);

/// A method with its settings.
pub(crate) trait Procedure: Serialize + DeserializeOwned + JsonSchema + Default + Send + 'static {
    /// Its command, which is also the name of its pop-up window.
    const NAME: &'static str;
    const TITLE: &'static str;
    const ICON: &'static str;
    /// Other words that people look for it by.
    const ALSO: &'static str;
    const DIALOG: Dialog;
    /// What it is for, in its pop-up window.
    const HINT: &'static str;
    /// The same for AI, and when to use it.
    const ABOUT: &'static str;
    const FIELDS: &'static [Field];
    /// What it can add to the data, such as predictions. Empty for nothing.
    const ADDS: &'static str = "";
    /// The commands of other methods that people often go on with.
    const NEXT: &'static [&'static str] = &[];
    /// Whether it takes long however few rows there are.
    const LONG: bool = false;

    /// What is missing or out of range.
    fn check(&self) -> Result<(), String>;

    fn run(&self, about: &About, data: &Data, rows: &Rows, progress: &Progress) -> Result<Report, String>;

    /// What [`ADDS`](Self::ADDS) says.
    fn make(&self, _data: &Data, _rows: &Rows, _progress: &Progress) -> Result<Made, String> {
        Err(NOTHING_TO_ADD.into())
    }
}

pub(crate) const NOTHING_TO_ADD: &str = "These results have nothing that could be added to the data.";

/// A method whose settings are only known by their names.
pub(crate) struct Offer {
    pub name: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub hint: &'static str,
    pub dialog: Dialog,
    pub fields: &'static [Field],
    pub adds: &'static str,
    pub next: &'static [&'static str],
    pub long: bool,
    command: fn() -> Command,
    pub defaults: fn() -> Object,
    /// Says what these settings lack, or gives them in full.
    pub check: fn(&Object) -> Result<Object, String>,
    run: fn(&Object, &About, &Data, &Rows, &Progress) -> Result<Report, String>,
    make: fn(&Object, &Data, &Rows, &Progress) -> Result<Made, String>,
}

/// All of them, in the order of the menu.
pub(crate) static OFFERS: [Offer; 14] = [
    Offer::of::<Describe>(),
    Offer::of::<Frequencies>(),
    Offer::of::<CrossTabulate>(),
    Offer::of::<Correlate>(),
    Offer::of::<CompareMeans>(),
    Offer::of::<AnalyzeVariance>(),
    Offer::of::<CompareMeasures>(),
    Offer::of::<Regression>(),
    Offer::of::<BootstrapRegression>(),
    Offer::of::<Logistic>(),
    Offer::of::<RegressPanel>(),
    Offer::of::<FindFactors>(),
    Offer::of::<CheckReliability>(),
    Offer::of::<Necessity>(),
];

/// What the significance level can be.
fn level(level: f64) -> Result<(), String> {
    if (0.001..=0.5).contains(&level) { Ok(()) } else { Err("The significance level has to be between 0.001 and 0.5.".into()) }
}

fn read<T: Procedure>(settings: &Object) -> Result<T, String> {
    T::deserialize(Value::Object(settings.clone())).map_err(|e| format!("These settings can't be used: {e}"))
}

fn written<T: Procedure>(settings: &T) -> Object {
    match serde_json::to_value(settings) {
        Ok(Value::Object(all)) => all,
        _ => Object::new(),
    }
}

impl Offer {
    const fn of<T: Procedure>() -> Self {
        Self {
            name: T::NAME,
            title: T::TITLE,
            icon: T::ICON,
            hint: T::HINT,
            dialog: T::DIALOG,
            fields: T::FIELDS,
            adds: T::ADDS,
            next: T::NEXT,
            long: T::LONG,
            command: || Command::long(T::NAME, T::TITLE, Effect::Changes, T::ABOUT, analyze::<T>),
            defaults: || written(&T::default()),
            check: |settings| {
                let settings = read::<T>(settings)?;
                settings.check()?;
                Ok(written(&settings))
            },
            run: |settings, about, data, rows, progress| read::<T>(settings)?.run(about, data, rows, progress),
            make: |settings, data, rows, progress| read::<T>(settings)?.make(data, rows, progress),
        }
    }
}

/// The method with this command.
pub(crate) fn offer(name: &str) -> Option<&'static Offer> {
    OFFERS.iter().find(|o| o.name == name)
}

pub(crate) fn offer_of(dialog: Dialog) -> Option<&'static Offer> {
    OFFERS.iter().find(|o| o.dialog == dialog)
}

pub(crate) fn commands() -> Vec<Command> {
    OFFERS.iter().map(|o| (o.command)()).collect()
}

/// A method as a project keeps it: by its command, with that one's arguments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    pub name: String,
    pub settings: Object,
}

impl Stored {
    pub(crate) fn offer(&self) -> Result<&'static Offer, String> {
        offer(&self.name).ok_or_else(|| "This version of Mimamsa doesn't know the method of these results.".into())
    }

    /// The linear regression that it is, or that it tests.
    pub(crate) fn regression(&self) -> Option<Regression> {
        match self.name.as_str() {
            Regression::NAME => read(&self.settings).ok(),
            BootstrapRegression::NAME => read::<BootstrapRegression>(&self.settings).ok().map(|b| b.regression()),
            _ => None,
        }
    }
}

/// What all of these methods need, and what is special to one of them.
#[derive(Deserialize, JsonSchema)]
struct Analyze<T> {
    /// The data. What is in front, if left out, or what the model or the results in front are of.
    #[serde(default)]
    data: Option<String>,
    /// What to call the results. The method and its main variable, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: Each,
    #[serde(flatten)]
    own: T,
}

fn analyze<T: Procedure>(app: &mut App, a: Analyze<T>) -> Result<Later<crate::commands::ResultsStatus>, String> {
    a.own.check()?;
    let data = app.to_analyze(&a.data)?;
    app.analyze(data, a.name, Stored { name: T::NAME.into(), settings: written(&a.own) }, a.rows, crate::commands::results_status)
}

/// Every so often chosen by chance, and noted in the results.
fn seeded(given: Option<u64>) -> u64 {
    given.unwrap_or_else(crate::analysis::any_seed)
}

impl App {
    /// The data of this name, or else what is in front: also what a model or
    /// results in front are of, or the only data there is.
    pub(crate) fn to_analyze(&self, name: &Option<String>) -> Result<u64, String> {
        let behind = || {
            let of = match self.front? {
                Front::Results(id) => self.result(id).ok()?.data,
                _ => return None,
            };
            self.set(of).is_ok().then_some(of)
        };
        let only = || match self.project.as_ref().map(|p| p.document.data.as_slice()) {
            Some([one]) => Some(one.id),
            _ => None,
        };
        let id = match name {
            Some(_) => self.chosen(name)?,
            None => self.chosen(name).or_else(|problem| behind().or_else(only).ok_or(problem))?,
        };
        if self.set(id)?.is_matrix() { Err(MATRIX.into()) } else { Ok(id) }
    }

    /// Runs a method and keeps the results in the project. `done` gets their number.
    pub(crate) fn analyze<O: Serialize + 'static>(&mut self, data: u64, name: Option<String>, method: Stored, rows: Each, done: fn(&mut App, u64) -> Result<O, String>) -> Result<Later<O>, String> {
        let offer = method.offer()?;
        let answers = self.answers(data)?;
        let Calculation { mut which, groups, with_all, .. } = rows.into();
        let conditions = self.conditions(data, &which)?;
        // A filter that leaves everything is none.
        which.filtered &= which.group.is_some() || !conditions.is_empty();
        let mut how = Calculation { procedure: Some(method.clone()), which, conditions, groups, with_all, ..Calculation::default() };
        self.find_groups(data, &mut how)?;
        let (which, conditions) = (&how.which, &how.conditions);
        let group = which.group.clone().or_else(|| which.filtered.then(|| in_words(conditions, &answers)));
        let about = About { model_name: String::new(), data_name: self.set(data)?.name.clone(), group };
        let project = self.project_mut()?;
        let (files, folder) = (project.files(), project.folder().to_path_buf());
        let asked = name.filter(|n| !n.trim().is_empty());
        if let Some(name) = &asked {
            project.document.new_result_name(Some(name), "")?;
        }
        let of = how.clone();
        let size = if offer.long { usize::MAX } else { answers.rows.saturating_mul(50 * how.parts().len().max(1)) };
        let work = move |progress: &Progress| {
            let report = for_each(&about, &of, progress, |about, how| {
                let rows = matching(&answers, &how.conditions, progress)?;
                (offer.run)(&method.settings, about, &answers, &rows, progress)
            })?;
            progress.check()?;
            Ok((files.save_report(&report)?, report))
        };
        let begun = std::time::Instant::now();
        self.start(offer.title, size, work, move |app, (file, report)| {
            let project = app.project_in(&folder)?;
            // The very same again only brings up what is there.
            let same: Vec<u64> = project.document.results.iter().filter(|r| asked.is_none() && r.data == data && r.how == how).map(|r| r.id).collect();
            for old in same {
                if project.report(old).is_ok_and(|r| *r == report) {
                    app.took.insert(old, begun.elapsed());
                    app.show_result(old)?;
                    return done(app, old);
                }
            }
            let made = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let set = ResultSet { id: 0, name: String::new(), file, method: report.method.clone(), model: 0, data, made, how };
            let id = project.add_results(asked.as_deref(), &report.name(), set)?;
            app.took.insert(id, begun.elapsed());
            app.show_result(id)?;
            done(app, id)
        })
    }
}

/// What a method adds to the data, as new variables with names that aren't taken.
pub(crate) fn additions(data: &Arc<Data>, set: &ResultSet, progress: &Progress) -> Result<(Vec<Variable>, Vec<Column>), String> {
    let method = set.how.procedure.as_ref().ok_or(NOTHING_TO_ADD)?;
    let rows = matching(data, &set.how.conditions, progress)?;
    let (used, made) = (method.offer()?.make)(&method.settings, data, &rows, progress)?;
    let mut names: Vec<String> = data.variables.iter().map(|v| v.name.clone()).collect();
    let (mut new, mut columns) = (Vec::new(), Vec::new());
    for (variable, values) in made {
        progress.check()?;
        let mut all = vec![f64::NAN; data.rows];
        values.iter().enumerate().for_each(|(place, v)| all[used.at(place)] = *v);
        let name = std::iter::once(variable.name.clone()).chain((2..).map(|n| format!("{} {n}", variable.name))).find(|n| !names.contains(n)).unwrap_or_default();
        names.push(name.clone());
        new.push(Variable { name, made: format!("From {}", set.name), ..variable });
        columns.push(Column::from_numbers(&all));
    }
    Ok((new, columns))
}

/// The button that opens the pop-up window of a method.
pub(crate) fn opening<T: Procedure>(_: &App) -> (&'static str, Value) {
    ("open_dialog", json!({ "dialog": T::NAME }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_fills_in_an_argument() {
        for offer in &OFFERS {
            let command = (offer.command)();
            let known = command.input.get("properties").and_then(Value::as_object).unwrap();
            assert_eq!(serde_json::to_value(offer.dialog).unwrap(), offer.name, "the window has the name of the command");
            assert!(!mimamsa_ui::icons::icon(offer.icon).is_empty(), "{} has no picture", offer.name);
            for (i, field) in offer.fields.iter().enumerate() {
                // The window has a field for the rows that are used, too.
                assert!(field.title != "Rows" && offer.fields[..i].iter().all(|f| f.title != field.title), "{} has two fields called {}", offer.name, field.title);
                assert!(known.contains_key(field.key), "{} has no argument {}", offer.name, field.key);
                if let Kind::Choice(all) = field.kind {
                    for (value, _) in all {
                        let settings = Object::from_iter((offer.defaults)().into_iter().filter(|(k, _)| k != field.key).chain([(field.key.to_string(), json!(value))]));
                        let problem = (offer.check)(&settings).err().unwrap_or_default();
                        assert!(!problem.contains("can't be used"), "{} can't be {value}: {problem}", field.key);
                    }
                }
                if let Some((key, _)) = field.when {
                    assert!(offer.fields.iter().any(|f| f.key == key), "{} depends on {key}", field.key);
                }
            }
            // What can be set has a field. Everything else would be out of reach for people.
            // All methods share the fields for these.
            let shared = ["data", "name", "group", "filtered", "groups", "with_all"];
            assert!(offer.fields.iter().all(|f| !shared.contains(&f.key)), "{} has a field that all methods share", offer.name);
            for key in known.keys().filter(|k| !shared.contains(&k.as_str())) {
                assert!(offer.fields.iter().any(|f| f.key == key), "{} has no field for {key}", offer.name);
            }
            assert!(offer.next.iter().all(|n| super::offer(n).is_some()));
            let problem = (offer.check)(&(offer.defaults)()).unwrap_err();
            assert!(problem.starts_with("Choose"), "nothing is chosen yet: {problem}");
        }
    }
}
