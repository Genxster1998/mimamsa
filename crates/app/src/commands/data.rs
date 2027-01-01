//! Commands for the data in a project.

use std::sync::Arc;

use mimamsa_data::import::Contents;
use mimamsa_data::{Condition, Data, Gaps, Options, Rows, SortBy, Summary, Value, Variable, Written, count, describe_all, export, matching, preview, read, tally};
use mimamsa_model::Model;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::projects::{DataStatus, ProjectStatus, data_status, project_status};
use super::{file, short};
use crate::app::App;
use crate::command::{Command, Effect};
use crate::jobs::Later;
use crate::project::{Files, Fresh, Holds, Project, free_name};
use crate::tabs::{Asked, Page, Which};

pub(super) fn list() -> Vec<Command> {
    vec![
        Command::long(
            "preview_data_file",
            "Look at a data file",
            Effect::Reads,
            "Shows the first rows and the variables of a data file, and how it would be read, without importing it. Use it before `import_data` if you aren't sure how the file is laid out.",
            |app, a: PreviewFile| {
                let path = file(&a.path)?;
                app.start("Looking at the file", weight(&path) / 8, move |_| preview(&path, &a.options), |_, p| Ok(p))
            },
        ),
        Command::long(
            "import_data",
            "Import data",
            Effect::Changes,
            "Imports a data file into the open project and shows it: CSV and other text files, Excel, OpenDocument, SPSS and Stata files, and covariance or correlation matrices. Makes a project if none is open. The file itself isn't changed or needed afterwards.",
            import_data,
        ),
        Command::new("open_data", "Open data", Effect::Changes, "Shows some data in the window, on one of its pages. Commands use the open data unless they are told another.", |app, a: OpenData| {
            let id = app.chosen(&a.data)?;
            app.show_data(id, a.page)?;
            project_status(app)
        }),
        Command::new(
            "show_labels",
            "Show what values stand for",
            Effect::Changes,
            "Has the page with the answers show what values stand for, such as \"Never\" instead of 1, or the values themselves. To read them yourself, use `read_data` with `labels`.",
            |app, a: ShowLabels| {
                let id = app.chosen(&a.data)?;
                app.answers(id)?;
                app.tab_for(id)?.labels = a.on;
                project_status(app)
            },
        ),
        Command::new("close_data", "Close data", Effect::Changes, "Closes the tab of some data. The data stays in the project.", |app, a: OneData| {
            let id = app.chosen(&a.data)?;
            app.close_tab(crate::app::Front::Data(id));
            project_status(app)
        }),
        Command::new("rename_data", "Rename data", Effect::Changes, "Gives some data another name.", |app, a: RenameData| {
            let id = app.chosen(&a.data)?;
            let old = app.set(id)?.name.clone();
            app.project_mut()?.change(format!("Rename {old}"), |d| {
                if mimamsa_data::tidy(&a.new_name) != old {
                    let name = d.new_name(Some(&a.new_name), "")?;
                    d.get_mut(id)?.name = name;
                }
                Ok(())
            })?;
            project_status(app)
        }),
        Command::new("delete_data", "Delete data", Effect::Loses, "Removes some data from the project. `undo` brings it back as long as the project stays open.", |app, a: DeleteData| {
            let id = app.chosen(&Some(a.data.clone()))?;
            app.project_mut()?.change(format!("Delete {}", a.data), |d| {
                d.data.retain(|d| d.id != id);
                Ok(())
            })?;
            app.close_tab(crate::app::Front::Data(id));
            project_status(app)
        }),
        Command::long(
            "describe_data",
            "Describe data",
            Effect::Reads,
            "Gives what is known about each variable and its statistics: answers and missing answers, mean, median, lowest, highest, standard deviation, kurtosis, skewness and a test for a normal distribution. Good to look at first.",
            describe,
        ),
        Command::new(
            "read_data",
            "Read answers",
            Effect::Reads,
            "Gives the answers row by row, as the window shows them: filtered and sorted. Reads up to 1,000 rows at a time. For anything about all rows, use `describe_data` or `count_values` instead.",
            read_data,
        ),
        Command::long("count_values", "Count answers", Effect::Reads, "Counts how often each answer to a variable was given.", count_values),
        Command::long("correlations", "Correlations", Effect::Reads, "Gives the correlations or covariances between variables.", correlations),
        Command::long(
            "sort_data",
            "Sort rows",
            Effect::Changes,
            "Sorts the rows in the window by one or more variables. Rows without an answer come last. The data itself keeps its order.",
            |app, a: SortData| {
                let id = app.chosen(&a.data)?;
                let filter = app.tab_for(id)?.filter.clone();
                app.show_data(id, Some(Page::Answers))?;
                app.arrange(id, filter, a.by)
            },
        ),
        Command::long(
            "filter_data",
            "Filter rows",
            Effect::Changes,
            "Shows only the rows for which all conditions hold. Statistics and analyses still use all rows, unless they are told to use the filtered ones. For rows you need again and again, use `add_group`.",
            |app, a: FilterData| {
                let id = app.chosen(&a.data)?;
                let sort = app.tab_for(id)?.sort.clone();
                app.show_data(id, Some(Page::Answers))?;
                app.arrange(id, a.conditions, sort)
            },
        ),
        Command::long(
            "save_rows_as_data",
            "Save rows as new data",
            Effect::Changes,
            "Makes new data in the project from some of the rows or variables, such as those of a group or those the filter leaves. The new data is a copy: what changes in one doesn't change in the other.",
            save_rows,
        ),
        Command::long("export_data", "Export data", Effect::Changes, "Writes data to a CSV file, which Excel, SPSS, R and other programs can open.", export_data),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct PreviewFile {
    /// The file's whole path.
    path: String,
    /// How to read it. Whatever is left out is found out from the file.
    #[serde(default)]
    options: Options,
}

#[derive(Deserialize, JsonSchema)]
struct ImportData {
    /// The file's whole path.
    path: String,
    /// What to call the data. The file's name, if left out.
    #[serde(default)]
    name: Option<String>,
    /// How to read the file. Whatever is left out is found out from the file.
    #[serde(default)]
    options: Options,
}

#[derive(Deserialize, JsonSchema)]
pub(super) struct OneData {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    pub data: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct DeleteData {
    /// The data's name.
    data: String,
}

#[derive(Deserialize, JsonSchema)]
struct OpenData {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The page to show. The one it showed last, if left out. A matrix has only one.
    #[serde(default)]
    page: Option<Page>,
}

#[derive(Deserialize, JsonSchema)]
struct ShowLabels {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// Whether it shows what they stand for.
    on: bool,
}

#[derive(Deserialize, JsonSchema)]
struct RenameData {
    /// The data's name now. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The name it gets.
    new_name: String,
}

#[derive(Deserialize, JsonSchema)]
struct Describe {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to describe. All of them, if left out.
    #[serde(default)]
    variables: Vec<String>,
    #[serde(flatten)]
    which: Which,
    /// Also has the window show the statistics of these rows, on the page with the variables.
    #[serde(default)]
    show: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ReadData {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// Where to start, counted from 1 among the rows that are shown.
    #[serde(default)]
    first_row: Option<usize>,
    /// How many rows to read. 50 if left out, at most 1,000.
    #[serde(default)]
    rows: Option<usize>,
    /// The variables to read. All of them, if left out.
    #[serde(default)]
    variables: Vec<String>,
    /// Gives what values stand for, such as "Never" instead of 1.
    #[serde(default)]
    labels: bool,
    /// Also gives values that stand for a missing answer, such as -99, instead of nothing.
    #[serde(default)]
    missing_values: bool,
    /// Also scrolls the window to the first of these rows.
    #[serde(default)]
    show: bool,
}

#[derive(Deserialize, JsonSchema)]
struct CountValues {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variable's name.
    variable: String,
    /// How many different answers to give at most, the most frequent ones. 50 if left out.
    #[serde(default)]
    most: Option<usize>,
    #[serde(flatten)]
    which: Which,
}

#[derive(Deserialize, JsonSchema)]
struct Correlations {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to compare. All that hold numbers, if left out.
    #[serde(default)]
    variables: Vec<String>,
    /// What to do where answers are missing.
    #[serde(default)]
    missing: Gaps,
    /// Gives covariances instead of correlations.
    #[serde(default)]
    covariances: bool,
    #[serde(flatten)]
    which: Which,
    /// Also has the window show them, on the page with the correlations.
    #[serde(default)]
    show: bool,
}

#[derive(Deserialize, JsonSchema)]
struct SortData {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The variables to sort by, the most important first. None brings back the order of the file.
    by: Vec<SortBy>,
}

#[derive(Deserialize, JsonSchema)]
struct FilterData {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// All of these have to hold. None shows all rows again.
    conditions: Vec<Condition>,
}

#[derive(Deserialize, JsonSchema)]
struct SaveRows {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// What to call the new data.
    #[serde(default)]
    name: Option<String>,
    /// The variables it gets. All of them, if left out.
    #[serde(default)]
    variables: Vec<String>,
    #[serde(flatten)]
    which: Which,
}

#[derive(Deserialize, JsonSchema)]
struct ExportData {
    /// The data's name. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// The whole path of the file to write. It should end in `.csv`.
    path: String,
    /// The variables to write. All of them, if left out.
    #[serde(default)]
    variables: Vec<String>,
    /// Writes what values stand for, such as "Never" instead of 1.
    #[serde(default)]
    labels: bool,
    /// Writes nothing instead of values that stand for a missing answer, such as -99.
    #[serde(default)]
    without_missing_values: bool,
    #[serde(flatten)]
    which: Which,
    /// Replaces the file if there already is one. Only use it when the person agrees.
    #[serde(default)]
    replace: bool,
}

/// About how much work a file is, in cells.
pub(crate) fn weight(path: &std::path::Path) -> usize {
    let size = std::fs::metadata(path).map_or(0, |m| m.len() as usize);
    let packed = path.extension().is_some_and(|e| ["xlsx", "xlsm", "xlsb", "ods", "xls", "zsav"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    if packed { size * 4 } else { size / 2 }
}

/// Where a job puts new data: the project that is open, or a new one.
enum Goal {
    Open(std::path::PathBuf),
    New(std::path::PathBuf, String),
}

fn import_data(app: &mut App, a: ImportData) -> Result<Later<DataStatus>, String> {
    let path = file(&a.path)?;
    let name = a.name.clone().unwrap_or_else(|| path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    if let (Some(project), Some(asked)) = (&app.project, &a.name) {
        project.document.new_name(Some(asked), "")?;
    }
    app.import(path, name, a.name, a.options)
}

impl App {
    /// Reads a file in the background and adds what it holds to the project.
    pub(super) fn import(&mut self, path: std::path::PathBuf, name: String, asked: Option<String>, options: Options) -> Result<Later<DataStatus>, String> {
        let goal = match &self.project {
            Some(p) => Goal::Open(p.folder().to_path_buf()),
            None => Goal::New(self.projects_folder(), name.clone()),
        };
        let source = path.display().to_string();
        let title = format!("Importing {}", path.file_name().unwrap_or_default().to_string_lossy());
        let work = move |progress: &mimamsa_data::Progress| {
            let contents = read(&path, &options, progress)?;
            // A project is only made once there is something to put into it.
            let (project, folder) = match goal {
                Goal::Open(folder) => (None, folder),
                Goal::New(projects, name) => {
                    let project = Fresh::create(&projects, &free_name(&projects, &name))?;
                    let folder = project.folder().to_path_buf();
                    (Some(project), folder)
                }
            };
            let files = Files::of(&folder);
            let (holds, notes) = match contents {
                Contents::Rows(data, notes) => (Holds::Answers { rows: data.rows, variables: files.save(data.variables, &data.columns)?, groups: Vec::new() }, notes),
                Contents::Matrix(matrix, notes) => (Holds::Matrix { file: files.save_matrix(&matrix)? }, notes),
            };
            Ok((project, folder, holds, notes))
        };
        let cells = weight(&std::path::PathBuf::from(&source));
        self.start(title, cells, work, move |app, (project, folder, holds, notes)| {
            if let Some(project) = project.and_then(Fresh::keep) {
                app.use_project(project)?;
            }
            let id = app.project_in(&folder)?.change(format!("Import {name}"), |d| {
                let name = d.new_name(asked.as_deref(), &name)?;
                Ok(d.add(name, source, notes, holds))
            })?;
            app.show_data(id, None)?;
            let status = data_status(app, id)?;
            app.tell_imported(&status);
            Ok(status)
        })
    }

    /// Tells the person what a file turned out to hold.
    fn tell_imported(&mut self, data: &DataStatus) {
        let what = format!("Imported {} with {}.", count(data.rows as usize, "row", "rows"), count(data.variables, "variable", "variables"));
        let text = std::iter::once(what).chain(data.notes.iter().cloned()).collect::<Vec<_>>().join("\n");
        self.message = (!data.notes.is_empty()).then_some(crate::app::Message { status: mimamsa_ui::Status::Warning, text });
    }

    /// Makes a project with the example, or opens the one there is.
    pub(super) fn open_example(&mut self) -> Result<Later<ProjectStatus>, String> {
        const SURVEY: &str = include_str!("../../../../examples/simulated-survey.csv");
        #[derive(Deserialize)]
        struct About {
            variables: Vec<Variable>,
            groups: Vec<mimamsa_data::Group>,
        }
        let about: About = serde_json::from_str(include_str!("../../../../examples/simulated-survey.json")).map_err(|e| format!("The example is damaged: {e}"))?;
        let projects = self.projects_folder();
        // The one there is, with all that was done in it.
        let known = projects.join("Example");
        let is_example = |p: &Project| p.document.data.iter().find(|d| d.source == MADE_UP).map(|d| d.id);
        if self.project.as_ref().is_some_and(|p| p.folder() == known && is_example(p).is_some()) || Project::open(&known).is_ok_and(|p| is_example(&p).is_some()) {
            return self.start(
                "Opening the example",
                0,
                |_| Ok(()),
                move |app, ()| {
                    if app.project.as_ref().is_none_or(|p| p.folder() != known) {
                        app.use_project(Project::open(&known)?)?;
                    }
                    let id = app.project.as_ref().and_then(is_example).ok_or("The example is gone.")?;
                    app.show_data(id, None)?;
                    project_status(app)
                },
            );
        }
        let work = move |progress: &mimamsa_data::Progress| {
            let project = Fresh::create(&projects, &free_name(&projects, "Example"))?;
            let file = project.folder().join("example.csv");
            std::fs::write(&file, SURVEY).map_err(|e| format!("The example can't be written: {e}"))?;
            let contents = read(&file, &Options::default(), progress);
            let _ = std::fs::remove_file(&file);
            let Contents::Rows(data, _) = contents? else { return Err("The example is damaged.".into()) };
            let variables = data.variables.into_iter().map(|v| about.variables.iter().find(|a| a.name == v.name).cloned().unwrap_or(v)).collect();
            let kept = project.files().save(variables, &data.columns)?;
            Ok((project, Holds::Answers { rows: data.rows, variables: kept, groups: about.groups }))
        };
        self.start("Making the example", 0, work, |app, (project, holds)| {
            let mut project = project.keep().ok_or("The example is gone.")?;
            let model = example_model()?;
            let id = project.change("Add the example", |d| {
                let id = d.add("Simulated survey".into(), MADE_UP.into(), Vec::new(), holds);
                d.add_model("Loyalty".into(), Some(id), model);
                Ok(id)
            })?;
            app.use_project(project)?;
            app.show_data(id, None)?;
            project_status(app)
        })
    }
}

/// Where the example's answers come from.
const MADE_UP: &str = "Made up for trying things out: nobody answered it";

/// The model that the example's answers were made from. Its right results are
/// in `examples/`.
fn example_model() -> Result<Model, String> {
    let mut m = Model::new(mimamsa_model::Kind::PlsSem);
    for (name, n) in [("QUAL", 4), ("PRICE", 3), ("TRUST", 3), ("SAT", 3), ("SWITCH", 3), ("LOY", 4)] {
        m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None)?;
    }
    for (from, to) in [("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("SAT", "LOY"), ("TRUST", "LOY"), ("SWITCH", "LOY")] {
        m.connect(from, to)?;
    }
    m.arrange();
    Ok(m)
}

#[derive(Serialize, JsonSchema)]
struct Descriptions {
    data: String,
    /// How many rows were looked at.
    rows: usize,
    variables: Vec<Described>,
}

#[derive(Serialize, JsonSchema)]
struct Described {
    variable: Variable,
    statistics: Summary,
}

pub(super) fn rounded(s: &Summary) -> Summary {
    let r = |v: Option<f64>| v.map(short);
    Summary { mean: r(s.mean), median: r(s.median), min: r(s.min), max: r(s.max), deviation: r(s.deviation), kurtosis: r(s.kurtosis), skewness: r(s.skewness), normality: r(s.normality), ..s.clone() }
}

fn describe(app: &mut App, a: Describe) -> Result<Later<Descriptions>, String> {
    let id = app.chosen(&a.data)?;
    let (data, name) = (app.answers(id)?, app.set(id)?.name.clone());
    let variables = data.find_all(&a.variables)?;
    let conditions = app.conditions(id, &a.which)?;
    if a.show {
        app.show_data(id, Some(Page::Variables))?;
        app.tab_for(id)?.summaries.which = a.which;
    }
    let cells = data.rows * variables.len();
    let work = move |progress: &mimamsa_data::Progress| {
        let rows = matching(&data, &conditions, progress)?;
        let summaries = describe_all(&data, &variables, &rows, progress)?;
        let variables = variables.into_iter().zip(&summaries).map(|(v, s)| Described { variable: data.variables[v].clone(), statistics: rounded(s) }).collect();
        Ok(Descriptions { data: name, rows: rows.len(), variables })
    };
    app.start("Describing the answers", cells, work, |_, d| Ok(d))
}

#[derive(Serialize, JsonSchema)]
struct Answers {
    data: String,
    /// How many rows are shown altogether.
    of: usize,
    /// The variables, in the order of the values.
    variables: Vec<String>,
    rows: Vec<Row>,
}

#[derive(Serialize, JsonSchema)]
struct Row {
    /// Its number in the data, counted from 1.
    row: usize,
    /// One for each variable. `null` where there is no answer.
    values: Vec<Option<Value>>,
}

fn read_data(app: &mut App, a: ReadData) -> Result<Answers, String> {
    let id = app.chosen(&a.data)?;
    let (data, name) = (app.answers(id)?, app.set(id)?.name.clone());
    let variables = data.find_all(&a.variables)?;
    let first = a.first_row.unwrap_or(1);
    if first == 0 {
        return Err("Rows are counted from 1.".into());
    }
    if a.show {
        app.show_data(id, Some(Page::Answers))?;
        let column = variables.first().filter(|_| !a.variables.is_empty()).map(|v| v + 1);
        let tab = app.tab_for(id)?;
        tab.cells.select((first - 1, column.unwrap_or(1)));
        tab.cells.reveal(Some(first - 1), column);
    }
    let rows = app.tabs.iter().find(|t| t.data == id).map_or(Rows::All(data.rows), |t| t.rows.clone());
    let answers: Vec<_> = variables.iter().map(|&v| (data.answers(v), &data.variables[v], &data.columns[v])).collect();
    let end = (first - 1 + a.rows.unwrap_or(50).min(1000)).min(rows.len());
    let read = |place: usize| {
        let row = rows.at(place);
        let value = |(answers, variable, column): &(mimamsa_data::Answers, &Variable, &mimamsa_data::Column)| {
            let value = answers
                .value(row)
                .or_else(|| if a.missing_values { column.text(row).map(|t| Value::Text(t.into())).or_else(|| Some(column.number(row)).filter(|n| !n.is_nan()).map(Value::Number)) } else { None })?;
            Some(if a.labels { variable.label_of(&value).map_or(value.clone(), |l| Value::Text(l.into())) } else { value })
        };
        Row { row: row + 1, values: answers.iter().map(value).collect() }
    };
    Ok(Answers { data: name, of: rows.len(), variables: variables.iter().map(|&v| data.variables[v].name.clone()).collect(), rows: (first - 1..end).map(read).collect() })
}

#[derive(Serialize, JsonSchema)]
struct Counts {
    variable: String,
    label: String,
    /// From the lowest to the highest, or from A to Z.
    values: Vec<CountedValue>,
    /// How many different answers there are, also those left out here.
    different: usize,
    /// How many rows have an answer.
    answers: usize,
    /// How many rows have none.
    missing: usize,
}

#[derive(Serialize, JsonSchema)]
struct CountedValue {
    value: Value,
    /// What the value stands for, if that is known.
    label: Option<String>,
    count: usize,
    /// How many of the answers are this one, in percent.
    percent: f64,
}

fn count_values(app: &mut App, a: CountValues) -> Result<Later<Counts>, String> {
    let id = app.chosen(&a.data)?;
    let data = app.answers(id)?;
    let v = data.find(&a.variable)?;
    let conditions = app.conditions(id, &a.which)?;
    let work = move |progress: &mimamsa_data::Progress| {
        let rows = matching(&data, &conditions, progress)?;
        let found = tally(&data, v, &rows, a.most.unwrap_or(50));
        let answers = mimamsa_data::describe(&data, v, &rows).answers;
        let variable = &data.variables[v];
        let values = found.values.into_iter().map(|c| CountedValue {
            label: variable.label_of(&c.value).map(String::from),
            percent: short(c.count as f64 * 100.0 / answers.max(1) as f64),
            value: c.value,
            count: c.count,
        });
        Ok(Counts { variable: variable.name.clone(), label: variable.label.clone(), values: values.collect(), different: found.different, answers, missing: rows.len() - answers })
    };
    let cells = app.answers(id)?.rows;
    app.start("Counting the answers", cells, work, |_, c| Ok(c))
}

#[derive(Serialize, JsonSchema)]
struct CorrelationTable {
    data: String,
    /// Whether these are covariances and not correlations.
    covariances: bool,
    variables: Vec<String>,
    /// One row for each variable, in the same order. `null` where it can't be computed, such as for a variable that never changes.
    values: Vec<Vec<Option<f64>>>,
    /// How many rows were used. With pairwise deletion, the fewest for any pair.
    cases: usize,
}

fn correlations(app: &mut App, a: Correlations) -> Result<Later<CorrelationTable>, String> {
    let id = app.chosen(&a.data)?;
    let (data, name) = (app.answers(id)?, app.set(id)?.name.clone());
    let asked = Asked { variables: a.variables, gaps: a.missing, covariances: a.covariances, which: a.which };
    let conditions = app.conditions(id, &asked.which)?;
    data.find_numbers(&asked.variables)?;
    if a.show {
        app.show_data(id, Some(Page::Correlations))?;
        app.tab_for(id)?.asked = asked.clone();
    }
    app.related(id, &data, asked, conditions, move |app, id, related| {
        let table = CorrelationTable {
            data: name,
            covariances: related.asked.covariances,
            variables: related.names.clone(),
            values: related.values.iter().map(|row| row.iter().map(|v| Some(short(*v)).filter(|v| v.is_finite())).collect()).collect(),
            cases: related.cases,
        };
        if a.show
            && let Some(tab) = app.tabs.iter_mut().find(|t| t.data == id)
        {
            tab.related = Some(Arc::new(related));
        }
        Ok(table)
    })
}

/// Some of the variables.
fn only(data: &Data, variables: &[usize]) -> Data {
    Data { rows: data.rows, variables: variables.iter().map(|&v| data.variables[v].clone()).collect(), columns: variables.iter().map(|&v| data.columns[v].clone()).collect() }
}

impl App {
    /// The rows that are meant. Those of the window come in its order.
    fn rows_of(&self, id: u64, which: &Which) -> Result<(Option<Rows>, Vec<Condition>), String> {
        let conditions = self.conditions(id, &Which { group: which.group.clone(), filtered: false })?;
        let shown = if which.filtered { self.tabs.iter().find(|t| t.data == id).map(|t| t.rows.clone()) } else { None };
        if shown.is_some() && which.group.is_some() {
            return Err("Choose either a group or the filtered rows, not both.".into());
        }
        Ok((shown, conditions))
    }
}

fn save_rows(app: &mut App, a: SaveRows) -> Result<Later<DataStatus>, String> {
    let id = app.chosen(&a.data)?;
    let (data, set) = (app.answers(id)?, app.set(id)?.clone());
    let variables = data.find_all(&a.variables)?;
    let (shown, conditions) = app.rows_of(id, &a.which)?;
    let project = app.project_mut()?;
    let otherwise = a.which.group.clone().unwrap_or_else(|| if a.which.filtered { format!("{} filtered", set.name) } else { format!("{} copy", set.name) });
    project.document.new_name(a.name.as_deref(), &otherwise)?;
    let (files, folder) = (project.files(), project.folder().to_path_buf());
    let kept: Vec<_> = variables.iter().map(|&v| set.variables()[v].clone()).collect();
    let what = a.which.group.as_ref().map_or_else(|| if a.which.filtered { "Filtered rows".into() } else { "All rows".into() }, |g| format!("Group {g}"));
    let source = format!("{what} of {}", set.name);
    // Groups that need a variable that isn't there would never work.
    let groups: Vec<_> = set.groups().iter().filter(|g| g.conditions.iter().all(|c| kept.iter().any(|k| k.variable.name == c.variable))).cloned().collect();
    let cells = data.rows * variables.len();
    let work = move |progress: &mimamsa_data::Progress| {
        let rows = match shown {
            Some(rows) => rows,
            None => matching(&data, &conditions, progress)?,
        };
        if rows.is_empty() {
            return Err("There are no such rows.".into());
        }
        let variables = match &rows {
            // The answers are in a file already, and that never changes.
            Rows::All(_) => kept,
            Rows::These(_) => {
                let taken = only(&data, &variables).taken(&rows);
                progress.check()?;
                files.save(taken.variables, &taken.columns)?
            }
        };
        Ok(Holds::Answers { rows: rows.len(), variables, groups })
    };
    app.start("Saving the rows", cells, work, move |app, holds| {
        let new = app.project_in(&folder)?.change(format!("Save rows as {}", a.name.as_deref().unwrap_or(&otherwise)), |d| {
            let name = d.new_name(a.name.as_deref(), &otherwise)?;
            Ok(d.add(name, source, Vec::new(), holds))
        })?;
        app.show_data(new, None)?;
        data_status(app, new)
    })
}

#[derive(Serialize, JsonSchema)]
struct Exported {
    /// The file that was written.
    path: String,
    rows: usize,
    variables: usize,
}

fn export_data(app: &mut App, a: ExportData) -> Result<Later<Exported>, String> {
    let id = app.chosen(&a.data)?;
    let path = file(&a.path)?;
    if path.is_dir() {
        return Err(format!("{} is a folder. Add a name for the file.", path.display()));
    }
    if path.exists() && !a.replace {
        return Err(format!("There is already a file {}. Choose another name, or have it replaced.", path.display()));
    }
    let title = format!("Exporting {}", path.file_name().unwrap_or_default().to_string_lossy());
    if app.set(id)?.is_matrix() {
        let matrix = app.project_mut()?.matrix(id)?;
        let work = move |_: &mimamsa_data::Progress| {
            std::fs::write(&path, matrix.csv()).map_err(|e| format!("{} couldn't be written: {e}", path.display()))?;
            Ok(Exported { path: path.display().to_string(), rows: matrix.names.len(), variables: matrix.names.len() })
        };
        return app.start(title, 0, work, |_, e| Ok(e));
    }
    let data = app.answers(id)?;
    let variables = data.find_all(&a.variables)?;
    let (shown, conditions) = app.rows_of(id, &a.which)?;
    let cells = data.rows * variables.len() * 4;
    let work = move |progress: &mimamsa_data::Progress| {
        let rows = match shown {
            Some(rows) => rows,
            None => matching(&data, &conditions, progress)?,
        };
        export(&data, &rows, &variables, Written { labels: a.labels, without_marks: a.without_missing_values }, &path, progress)?;
        Ok(Exported { path: path.display().to_string(), rows: rows.len(), variables: variables.len() })
    };
    app.start(title, cells, work, |_, e| Ok(e))
}
