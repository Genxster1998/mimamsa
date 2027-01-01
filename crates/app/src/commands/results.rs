//! Commands that calculate models, and for what comes of it.

use mimamsa_model::Model;
use mimamsa_report::{Arrangement, Cell, Chosen, Limit, Report, Row, Sorted, excel, html};
use mimamsa_stats::{Bootstrap, CbSem, Pls};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::projects::project_status;
use super::variables::VariableList;
use super::{file, given, status};
use crate::app::{App, Front};
use crate::board::ZOOM;
use crate::command::{Command, Effect};
use crate::image::{self, Image, Painter};
use crate::jobs::Later;
use crate::project::{Calculation, ResultSet};
use crate::results::{CHARTS, DECIMALS, MODEL, TablePlace, group_in};
use crate::tabs::Each;

pub(super) fn list() -> Vec<Command> {
    vec![
        Command::long(
            "estimate_pls",
            "Calculate PLS-SEM",
            Effect::Changes,
            "Estimates a PLS-SEM model: path coefficients, indirect and total effects, loadings, weights, R², f², reliability, validity, collinearity and model fit. With `scheme` as `gsca`, it is a generalized structured component analysis (GSCA) instead, with FIT, AFIT and GFI. If a path is moderated, the simple slopes say how strong it is while the moderator is one standard deviation below its mean, at it and above it, or at both answers if it only has two, such as yes and no. Keeps the results in the project and opens them; `read_results` gives the numbers. Whether an effect is significant is what `bootstrap_pls` tells.",
            |app, a: EstimatePls| {
                let model = app.to_calculate(&a.model)?;
                app.calculate(model, a.name, Calculation { pls: a.pls, ..a.rows.into() }, results_status)
            },
        ),
        Command::long(
            "bootstrap_pls",
            "Calculate bootstrapping",
            Effect::Changes,
            "Tests the results of a PLS-SEM model: estimates it again with many samples drawn from its rows, which gives standard errors, t and p values, and confidence intervals. Also the test for mediation (indirect effects) and moderation. For GSCA, set `scheme` to `gsca`. With `complete`, also for the quality criteria and the model fit. Keeps the results in the project and opens them; `read_results` gives the numbers.",
            |app, a: BootstrapPls| {
                let model = app.to_calculate(&a.model)?;
                app.calculate(model, a.name, Calculation { pls: a.pls, bootstrap: Some(a.bootstrap), ..a.rows.into() }, results_status)
            },
        ),
        Command::long(
            "estimate_cbsem",
            "Calculate CB-SEM",
            Effect::Changes,
            "Estimates a CB-SEM model: model fit, path coefficients, indirect and total effects, loadings, covariances, each with standard errors and p values, and also R², reliability, validity, residuals and modification indices. With `measurement_only`, it is a confirmatory factor analysis (CFA). What is laid down with `constrain_model` counts. `estimator` is maximum likelihood unless you choose another: `mlr` or `mlm` if answers are far from normally distributed, which the section on normality says. A model with moderators also gives simple slopes. Keeps the results in the project and opens them; `read_results` gives the numbers.",
            |app, a: EstimateCbsem| {
                let model = app.to_calculate(&a.model)?;
                app.calculate(model, a.name, Calculation { cbsem: Some(a.cbsem), ..a.rows.into() }, results_status)
            },
        ),
        Command::long(
            "bootstrap_cbsem",
            "Calculate CB-SEM bootstrapping",
            Effect::Changes,
            "Tests the results of a CB-SEM model without supposing that answers are normally distributed: estimates it again with many samples drawn from its rows. The best test for indirect effects (mediation), and a good one for moderation. With `complete`, also for R², reliability, HTMT and the model fit (Bollen-Stine). Keeps the results in the project and opens them; `read_results` gives the numbers.",
            |app, a: BootstrapCbsem| {
                let model = app.to_calculate(&a.model)?;
                app.calculate(model, a.name, Calculation { cbsem: Some(a.cbsem), bootstrap: Some(a.bootstrap), ..a.rows.into() }, results_status)
            },
        ),
        Command::new(
            "read_results",
            "Read results",
            Effect::Reads,
            "Gives the tables of results, section by section, with how to read them. Says which sections there are. Works for any results in the project, also while they aren't open.",
            read,
        ),
        Command::new(
            "open_results",
            "Open results",
            Effect::Changes,
            "Brings results to the front of the window, and turns to a section of them if you name one. `Model` shows the model with its numbers, if there is one. Results of several groups begin with all of them side by side; `group` turns to one of them.",
            |app, a: OpenResults| {
                let id = app.chosen_result(&a.results)?;
                if let Some(group) = &a.group {
                    app.show_result(id)?;
                    app.turn_to_group(id, group.as_deref())?;
                }
                let report = app.shown_report(id)?;
                let wanted = match a.section.as_deref().map(str::trim) {
                    None if a.page.is_none() => None,
                    None => Some(app.binder_for(id)?.section),
                    Some(title) if title.eq_ignore_ascii_case(MODEL) => {
                        if !report.has_picture() {
                            let several = !report.groups.is_empty() && !report.model.constructs.is_empty();
                            return Err(if several { "Each group has numbers of its own. Turn to one of the groups to see its model." } else { "These results have no model to show." }.into());
                        }
                        Some(None)
                    }
                    Some(title) => {
                        let found = report.section(title)?;
                        Some(report.sections.iter().position(|s| s.title == found.title))
                    }
                };
                let page = match (&a.page, wanted.flatten().and_then(|s| report.sections.get(s))) {
                    (None, _) => 0,
                    (Some(_), None) => return Err("The model has no pages. Name a section, too.".into()),
                    (Some(page), Some(section)) => {
                        let names = section.tables.iter().map(|t| t.title.as_str()).chain((!section.charts.is_empty()).then_some(CHARTS));
                        let names: Vec<&str> = names.collect();
                        names.iter().position(|n| n.eq_ignore_ascii_case(page.trim())).ok_or_else(|| format!("{} has no page called {page}. It has: {}.", section.title, names.join(", ")))?
                    }
                };
                app.show_result(id)?;
                if let Some(section) = wanted {
                    app.binder_for(id)?.turn(section, page);
                }
                results_status(app, id)
            },
        ),
        Command::new("close_results", "Close results", Effect::Changes, "Closes the tab of results. They stay in the project.", |app, a: OneResults| {
            let id = app.chosen_result(&a.results)?;
            app.close_tab(Front::Results(id));
            project_status(app)
        }),
        Command::new("rename_results", "Rename results", Effect::Changes, "Gives results another name, such as one that says what was tried.", |app, a: RenameResults| {
            let id = app.chosen_result(&a.results)?;
            let old = app.result(id)?.name.clone();
            app.project_mut()?.change(format!("Rename {old}"), |d| {
                if mimamsa_data::tidy(&a.new_name) != old {
                    if mimamsa_data::tidy(&a.new_name).is_empty() {
                        return Err("Give the results a name.".into());
                    }
                    let name = d.new_result_name(Some(&a.new_name), "")?;
                    d.results.iter_mut().filter(|r| r.id == id).for_each(|r| r.name.clone_from(&name));
                }
                Ok(())
            })?;
            results_status(app, id)
        }),
        Command::new("delete_results", "Delete results", Effect::Loses, "Removes results from the project. `undo` brings them back as long as the project stays open.", |app, a: DeleteResults| {
            if a.results.is_empty() {
                return Err("Say which results to delete.".into());
            }
            let ids = a.results.iter().map(|name| app.chosen_result(&Some(name.clone()))).collect::<Result<Vec<_>, _>>()?;
            app.project_mut()?.change(format!("Delete {}", mimamsa_data::listed(&a.results)), |d| {
                d.results.retain(|r| !ids.contains(&r.id));
                Ok(())
            })?;
            ids.into_iter().for_each(|id| app.close_tab(Front::Results(id)));
            project_status(app)
        }),
        Command::new(
            "choose_numbers",
            "Choose the numbers on the model",
            Effect::Changes,
            "Chooses which results are written on the model of open results: one kind inside the constructs, one on the paths and one beside the indicators. The answer says what there is to choose from. What is left out stays as it is.",
            choose,
        ),
        Command::new(
            "zoom_results",
            "Zoom the model with its numbers",
            Effect::Changes,
            "Shows the model of results larger or smaller in the window. Without a size, all of it is brought into view.",
            |app, a: Zoom| {
                let id = app.chosen_result(&a.results)?;
                let binder = app.binder_for(id)?;
                binder.fit = a.percent.is_none();
                if let Some(percent) = a.percent {
                    binder.zoom = (percent / 100.0).clamp(*ZOOM.start(), *ZOOM.end());
                }
                results_status(app, id)
            },
        ),
        Command::new(
            "set_decimals",
            "Set the decimals",
            Effect::Changes,
            "Chooses how many decimals the window and exported files show results with. They are always calculated and kept in full.",
            |app, a: SetDecimals| {
                app.settings.decimals = a.decimals.min(DECIMALS);
                app.save_settings()?;
                status(app)
            },
        ),
        Command::new(
            "copy_table",
            "Copy a table",
            Effect::Changes,
            "Copies a table of results to the clipboard, as the window shows it, for the person to paste into Word, Excel or another app as a table. What was on the clipboard is gone then, so only do it if they want to paste something. `read_results` gives you the numbers, and `export_results` writes all tables to a file.",
            copy,
        ),
        Command::new(
            "arrange_table",
            "Arrange a table",
            Effect::Changes,
            "Sorts a table of results, filters its rows or hides columns, and shows it. That is for the person to see in the window, and for what they copy from there: nothing is calculated again or lost, and `read_results` still gives you all of it. What you leave out stays as it is. To show a table as it was calculated, give empty lists and an empty `containing`.",
            arrange,
        ),
        Command::long(
            "compare_results",
            "Compare results",
            Effect::Changes,
            "Puts two or more results side by side, such as those of two models, of one model before and after a change, or with other settings. Their tables become one, with a column for each. With two results, a further column says how much the second one is above the first. The comparison is kept as results of its own: read, copy and export it like others. It doesn't test whether differences are more than chance: `compare_models` and `compare_cbsem_models` do that for models, and `permute_groups` and `compare_groups` for groups.",
            |app, a: CompareResults| {
                let of = a.results.iter().map(|name| app.chosen_result(&Some(name.clone()))).collect::<Result<Vec<_>, _>>()?;
                app.compare_results(of, a.name, results_status)
            },
        ),
        Command::long(
            "export_results",
            "Export results",
            Effect::Changes,
            "Writes results to a file. The file's ending says what kind: .xlsx gives an Excel workbook with a sheet for each section, .html a report to read, print and send, and .png, .svg or .pdf the picture of the model with its numbers.",
            export,
        ),
        Command::long(
            "add_scores_to_data",
            "Add scores to the data",
            Effect::Changes,
            "Adds what results say about each row to their data, as new variables: the scores of the constructs of a model, the predictions and residuals of a regression, or the probabilities of a logistic regression. To go on working with them, such as in other models.",
            |app, a: AddScores| {
                let id = app.chosen_result(&a.results)?;
                app.add_scores(id, a.group, |variables| VariableList { variables })
            },
        ),
        Command::long(
            "add_segments_to_data",
            "Add segments to the data",
            Effect::Changes,
            "Saves who is in which segment, after `fimix_segments` or `pos_segments`: adds a variable with each row's segment to the data, and a group for each segment. Then look at what sets them apart, or compare them with `permute_groups`.",
            |app, a: AddSegments| {
                let id = app.chosen_result(&a.results)?;
                app.add_segments(id, a.segments, |variable, groups| SegmentsAdded { variable, groups })
            },
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct EstimatePls {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: Each,
    #[serde(flatten)]
    pls: Pls,
}

#[derive(Deserialize, JsonSchema)]
struct BootstrapPls {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: Each,
    #[serde(flatten)]
    bootstrap: Bootstrap,
    #[serde(flatten)]
    pls: Pls,
}

#[derive(Deserialize, JsonSchema)]
struct EstimateCbsem {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: Each,
    #[serde(flatten)]
    cbsem: CbSem,
}

#[derive(Deserialize, JsonSchema)]
struct BootstrapCbsem {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: Each,
    #[serde(flatten)]
    bootstrap: Bootstrap,
    #[serde(flatten)]
    cbsem: CbSem,
}

#[derive(Deserialize, JsonSchema)]
struct OneResults {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct AddScores {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// For results of several groups: which one. The one that is shown, if left out. Its rows get the scores, and others get none.
    #[serde(default)]
    group: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct AddSegments {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// Which solution of FIMIX-PLS to use, by its number of segments.
    #[serde(default)]
    segments: Option<usize>,
}

#[derive(Serialize, JsonSchema)]
struct SegmentsAdded {
    /// The new variable. Its values are the numbers of the segments.
    variable: mimamsa_data::Variable,
    /// The names of the groups, one for each segment.
    groups: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct OpenResults {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// For results of several groups: which one to show. `null` for all of them side by side. Stays as it is, if left out.
    #[serde(default, deserialize_with = "given")]
    group: Option<Option<String>>,
    /// The title of a section, such as `R-square`, or `Model`.
    #[serde(default)]
    section: Option<String>,
    /// The title of one of the section's tables, or `Charts`. The first table, if left out.
    #[serde(default)]
    page: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct CopyTable {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// For results of several groups: which one the table is of. What is shown, if left out, and `null` for all of them side by side.
    #[serde(default, deserialize_with = "given")]
    group: Option<Option<String>>,
    /// The title of a section, such as `R-square`. The one that is shown, if left out.
    #[serde(default)]
    section: Option<String>,
    /// The title of one of the section's tables. The one that is shown, or else the first, if left out.
    #[serde(default)]
    table: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct TableCopied {
    section: String,
    table: String,
    /// How many there are, without the titles of the columns and the names of the rows.
    rows: usize,
    columns: usize,
}

/// The results of one of several groups, or all there is.
fn of_group(app: &mut App, id: u64, group: Option<&str>) -> Result<std::sync::Arc<Report>, String> {
    let whole = app.report_of(id)?;
    group.map_or(Ok(whole.clone()), |name| Ok(whole.groups[group_in(&whole, name)?].report.clone()))
}

/// The table of these names, or else the one that is shown. Gives the report it is in, too.
fn table_of(app: &mut App, id: u64, group: &Option<Option<String>>, section: &Option<String>, table: &Option<String>) -> Result<(TablePlace, std::sync::Arc<Report>), String> {
    let whole = app.report_of(id)?;
    let now = app.binders.iter().find(|b| b.result == id).map(|b| (b.group, b.section, b.page));
    let group = match group {
        None => now.and_then(|n| n.0),
        Some(None) => None,
        Some(Some(name)) => Some(group_in(&whole, name)?),
    };
    let report = group.and_then(|g| whole.groups.get(g)).map_or_else(|| whole.clone(), |g| g.report.clone());
    let shown = now.filter(|n| n.0 == group).and_then(|(_, section, page)| Some((section?, page)));
    let section = match section {
        Some(title) => {
            let found = &report.section(title)?.title;
            report.sections.iter().position(|s| s.title == *found).unwrap_or_default()
        }
        None => shown.map(|s| s.0).ok_or("Say which section the table is in, such as `Path coefficients`.")?,
    };
    let of = report.sections.get(section).ok_or("There is no such section.")?;
    let titles = || of.tables.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join(", ");
    let page = match table {
        Some(title) => of.tables.iter().position(|t| t.title.eq_ignore_ascii_case(title.trim())).ok_or_else(|| format!("{} has no table called {title}. It has: {}.", of.title, titles()))?,
        None => shown.filter(|s| s.0 == section).map_or(0, |s| s.1),
    };
    if page >= of.tables.len() {
        return Err(format!("This page has no table. {} has: {}.", of.title, titles()));
    }
    Ok(((group, section, page), report))
}

fn copy(app: &mut App, a: CopyTable) -> Result<TableCopied, String> {
    let id = app.chosen_result(&a.results)?;
    let (place, report) = table_of(app, id, &a.group, &a.section, &a.table)?;
    let section = &report.sections[place.1];
    let arranged = app.binders.iter().find(|b| b.result == id).and_then(|b| b.arranged.get(&place)).map(|a| a.table.clone());
    let table = arranged.as_deref().unwrap_or(&section.tables[place.2]);
    app.clipboard.put(table.copied(&table.all(), usize::from(app.settings.decimals)))?;
    Ok(TableCopied { section: section.title.clone(), table: table.title.clone(), rows: table.rows.len(), columns: table.columns.len() })
}

#[derive(Deserialize, JsonSchema)]
struct ArrangeTable {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// For results of several groups: which one the table is of. What is shown, if left out, and `null` for all of them side by side.
    #[serde(default, deserialize_with = "given")]
    group: Option<Option<String>>,
    /// The title of a section, such as `R-square`. The one that is shown, if left out.
    #[serde(default)]
    section: Option<String>,
    /// The title of one of the section's tables. The one that is shown, or else the first, if left out.
    #[serde(default)]
    table: Option<String>,
    /// What to sort its rows by. Where that is the same, the next one counts. An empty list brings back their own order.
    #[serde(default)]
    sort_by: Option<Vec<Sorted>>,
    /// Shows only rows whose name, or any text in them, has this in it, such as the name of a construct. Empty for all rows.
    #[serde(default)]
    containing: Option<String>,
    /// Shows only rows for which all of these are true, such as `P values` with `good`. An empty list shows all rows.
    #[serde(default)]
    limits: Option<Vec<Limit>>,
    /// The titles of columns to hide. All others are shown, and with an empty list every one.
    #[serde(default)]
    hidden_columns: Option<Vec<String>>,
}

#[derive(Serialize, JsonSchema)]
struct TableArranged {
    section: String,
    table: String,
    /// How many rows are shown, and how many there are.
    rows: usize,
    of_rows: usize,
    /// The columns that are shown.
    columns: Vec<String>,
    arrangement: Arrangement,
}

fn arrange(app: &mut App, a: ArrangeTable) -> Result<TableArranged, String> {
    let id = app.chosen_result(&a.results)?;
    let (place, report) = table_of(app, id, &a.group, &a.section, &a.table)?;
    let (group, section, page) = place;
    let (of, table) = (&report.sections[section], &report.sections[section].tables[page]);
    let now = app.binders.iter().find(|b| b.result == id).and_then(|b| b.arranged.get(&place)).map(|a| a.how.clone()).unwrap_or_default();
    let how = Arrangement {
        sort_by: a.sort_by.unwrap_or(now.sort_by),
        containing: a.containing.unwrap_or(now.containing),
        limits: a.limits.unwrap_or(now.limits),
        hidden_columns: a.hidden_columns.unwrap_or(now.hidden_columns),
    }
    .fitted(table)?;
    app.show_result(id)?;
    app.turn_to_place(id, group)?;
    let binder = app.binder_for(id)?;
    binder.turn(Some(section), page);
    binder.arrange(place, table, how.clone());
    let shown = binder.arranged_now().map_or(table, |a| &a.table);
    Ok(TableArranged {
        section: of.title.clone(),
        table: table.title.clone(),
        rows: shown.rows.len(),
        of_rows: table.rows.len(),
        columns: shown.columns.iter().map(|c| c.title.clone()).collect(),
        arrangement: how,
    })
}

#[derive(Deserialize, JsonSchema)]
struct CompareResults {
    /// The names of two or more results. Those of several groups count once for each group.
    results: Vec<String>,
    /// What to call the comparison. It says what is compared, if left out.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct RenameResults {
    /// The name they have. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// The name they get.
    new_name: String,
}

#[derive(Deserialize, JsonSchema)]
struct DeleteResults {
    /// The names of the results.
    results: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Zoom {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// How large things are, in percent of their usual size, from 10 to 400.
    #[serde(default)]
    percent: Option<f32>,
}

#[derive(Deserialize, JsonSchema)]
struct SetDecimals {
    /// How many.
    #[schemars(range(min = 0, max = 8))]
    decimals: u8,
}

#[derive(Deserialize, JsonSchema)]
struct ReadResults {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// For results of several groups: which one to read. All of them side by side, if left out.
    #[serde(default)]
    group: Option<String>,
    /// The titles of the sections to read, such as `Path coefficients`. If left out, the path coefficients, R-square, and reliability and validity. For CB-SEM also the model fit, and for a CFA the loadings.
    #[serde(default)]
    sections: Vec<String>,
    /// How many decimals the numbers have. 4, if left out.
    #[serde(default)]
    decimals: Option<u8>,
}

/// The sections that are read if nobody says which.
fn main_sections<'a>(report: &'a Report, how: &Calculation) -> Vec<&'a str> {
    if how.analysis.is_some() || how.procedure.is_some() {
        // What they are about comes first.
        return report.sections.iter().take(2).map(|s| s.title.as_str()).collect();
    }
    let fit = how.cbsem.is_some().then_some("Model fit");
    let effects = if report.section("Path coefficients").is_ok() { "Path coefficients" } else { "Outer loadings" };
    fit.into_iter().chain([effects, "R-square", "Reliability and validity"]).collect()
}

/// Results in the list of a project's contents.
#[derive(Serialize, JsonSchema)]
pub(super) struct ResultsListed {
    pub name: String,
    /// Such as `Bootstrapping`.
    pub method: String,
    /// The model they are of, if it is still there.
    pub model: Option<String>,
    /// When they were calculated.
    pub made: String,
}

pub(super) fn results_listed(app: &App) -> Vec<ResultsListed> {
    let Some(document) = app.project.as_ref().map(|p| &p.document) else { return Vec::new() };
    let one = |r: &ResultSet| ResultsListed { name: r.name.clone(), method: r.method.clone(), model: document.model(r.model).map(|m| m.name.clone()), made: crate::when::exact(r.when()) };
    document.results.iter().map(one).collect()
}

/// What there is to know about results, except their numbers.
#[derive(Serialize, JsonSchema)]
pub(crate) struct ResultsStatus {
    name: String,
    method: String,
    /// The name that the model had then. There is none if the method only works on data.
    model: Option<String>,
    /// The name that the data had then.
    data: String,
    /// The group or the filter, unless all rows were used.
    rows: Option<String>,
    /// The groups that were calculated one by one, or the results that are compared. `read_results` and `open_results` have them side by side, or one of them as `group`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    made: String,
    /// What to know before using them. Tell the person about it.
    notes: Vec<String>,
    /// The model was changed since, or deleted. The results are of the model as it was.
    model_changed: bool,
    /// What can be read with `read_results` and shown with `open_results`.
    sections: Vec<SectionListed>,
    /// What the window shows, if they are open.
    shown: Option<Turned>,
}

#[derive(Serialize, JsonSchema)]
struct SectionListed {
    title: String,
    tables: Vec<String>,
    /// How many charts it has.
    charts: usize,
}

#[derive(Serialize, JsonSchema)]
struct Turned {
    /// Which of several groups it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
    section: String,
    /// The table of it, or `Charts`.
    page: Option<String>,
    /// What is written on the model. `choose_numbers` changes it.
    numbers: [Written; 3],
    /// How the table is sorted and filtered and which of its columns are hidden, if it is. `arrange_table` changes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    arranged: Option<Arrangement>,
}

/// One kind of results on a model.
#[derive(Serialize, JsonSchema)]
struct Written {
    /// Where they stand: `constructs`, `paths` or `indicators`.
    on: &'static str,
    shown: Option<String>,
    choices: Vec<String>,
}

fn written(report: &Report, chosen: Chosen) -> [Written; 3] {
    let m = &report.marks;
    [("constructs", &m.constructs, chosen.constructs), ("paths", &m.paths, chosen.paths), ("indicators", &m.indicators, chosen.indicators)].map(|(on, marks, at)| Written {
        on,
        shown: at.and_then(|at| marks.get(at)).map(|m| m.name.clone()),
        choices: marks.iter().map(|m| m.name.clone()).collect(),
    })
}

impl App {
    /// Whether the model of results isn't any more as it was then.
    pub(crate) fn has_changed(&self, set: &ResultSet, then: &Model) -> bool {
        set.how.procedure.is_none() && set.how.compared.is_empty() && self.model(set.model).map_or(true, |now| !now.model.calculates_as(then))
    }
}

pub(crate) fn results_status(app: &mut App, id: u64) -> Result<ResultsStatus, String> {
    let (whole, report) = (app.report_of(id)?, app.shown_report(id)?);
    let set = app.result(id)?;
    let binder = app.binders.iter().find(|s| s.result == id);
    let shown = binder.map(|s| {
        let section = s.section.and_then(|at| report.sections.get(at));
        let group = s.group.and_then(|g| whole.groups.get(g)).map(|g| g.name.clone());
        Turned {
            group,
            section: section.map_or(MODEL, |s| &s.title).into(),
            page: section.map(|of| of.tables.get(s.page).map_or(CHARTS, |t| &t.title).into()),
            numbers: written(&report, s.chosen),
            arranged: s.arranged_now().map(|a| a.how.clone()),
        }
    });
    let listed = |s: &mimamsa_report::Section| SectionListed { title: s.title.clone(), tables: s.tables.iter().map(|t| t.title.clone()).collect(), charts: s.charts.len() };
    Ok(ResultsStatus {
        name: set.name.clone(),
        method: set.method.clone(),
        model: Some(report.model_name.clone()).filter(|m| !m.is_empty()),
        data: report.data_name.clone(),
        rows: set.how.rows(),
        groups: whole.groups.iter().map(|g| g.name.clone()).collect(),
        made: crate::when::exact(set.when()),
        notes: report.notes.clone(),
        model_changed: app.has_changed(set, &report.model),
        sections: report.sections.iter().map(listed).collect(),
        shown,
    })
}

/// Results with their numbers.
#[derive(Serialize, JsonSchema)]
struct ResultsRead {
    name: String,
    method: String,
    /// The groups that were calculated one by one, if it was several.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    groups: Vec<String>,
    /// What to know before using them. Tell the person about it.
    notes: Vec<String>,
    sections: Vec<SectionRead>,
    /// The titles of the sections that weren't asked for.
    others: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct SectionRead {
    title: String,
    /// What it says, and how to read it.
    about: String,
    tables: Vec<TableRead>,
}

#[derive(Serialize, JsonSchema)]
struct TableRead {
    title: String,
    /// What the rows are.
    of: String,
    columns: Vec<String>,
    /// What counts as good and bad in it, if that is colored.
    limits: Option<String>,
    /// A name and a cell for each column. A cell is null where there is nothing to say.
    rows: Vec<Row>,
}

fn read(app: &mut App, a: ReadResults) -> Result<ResultsRead, String> {
    let id = app.chosen_result(&a.results)?;
    let whole = app.report_of(id)?;
    let report = of_group(app, id, a.group.as_deref())?;
    let how = app.result(id)?.how.clone();
    let main = || main_sections(&report, &how);
    let sections =
        if a.sections.is_empty() { main().into_iter().filter_map(|t| report.section(t).ok()).collect() } else { a.sections.iter().map(|t| report.section(t)).collect::<Result<Vec<_>, _>>()? };
    let full = 10f64.powi(i32::from(a.decimals.unwrap_or(4).min(12)));
    let rounded = |cell: &Option<Cell>| match cell {
        Some(Cell::Number(v)) => Some(Cell::Number((v * full).round() / full + 0.0)),
        other => other.clone(),
    };
    let set = app.result(id)?;
    Ok(ResultsRead {
        name: set.name.clone(),
        method: set.method.clone(),
        groups: whole.groups.iter().map(|g| g.name.clone()).collect(),
        notes: report.notes.clone(),
        others: report.sections.iter().filter(|s| !sections.iter().any(|w| w.title == s.title)).map(|s| s.title.clone()).collect(),
        sections: sections
            .into_iter()
            .map(|s| SectionRead {
                title: s.title.clone(),
                about: s.about.clone(),
                tables: s
                    .tables
                    .iter()
                    .map(|t| TableRead {
                        title: t.title.clone(),
                        of: t.of.clone(),
                        columns: t.columns.iter().map(|c| c.title.clone()).collect(),
                        limits: t.colours(),
                        rows: t.rows.iter().map(|r| Row { name: r.name.clone(), cells: r.cells.iter().map(rounded).collect() }).collect(),
                    })
                    .collect(),
            })
            .collect(),
    })
}

#[derive(Deserialize, JsonSchema)]
struct ChooseNumbers {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// What stands in the constructs, such as `R-square`. `null` for nothing.
    #[serde(default, deserialize_with = "given")]
    constructs: Option<Option<String>>,
    /// What stands on the paths, such as `f-square`. `null` for nothing.
    #[serde(default, deserialize_with = "given")]
    paths: Option<Option<String>>,
    /// What stands beside the indicators, such as `Outer weights`. `null` for nothing.
    #[serde(default, deserialize_with = "given")]
    indicators: Option<Option<String>>,
}

fn choose(app: &mut App, a: ChooseNumbers) -> Result<ResultsStatus, String> {
    let id = app.chosen_result(&a.results)?;
    let report = app.shown_report(id)?;
    let mut chosen = app.binder_for(id)?.chosen;
    for (asked, marks, at) in
        [(a.constructs, &report.marks.constructs, &mut chosen.constructs), (a.paths, &report.marks.paths, &mut chosen.paths), (a.indicators, &report.marks.indicators, &mut chosen.indicators)]
    {
        match asked {
            None => {}
            Some(None) => *at = None,
            Some(Some(name)) => {
                let found = marks.iter().position(|m| m.name.eq_ignore_ascii_case(name.trim()));
                let all = || marks.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ");
                *at = Some(found.ok_or_else(|| format!("{name} can't be written there. There is: {}.", all()))?);
            }
        }
    }
    app.binder_for(id)?.chosen = chosen;
    results_status(app, id)
}

#[derive(Deserialize, JsonSchema)]
struct ExportResults {
    /// The name of the results. Those in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// The whole path of the file, such as `~/Documents/results.xlsx`.
    path: String,
    /// Writes over a file that is there already.
    #[serde(default)]
    replace: bool,
    /// Writes tables as they are arranged in the window: sorted, filtered and without hidden columns. Otherwise all of each table is written.
    #[serde(default)]
    arranged: bool,
}

/// What a file of results is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Export {
    Excel,
    Html,
    Picture(Image),
}

impl Export {
    pub const ALL: [(Self, &'static str); 5] =
        [(Self::Excel, "xlsx"), (Self::Html, "html"), (Self::Picture(Image::Png), "png"), (Self::Picture(Image::Svg), "svg"), (Self::Picture(Image::Pdf), "pdf")];

    pub fn of(path: &std::path::Path) -> Result<Self, String> {
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        Self::ALL.into_iter().find(|(_, e)| *e == ending).map(|(kind, _)| kind).ok_or_else(|| "The file's name has to end in .xlsx, .html, .png, .svg or .pdf.".into())
    }
}

#[derive(Serialize, JsonSchema)]
struct ResultsExported {
    /// The file that was written.
    path: String,
}

fn export(app: &mut App, a: ExportResults) -> Result<Later<ResultsExported>, String> {
    let id = app.chosen_result(&a.results)?;
    let report = app.report_of(id)?;
    let path = file(&a.path)?;
    let kind = Export::of(&path)?;
    // A picture can only be of one group.
    let report = match kind {
        Export::Picture(_) => app.shown_report(id)?,
        _ if a.arranged => app.arranged_report(id, report),
        _ => report,
    };
    if matches!(kind, Export::Picture(_)) && !report.has_picture() {
        if !report.groups.is_empty() && !report.model.constructs.is_empty() {
            return Err("Each group has numbers of its own. Turn to one of the groups to make a picture of it.".into());
        }
        return Err("These results have no model to make a picture of. Export them as .xlsx or .html.".into());
    }
    if path.is_dir() {
        return Err(format!("{} is a folder. Add a name for the file.", path.display()));
    }
    if path.exists() && !a.replace {
        return Err(format!("There is already a file {}. Choose another name, or have it replaced.", path.display()));
    }
    let chosen = app.binders.iter().find(|s| s.result == id).map_or(Chosen::FIRST, |s| s.chosen);
    let digits = usize::from(app.settings.decimals);
    let made = crate::when::exact(app.result(id)?.when());
    let made = format!("Calculated with Mimamsa {} on {}", env!("CARGO_PKG_VERSION"), made.split('T').next().unwrap_or_default());
    let title = format!("Exporting {}", path.file_name().unwrap_or_default().to_string_lossy());
    let work = move |progress: &mimamsa_data::Progress| {
        let bytes = match kind {
            Export::Html => html(&report, chosen, digits, &made, CITE).into_bytes(),
            Export::Excel => {
                // Names may have letters that only the computer's fonts have.
                let names: String = report.model.constructs.iter().flat_map(|c| c.indicators.iter().map(|i| &i.name).chain([&c.name])).cloned().collect();
                let painter = Painter::new(&names);
                excel(&report, chosen, digits, &made, &|svg, scale| {
                    progress.check()?;
                    painter.png(svg, scale).map(|(png, _)| png)
                })?
            }
            Export::Picture(kind) => image::draw(report.picture(chosen, digits), kind, image::PRINT)?.0,
        };
        std::fs::write(&path, bytes).map_err(|e| format!("{} couldn't be written: {e}", path.display()))?;
        Ok(ResultsExported { path: path.display().to_string() })
    };
    app.start(title, usize::MAX, work, |_, e| Ok(e))
}

/// How to name the app in a publication.
const CITE: &str = concat!("Mimamsa contributors (2027). Mimamsa (Version ", env!("CARGO_PKG_VERSION"), ") [Computer software].");
