//! What the toolbar, the menus, the search and the keys offer. Each entry runs
//! one of the app's commands.

use egui::{Key, KeyboardShortcut, Modifiers};
use mimamsa_model::{Kind, Model};
use mimamsa_report::Report;
use serde_json::{Value, json};

use crate::analysis::Analysis;
use crate::app::{App, Front};
use crate::board::Tool;
use crate::procedures::{
    AnalyzeVariance, BootstrapRegression, CheckReliability, CompareMeans, CompareMeasures, Correlate, CrossTabulate, Describe, FindFactors, Frequencies, Logistic, Necessity, Procedure, RegressPanel,
    Regression, opening,
};
use crate::project::Calculation;
use crate::results::{Binder, DECIMALS};
use crate::settings::View;
use crate::tabs::Page;

/// What has to be open for something to be possible.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Needs {
    Nothing,
    Project,
    Data,
    /// Data with rows of answers.
    Answers,
    /// Data, a model or results.
    Tab,
    Model,
    /// A model that isn't empty.
    Constructs,
    /// Two or more constructs are selected.
    Several,
    /// Something in a model is selected.
    Picked,
    /// A model for CB-SEM.
    CbSem,
    /// A model, or results of one.
    Calculated,
    /// The same with a model for PLS-SEM.
    PlsSem,
    /// The same with a model for CB-SEM.
    Invariance,
    /// The same with a construct that stands for others.
    Higher,
    /// A model for PLS-SEM that is in front.
    PlsModel,
    Results,
    /// Results with a table in front.
    Table,
    /// Two results or more.
    SeveralResults,
    /// Results with segments.
    Segments,
    /// Results of a linear regression.
    Regression,
    /// Results that say something about each row.
    Scores,
    /// Rows of answers, in front or behind what is in front.
    Rows,
    Undo,
    Redo,
}

pub(crate) struct Action {
    pub icon: &'static str,
    pub title: &'static str,
    /// Other words that people look for it by.
    also: &'static str,
    /// The keys for it, such as `Cmd+O`.
    pub keys: &'static str,
    needs: Needs,
    runs: fn(&App) -> (&'static str, Value),
    /// Whether it is switched on, for what can be switched.
    on: Option<fn(&App) -> bool>,
    /// It is a menu of these instead.
    pub opens: &'static [&'static [&'static Action]],
}

const PLAIN: Action = Action { icon: "", title: "", also: "", keys: "", needs: Needs::Nothing, runs: |_| ("app_status", json!({})), on: None, opens: &[] };

pub(crate) const NEW_PROJECT: Action = Action { icon: "folder-plus", title: "New project", also: "create make", keys: "Cmd+N", runs: |_| dialog("new_project"), ..PLAIN };
pub(crate) const IMPORT: Action = Action { icon: "file-down", title: "Import data", also: "open file csv excel spss stata matrix load", keys: "Cmd+O", runs: |_| dialog("import_data"), ..PLAIN };
pub(crate) const EXPORT: Action = Action { icon: "file-up", title: "Export data", also: "save file csv write", keys: "Cmd+E", needs: Needs::Data, runs: |_| dialog("export_data"), ..PLAIN };
pub(crate) const EXAMPLE: Action = Action { icon: "book-open", title: "Open the example", also: "simulated survey try demo sample", runs: |_| ("open_example", json!({})), ..PLAIN };
const UNDO: Action = Action { icon: "undo-2", title: "Undo", also: "take back", keys: "Cmd+Z", needs: Needs::Undo, runs: |_| ("undo", json!({})), ..PLAIN };
const REDO: Action = Action { icon: "redo-2", title: "Redo", also: "again", keys: "Cmd+Shift+Z", needs: Needs::Redo, runs: |_| ("redo", json!({})), ..PLAIN };
pub(crate) const FILTER: Action = Action {
    icon: "funnel",
    title: "Filter rows",
    also: "select cases where conditions",
    keys: "Cmd+Shift+L",
    needs: Needs::Answers,
    runs: |_| dialog("filter_rows"),
    on: Some(|app| app.tab().is_some_and(|t| !t.filter.is_empty())),
    ..PLAIN
};
pub(crate) const SORT: Action =
    Action { icon: "arrow-down-up", title: "Sort rows", also: "order", needs: Needs::Answers, runs: |_| dialog("sort_rows"), on: Some(|app| app.tab().is_some_and(|t| !t.sort.is_empty())), ..PLAIN };
pub(crate) const MAKE_GROUPS: Action = Action { icon: "users", title: "Make groups", also: "split file generate data groups", needs: Needs::Answers, runs: |_| dialog("make_groups"), ..PLAIN };
pub(crate) const ADD_GROUP: Action = Action { icon: "user-plus", title: "Add a group", also: "new data group conditions", needs: Needs::Answers, runs: |_| dialog("add_group"), ..PLAIN };
const LABELS: Action = Action {
    icon: "tag",
    title: "Show what values stand for",
    also: "value labels",
    needs: Needs::Answers,
    runs: |app| ("show_labels", json!({ "on": !app.tab().is_some_and(|t| t.labels) })),
    on: Some(|app| app.tab().is_some_and(|t| t.labels)),
    ..PLAIN
};
pub(crate) const REVERSE: Action =
    Action { icon: "flip-vertical-2", title: "Reverse variables", also: "reverse code turn around", needs: Needs::Answers, runs: |_| dialog("reverse_variables"), ..PLAIN };
pub(crate) const RECODE: Action = Action { icon: "replace", title: "Recode variables", also: "change values into", needs: Needs::Answers, runs: |_| dialog("recode_variables"), ..PLAIN };
pub(crate) const COMBINE: Action =
    Action { icon: "sigma", title: "Combine variables", also: "compute sum average mean score index difference product", needs: Needs::Answers, runs: |_| dialog("combine_variables"), ..PLAIN };
pub(crate) const DUMMIES: Action = Action { icon: "binary", title: "Make dummy variables", also: "indicator one-hot 0 1", needs: Needs::Answers, runs: |_| dialog("make_dummies"), ..PLAIN };
const CORRELATIONS: Action =
    Action { icon: "grid-3x3", title: "Correlations", also: "covariances relations", needs: Needs::Answers, runs: |_| ("open_data", json!({ "page": "correlations" })), ..PLAIN };
const VARIABLES: Action = Action {
    icon: "table-properties",
    title: "Variables and statistics",
    also: "describe mean deviation indicators",
    needs: Needs::Answers,
    runs: |_| ("open_data", json!({ "page": "variables" })),
    ..PLAIN
};
const ANSWERS: Action = Action { icon: "table-2", title: "Answers", also: "raw data rows cells", needs: Needs::Answers, runs: |_| ("open_data", json!({ "page": "answers" })), ..PLAIN };
const GROUPS: Action = Action { icon: "users", title: "Groups", also: "data groups", needs: Needs::Answers, runs: |_| ("open_data", json!({ "page": "groups" })), ..PLAIN };
pub(crate) const SAVE_ROWS: Action = Action { icon: "copy-plus", title: "Save rows as new data", also: "subset filtered group copy", needs: Needs::Answers, runs: |_| dialog("save_rows"), ..PLAIN };
pub(crate) const ALL_ROWS: Action = Action { icon: "funnel-x", title: "Show all rows", also: "clear filter", needs: Needs::Answers, runs: |_| ("filter_data", json!({ "conditions": [] })), ..PLAIN };
pub(crate) const RENAME_DATA: Action = Action { icon: "pencil", title: "Rename data", needs: Needs::Data, runs: |_| dialog("rename_data"), ..PLAIN };
const CLOSE_TAB: Action = Action { icon: "x", title: "Close tab", also: "data model results", keys: "Cmd+W", needs: Needs::Tab, runs: close, ..PLAIN };
pub(crate) const NEW_MODEL: Action =
    Action { icon: "workflow", title: "New model", also: "create make path sem pls", keys: "Cmd+Shift+N", needs: Needs::Project, runs: |_| dialog("new_model"), ..PLAIN };
pub(crate) const RENAME_MODEL: Action = Action { icon: "pencil", title: "Rename model", needs: Needs::Model, runs: |_| dialog("rename_model"), ..PLAIN };
pub(crate) const COPY_MODEL: Action = Action { icon: "copy", title: "Copy model", also: "duplicate variant", needs: Needs::Model, runs: |_| ("copy_model", json!({})), ..PLAIN };
pub(crate) const EXPORT_MODEL: Action =
    Action { icon: "image-down", title: "Export model as image", also: "save picture png svg pdf figure", keys: "Cmd+Shift+E", needs: Needs::Constructs, runs: |_| dialog("export_model"), ..PLAIN };
pub(crate) const FROM_NAMES: Action = Action {
    icon: "wand-sparkles",
    title: "Make constructs from names",
    also: "automatic group variables latent",
    needs: Needs::Model,
    runs: |_| ("add_constructs", json!({ "from_names": true })),
    ..PLAIN
};
const TOOL_SELECT: Action =
    Action { icon: "mouse-pointer-2", title: "Select and move", also: "tool pointer", keys: "V", needs: Needs::Model, runs: |_| tool("select"), on: Some(|app| uses(app, Tool::Select)), ..PLAIN };
pub(crate) const TOOL_CONSTRUCT: Action = Action {
    icon: "circle-plus",
    title: "Draw a construct",
    also: "tool add latent variable",
    keys: "C",
    needs: Needs::Model,
    runs: |_| tool("construct"),
    on: Some(|app| uses(app, Tool::Construct)),
    ..PLAIN
};
const TOOL_CONNECT: Action = Action {
    icon: "move-up-right",
    title: "Draw paths and moderators",
    also: "tool connect arrow effect interaction",
    keys: "P",
    needs: Needs::Model,
    runs: |_| tool("connect"),
    on: Some(|app| uses(app, Tool::Connect)),
    ..PLAIN
};
const TOOL_COVARY: Action =
    Action { icon: "spline", title: "Draw covariances", also: "tool correlation", needs: Needs::CbSem, runs: |_| tool("covary"), on: Some(|app| uses(app, Tool::Covary)), ..PLAIN };
const TOOL_NOTE: Action =
    Action { icon: "sticky-note", title: "Write a note", also: "tool comment text", keys: "N", needs: Needs::Model, runs: |_| tool("note"), on: Some(|app| uses(app, Tool::Note)), ..PLAIN };
pub(crate) const ARRANGE: Action = Action { icon: "network", title: "Arrange automatically", also: "layout tidy align", needs: Needs::Constructs, runs: |_| ("arrange_model", json!({})), ..PLAIN };
const ALIGN: Action = Action { also: "align line up constructs", needs: Needs::Several, ..PLAIN };
const LEFTS: Action = Action { icon: "align-start-vertical", title: "Align left edges", runs: |app| align(app, "left"), ..ALIGN };
const CENTERS: Action = Action { icon: "align-center-vertical", title: "Align below each other", runs: |app| align(app, "center"), ..ALIGN };
const RIGHTS: Action = Action { icon: "align-end-vertical", title: "Align right edges", runs: |app| align(app, "right"), ..ALIGN };
const TOPS: Action = Action { icon: "align-start-horizontal", title: "Align upper edges", runs: |app| align(app, "top"), ..ALIGN };
const MIDDLES: Action = Action { icon: "align-center-horizontal", title: "Align beside each other", runs: |app| align(app, "middle"), ..ALIGN };
const BOTTOMS: Action = Action { icon: "align-end-horizontal", title: "Align lower edges", runs: |app| align(app, "bottom"), ..ALIGN };
const ACROSS: Action = Action { icon: "align-horizontal-space-around", title: "Spread evenly across", runs: |app| align(app, "spread_across"), ..ALIGN };
const DOWN: Action = Action { icon: "align-vertical-space-around", title: "Spread evenly down", runs: |app| align(app, "spread_down"), ..ALIGN };
const DELETE_PARTS: Action = Action {
    icon: "trash-2",
    title: "Delete what is selected",
    also: "remove construct path indicator",
    needs: Needs::Picked,
    runs: |app| ("delete_from_model", json!({ "parts": app.board().map(|b| b.picked.clone()).unwrap_or_default() })),
    ..PLAIN
};
pub(crate) const ESTIMATE: Action = Action {
    icon: "play",
    title: "Calculate the model",
    also: "estimate run algorithm pls-sem cb-sem cfa factor analysis consistent plsc gsca generalized structured component analysis path coefficients r-square reliability validity fit",
    keys: "Cmd+R",
    needs: Needs::Calculated,
    runs: |app| dialog(if covariance_based(app) { "estimate_cbsem" } else { "estimate_pls" }),
    ..PLAIN
};
pub(crate) const BOOTSTRAP: Action = Action {
    icon: "dices",
    title: "Bootstrapping",
    also: "calculate significance test p values t confidence intervals mediation moderation",
    keys: "Cmd+Shift+R",
    needs: Needs::Calculated,
    runs: |app| dialog(if covariance_based(app) { "bootstrap_cbsem" } else { "bootstrap_pls" }),
    ..PLAIN
};
const METHOD: Action = Action { needs: Needs::PlsSem, ..PLAIN };
pub(crate) const PREDICT: Action =
    Action { icon: "telescope", title: "PLSpredict and CVPAT", also: "out-of-sample prediction predictive power q2 folds cross-validation", runs: |_| dialog("predict_pls"), ..METHOD };
pub(crate) const COMPARE_MODELS: Action = Action {
    icon: "scale",
    title: "Compare with another model",
    also: "model comparison selection bic aic akaike cvpat better fit chi-square difference test nested",
    needs: Needs::Calculated,
    runs: |app| dialog(if covariance_based(app) { "compare_cbsem_models" } else { "compare_models" }),
    ..PLAIN
};
pub(crate) const PERMUTE: Action =
    Action { icon: "shuffle", title: "Permutation test and MICOM", also: "compare groups measurement invariance difference", runs: |_| dialog("permute_groups"), ..METHOD };
pub(crate) const INVARIANCE: Action = Action {
    icon: "ruler",
    title: "Measurement invariance",
    also: "compare groups configural weak metric strong scalar strict partial equal loadings intercepts",
    needs: Needs::Invariance,
    runs: |_| dialog("test_invariance"),
    ..PLAIN
};
pub(crate) const MULTIGROUP: Action = Action {
    icon: "git-compare",
    title: "Multigroup analysis (MGA)",
    also: "compare groups difference henseler parametric welch cb-sem",
    needs: Needs::Calculated,
    runs: |app| dialog(if covariance_based(app) { "compare_cbsem_groups" } else { "compare_groups" }),
    ..PLAIN
};
pub(crate) const IMPORTANCE: Action = Action { icon: "map", title: "Importance-performance map", also: "ipma priorities improve", runs: |_| dialog("map_importance"), ..METHOD };
pub(crate) const FIMIX: Action =
    Action { icon: "chart-pie", title: "Segments with FIMIX-PLS", also: "finite mixture unobserved heterogeneity clusters latent classes", runs: |_| dialog("fimix_segments"), ..METHOD };
pub(crate) const POS: Action =
    Action { icon: "group", title: "Segments with PLS-POS", also: "prediction-oriented segmentation unobserved heterogeneity clusters", runs: |_| dialog("pos_segments"), ..METHOD };
pub(crate) const TETRADS: Action =
    Action { icon: "scan-search", title: "Tetrad analysis (CTA-PLS)", also: "confirmatory reflective formative measurement", runs: |_| dialog("test_tetrads"), ..METHOD };
pub(crate) const COMPONENTS: Action =
    Action { icon: "boxes", title: "Principal components (PCA)", also: "factor analysis eigenvalues scree plot dimensions", needs: Needs::Calculated, runs: |_| dialog("find_components"), ..PLAIN };
pub(crate) const BLINDFOLD: Action = Action { icon: "eye-off", title: "Blindfolding", also: "q2 stone geisser redundancy omission distance", runs: |_| dialog("blindfold_pls"), ..METHOD };
pub(crate) const PROCESS: Action = Action {
    icon: "split",
    title: "Mediation and moderation (PROCESS)",
    also: "hayes regression conditional indirect effects moderated mediation index johnson neyman interaction",
    runs: |_| dialog("analyze_paths"),
    ..METHOD
};
pub(crate) const HIGHER_ORDER: Action = Action {
    icon: "layers-2",
    title: "Add a higher-order construct",
    also: "second order hierarchical component hoc repeated indicators",
    needs: Needs::PlsModel,
    runs: |_| dialog("add_higher_order"),
    ..PLAIN
};
pub(crate) const TWO_STAGES: Action =
    Action { icon: "list-ordered", title: "Make two stages", also: "higher order two-stage disjoint embedded", needs: Needs::Higher, runs: |_| dialog("make_two_stages"), ..PLAIN };
pub(crate) const MAKE_MODEL: Action = Action {
    icon: "workflow",
    title: "Make a model of this regression",
    also: "regression convert turn into pls-sem cb-sem path",
    needs: Needs::Regression,
    runs: |_| dialog("make_model_of_regression"),
    ..PLAIN
};
pub(crate) const ADD_SEGMENTS: Action =
    Action { icon: "users-round", title: "Add segments to the data", also: "groups membership fimix pos save", needs: Needs::Segments, runs: |_| dialog("add_segments"), ..PLAIN };
pub(crate) const MORE: Action = Action {
    icon: "flask-conical",
    title: "More calculations",
    needs: Needs::Calculated,
    opens: &[&[&PREDICT, &COMPARE_MODELS], &[&PERMUTE, &INVARIANCE, &MULTIGROUP], &[&IMPORTANCE], &[&FIMIX, &POS], &[&PROCESS], &[&TETRADS, &COMPONENTS, &BLINDFOLD], &[&TWO_STAGES]],
    ..PLAIN
};

/// The button for a method that works on data.
const fn method<T: Procedure>() -> Action {
    Action { icon: T::ICON, title: T::TITLE, also: T::ALSO, needs: Needs::Rows, runs: opening::<T>, ..PLAIN }
}
const DESCRIBE: Action = method::<Describe>();
const FREQUENCIES: Action = method::<Frequencies>();
const CROSSTABS: Action = method::<CrossTabulate>();
const TEST_CORRELATIONS: Action = method::<Correlate>();
const MEANS: Action = method::<CompareMeans>();
const VARIANCE: Action = method::<AnalyzeVariance>();
const MEASURES: Action = method::<CompareMeasures>();
const REGRESSION: Action = method::<Regression>();
const BOOTSTRAP_REGRESSION: Action = method::<BootstrapRegression>();
const LOGISTIC: Action = method::<Logistic>();
const PANEL: Action = method::<RegressPanel>();
const FACTORS: Action = method::<FindFactors>();
const RELIABILITY: Action = method::<CheckReliability>();
const NECESSITY: Action = method::<Necessity>();
pub(crate) const ANALYZE: Action = Action {
    icon: "calculator",
    title: "Analyze data",
    needs: Needs::Rows,
    opens: &[
        &[&DESCRIBE, &FREQUENCIES, &CROSSTABS, &TEST_CORRELATIONS],
        &[&MEANS, &VARIANCE, &MEASURES],
        &[&REGRESSION, &BOOTSTRAP_REGRESSION, &LOGISTIC, &PANEL],
        &[&FACTORS, &RELIABILITY],
        &[&NECESSITY],
    ],
    ..PLAIN
};

/// The button for the method that works on data and has this command.
pub(crate) fn action_for(command: &str) -> Option<&'static Action> {
    let title = crate::procedures::offer(command)?.title;
    ANALYZE.opens.iter().copied().flatten().copied().find(|a| a.title == title)
}

/// Why there is nothing to compare.
pub(crate) const LACKS_RESULTS: &str = "Calculate something else first, such as another model. Then there are results to compare.";

/// What made these results, to do it again.
pub(crate) fn made_by(how: &Calculation) -> &'static Action {
    if !how.compared.is_empty() {
        return &COMPARE_RESULTS;
    }
    if let Some(procedure) = &how.procedure {
        return action_for(&procedure.name).unwrap_or(&ANALYZE);
    }
    match &how.analysis {
        None if how.bootstrap.is_some() => &BOOTSTRAP,
        None => &ESTIMATE,
        Some(Analysis::Predict(_)) => &PREDICT,
        Some(Analysis::Compare { .. } | Analysis::Fit { .. }) => &COMPARE_MODELS,
        Some(Analysis::Permutation { .. }) => &PERMUTE,
        Some(Analysis::Multigroup { .. } | Analysis::Groups { .. }) => &MULTIGROUP,
        Some(Analysis::Invariance { .. }) => &INVARIANCE,
        Some(Analysis::Importance { .. }) => &IMPORTANCE,
        Some(Analysis::Fimix(_)) => &FIMIX,
        Some(Analysis::Pos(_)) => &POS,
        Some(Analysis::Tetrads) => &TETRADS,
        Some(Analysis::Components { .. }) => &COMPONENTS,
        Some(Analysis::Blindfold { .. }) => &BLINDFOLD,
        Some(Analysis::Process(_)) => &PROCESS,
    }
}
pub(crate) const EXPORT_RESULTS: Action =
    Action { icon: "file-up", title: "Export results", also: "save report excel html picture tables", needs: Needs::Results, runs: |_| dialog("export_results"), ..PLAIN };
pub(crate) const RENAME_RESULTS: Action = Action { icon: "pencil", title: "Rename results", needs: Needs::Results, runs: |_| dialog("rename_results"), ..PLAIN };
pub(crate) const ADD_SCORES: Action = Action {
    icon: "between-vertical-end",
    title: "Add scores to the data",
    also: "latent variable construct scores predictions residuals probabilities",
    needs: Needs::Scores,
    runs: |_| ("add_scores_to_data", json!({})),
    ..PLAIN
};
const COPY_TABLE: Action = Action { icon: "copy", title: "Copy the table", also: "clipboard word excel paste results", needs: Needs::Table, runs: |_| ("copy_table", json!({})), ..PLAIN };
pub(crate) const ARRANGE_TABLE: Action = Action {
    icon: "list-filter",
    title: "Arrange the table",
    also: "sort filter hide columns rows order results significant",
    needs: Needs::Table,
    runs: |_| dialog("arrange_table"),
    on: Some(|app| app.binder().is_some_and(|b| b.arranged_now().is_some())),
    ..PLAIN
};
pub(crate) const COMPARE_RESULTS: Action = Action {
    icon: "columns-2",
    title: "Compare results",
    also: "side by side difference two models calculations before after",
    needs: Needs::SeveralResults,
    runs: |_| dialog("compare_results"),
    ..PLAIN
};
const FEWER_DECIMALS: Action = Action {
    icon: "decimals-arrow-left",
    title: "Fewer decimals",
    also: "digits places round precision",
    needs: Needs::Results,
    runs: |app| ("set_decimals", json!({ "decimals": app.settings.decimals.saturating_sub(1) })),
    ..PLAIN
};
const MORE_DECIMALS: Action = Action {
    icon: "decimals-arrow-right",
    title: "More decimals",
    also: "digits places round precision",
    needs: Needs::Results,
    runs: |app| ("set_decimals", json!({ "decimals": (app.settings.decimals + 1).min(DECIMALS) })),
    ..PLAIN
};
const RENAME_PROJECT: Action = Action { icon: "pencil", title: "Rename project", needs: Needs::Project, runs: |_| dialog("rename_project"), ..PLAIN };
const DELETE_PROJECT: Action = Action { icon: "trash-2", title: "Delete project", also: "remove trash", needs: Needs::Project, runs: |_| dialog("delete_project"), ..PLAIN };
const CLOSE_PROJECT: Action = Action { icon: "folder", title: "Close project", needs: Needs::Project, runs: |_| ("close_project", json!({})), ..PLAIN };
pub(crate) const LEFT: Action = Action {
    icon: "panel-left",
    title: "Left sidebar",
    also: "show hide fold",
    keys: "Cmd+B",
    runs: |app| ("show_sidebars", json!({ "left": !app.sides()[0] })),
    on: Some(|app| app.sides()[0]),
    ..PLAIN
};
pub(crate) const RIGHT: Action = Action {
    icon: "panel-right",
    title: "Right sidebar",
    also: "show hide fold details",
    keys: "Cmd+Alt+B",
    needs: Needs::Tab,
    runs: |app| ("show_sidebars", json!({ "right": !app.sides()[1] })),
    on: Some(|app| app.sides()[1]),
    ..PLAIN
};
pub(crate) const PROJECTS: Action =
    Action { icon: "folder", title: "Projects", also: "show view", keys: "Cmd+1", runs: |app| view(app, View::Projects), on: Some(|app| shows(app, View::Projects)), ..PLAIN };
pub(crate) const DATA: Action = Action { icon: "database", title: "Data", also: "show view", keys: "Cmd+2", runs: |app| view(app, View::Data), on: Some(|app| shows(app, View::Data)), ..PLAIN };
pub(crate) const MODELS: Action =
    Action { icon: "waypoints", title: "Models", also: "show view", keys: "Cmd+3", runs: |app| view(app, View::Models), on: Some(|app| shows(app, View::Models)), ..PLAIN };
pub(crate) const RESULTS: Action =
    Action { icon: "chart-column", title: "Results", also: "show view", keys: "Cmd+4", runs: |app| view(app, View::Results), on: Some(|app| shows(app, View::Results)), ..PLAIN };
pub(crate) const SETTINGS: Action = Action { icon: "settings", title: "Settings", also: "preferences theme dark light ai connect", keys: "Cmd+,", runs: |_| dialog("settings"), ..PLAIN };
pub(crate) const ABOUT: Action = Action { icon: "info", title: "About Mimamsa", also: "version licence help", runs: |_| dialog("about"), ..PLAIN };

/// Whether what would be calculated now is a CB-SEM model.
fn covariance_based(app: &App) -> bool {
    app.to_calculate(&None).and_then(|id| app.model(id)).is_ok_and(|m| m.model.kind == Kind::CbSem)
}

/// The toolbar, in groups.
pub(crate) const TOOLBAR: &[&[&Action]] =
    &[&[&NEW_PROJECT, &IMPORT, &EXPORT], &[&UNDO, &REDO], &[&ANALYZE, &CORRELATIONS], &[&FILTER, &SORT, &MAKE_GROUPS, &LABELS], &[&REVERSE, &RECODE, &COMBINE, &DUMMIES]];

/// The same while a model is in front.
pub(crate) const MODEL_TOOLBAR: &[&[&Action]] = &[
    &[&NEW_MODEL, &IMPORT, &EXPORT_MODEL],
    &[&UNDO, &REDO],
    &[&ESTIMATE, &BOOTSTRAP, &MORE, &ANALYZE],
    &[&TOOL_SELECT, &TOOL_CONSTRUCT, &TOOL_CONNECT, &TOOL_COVARY, &TOOL_NOTE],
    &[&HIGHER_ORDER, &ARRANGE],
    ALIGNMENTS,
];

/// While results are in front.
pub(crate) const RESULTS_TOOLBAR: &[&[&Action]] =
    &[&[&NEW_MODEL, &IMPORT, &EXPORT_RESULTS], &[&UNDO, &REDO], &[&ESTIMATE, &BOOTSTRAP, &MORE, &ANALYZE], &[&COMPARE_RESULTS, &ADD_SCORES, &ADD_SEGMENTS]];
#[cfg(any(test, target_os = "macos"))]
const LINE_UP: Action = Action { icon: "align-start-vertical", title: "Line up", needs: Needs::Several, opens: &[&[&LEFTS, &CENTERS, &RIGHTS, &TOPS, &MIDDLES, &BOTTOMS], &[&ACROSS, &DOWN]], ..PLAIN };
pub(crate) const ALIGNMENTS: &[&Action] = &[&LEFTS, &CENTERS, &RIGHTS, &TOPS, &MIDDLES, &BOTTOMS, &ACROSS, &DOWN];

/// The menus at the top of a Mac's screen, in groups. All that can be searched
/// for is in one of them, but for the settings and what the app is, which are in
/// the menu with the app's name.
#[cfg(any(test, target_os = "macos"))]
pub(crate) const MENUS: &[(&str, &[&[&Action]])] = &[
    ("File", &[&[&NEW_PROJECT, &EXAMPLE], &[&IMPORT, &NEW_MODEL], &[&EXPORT, &EXPORT_MODEL, &EXPORT_RESULTS], &[&RENAME_PROJECT, &DELETE_PROJECT], &[&CLOSE_TAB, &CLOSE_PROJECT]]),
    ("Edit", &[&[&UNDO, &REDO]]),
    ("View", &[&[&PROJECTS, &DATA, &MODELS, &RESULTS], &[&VARIABLES, &ANSWERS, &CORRELATIONS, &GROUPS], &[&LABELS], &[&LEFT, &RIGHT]]),
    ("Data", &[&[&FILTER, &ALL_ROWS, &SORT], &[&MAKE_GROUPS, &ADD_GROUP, &SAVE_ROWS], &[&REVERSE, &RECODE, &COMBINE, &DUMMIES], &[&RENAME_DATA]]),
    (
        "Model",
        &[
            &[&TOOL_SELECT, &TOOL_CONSTRUCT, &TOOL_CONNECT, &TOOL_COVARY, &TOOL_NOTE],
            &[&FROM_NAMES, &HIGHER_ORDER, &TWO_STAGES],
            &[&ARRANGE, &LINE_UP],
            &[&DELETE_PARTS],
            &[&RENAME_MODEL, &COPY_MODEL],
        ],
    ),
    ("Calculate", &[&[&ESTIMATE, &BOOTSTRAP], &[&PREDICT, &COMPARE_MODELS], &[&PERMUTE, &INVARIANCE, &MULTIGROUP], &[&IMPORTANCE], &[&FIMIX, &POS], &[&PROCESS], &[&TETRADS, &COMPONENTS, &BLINDFOLD]]),
    ("Analyze", ANALYZE.opens),
    ("Results", &[&[&COPY_TABLE, &ARRANGE_TABLE], &[&FEWER_DECIMALS, &MORE_DECIMALS], &[&COMPARE_RESULTS], &[&ADD_SCORES, &ADD_SEGMENTS, &MAKE_MODEL], &[&RENAME_RESULTS]]),
];

/// Everything that can be searched for, the most usual first.
pub(crate) const ALL: &[&Action] = &[
    &IMPORT,
    &NEW_MODEL,
    &ESTIMATE,
    &BOOTSTRAP,
    &PREDICT,
    &COMPARE_MODELS,
    &PERMUTE,
    &INVARIANCE,
    &MULTIGROUP,
    &IMPORTANCE,
    &FIMIX,
    &POS,
    &TETRADS,
    &COMPONENTS,
    &BLINDFOLD,
    &PROCESS,
    &DESCRIBE,
    &FREQUENCIES,
    &CROSSTABS,
    &TEST_CORRELATIONS,
    &MEANS,
    &VARIANCE,
    &MEASURES,
    &REGRESSION,
    &BOOTSTRAP_REGRESSION,
    &LOGISTIC,
    &PANEL,
    &FACTORS,
    &RELIABILITY,
    &NECESSITY,
    &EXPORT,
    &EXPORT_MODEL,
    &EXPORT_RESULTS,
    &NEW_PROJECT,
    &EXAMPLE,
    &TOOL_SELECT,
    &TOOL_CONSTRUCT,
    &TOOL_CONNECT,
    &TOOL_COVARY,
    &TOOL_NOTE,
    &FROM_NAMES,
    &HIGHER_ORDER,
    &TWO_STAGES,
    &ARRANGE,
    &UNDO,
    &REDO,
    &FILTER,
    &ALL_ROWS,
    &SORT,
    &VARIABLES,
    &ANSWERS,
    &CORRELATIONS,
    &GROUPS,
    &MAKE_GROUPS,
    &ADD_GROUP,
    &SAVE_ROWS,
    &REVERSE,
    &RECODE,
    &COMBINE,
    &DUMMIES,
    &LABELS,
    &LEFTS,
    &CENTERS,
    &RIGHTS,
    &TOPS,
    &MIDDLES,
    &BOTTOMS,
    &ACROSS,
    &DOWN,
    &DELETE_PARTS,
    &RENAME_DATA,
    &RENAME_MODEL,
    &COPY_MODEL,
    &RENAME_RESULTS,
    &ADD_SCORES,
    &ADD_SEGMENTS,
    &MAKE_MODEL,
    &COMPARE_RESULTS,
    &COPY_TABLE,
    &ARRANGE_TABLE,
    &FEWER_DECIMALS,
    &MORE_DECIMALS,
    &CLOSE_TAB,
    &RENAME_PROJECT,
    &CLOSE_PROJECT,
    &DELETE_PROJECT,
    &PROJECTS,
    &DATA,
    &MODELS,
    &RESULTS,
    &LEFT,
    &RIGHT,
    &SETTINGS,
    &ABOUT,
];

fn dialog(name: &str) -> (&'static str, Value) {
    ("open_dialog", json!({ "dialog": name }))
}

/// Closes what is in front.
fn close(app: &App) -> (&'static str, Value) {
    let name = match app.front {
        Some(Front::Model(_)) => "close_model",
        Some(Front::Results(_)) => "close_results",
        _ => "close_data",
    };
    (name, json!({}))
}

fn tool(name: &str) -> (&'static str, Value) {
    ("use_tool", json!({ "tool": name }))
}

fn uses(app: &App, tool: Tool) -> bool {
    app.board().is_some_and(|b| b.tool == tool)
}

fn align(app: &App, how: &str) -> (&'static str, Value) {
    ("arrange_model", json!({ "how": how, "constructs": app.board().map(|b| b.picked.constructs.clone()).unwrap_or_default() }))
}

fn shows(app: &App, view: View) -> bool {
    app.sides()[0] && app.settings.view == view
}

/// Shows it in the left sidebar, or folds that away if it is there already.
fn view(app: &App, view: View) -> (&'static str, Value) {
    if shows(app, view) { ("show_sidebars", json!({ "left": false })) } else { ("show_view", json!({ "view": view })) }
}

impl Action {
    /// Its name, its keys, and why it can't be used now.
    pub fn tip(&self, lacks: Option<&str>) -> String {
        let keys = if self.keys.is_empty() { String::new() } else { format!("  {}", mimamsa_ui::icons::shortcut(self.keys)) };
        let why = lacks.map_or_else(String::new, |why| format!("\n{why}"));
        format!("{}{keys}{why}", self.title)
    }

    pub fn is_on(&self, app: &App) -> Option<bool> {
        self.on.map(|on| on(app))
    }

    /// The keys for it, unless they are letters alone, which are for typing, too.
    #[cfg(target_os = "macos")]
    pub fn chord(&self) -> Option<KeyboardShortcut> {
        shortcut(self.keys).filter(|k| !k.modifiers.is_none())
    }

    #[cfg(target_os = "macos")]
    pub fn can_be_on(&self) -> bool {
        self.on.is_some()
    }

    /// Whether it is about the last steps, or else the last words while typing.
    #[cfg(target_os = "macos")]
    pub fn goes_through_steps(&self) -> bool {
        matches!(self.needs, Needs::Undo | Needs::Redo)
    }

    /// Whether all of these words, in small letters, are in its name or beside it.
    pub fn is_called(&self, words: &[&str]) -> bool {
        let title = self.title.to_lowercase();
        words.iter().all(|w| title.contains(w) || self.also.contains(w))
    }
}

/// `Cmd+Shift+Z` as egui needs it.
fn shortcut(keys: &str) -> Option<KeyboardShortcut> {
    let mut modifiers = Modifiers::NONE;
    let mut key = None;
    for part in keys.split('+') {
        match part {
            "Cmd" => modifiers |= Modifiers::COMMAND,
            "Shift" => modifiers |= Modifiers::SHIFT,
            "Alt" => modifiers |= Modifiers::ALT,
            name => key = Key::from_name(name),
        }
    }
    Some(KeyboardShortcut::new(modifiers, key?))
}

impl App {
    /// Why this can't be done now.
    pub(crate) fn lacks(&self, action: &Action) -> Option<&'static str> {
        let steps = || self.project.as_ref().map(|p| p.steps()).unwrap_or_default();
        let matrix = || self.tab().and_then(|t| self.set(t.data).ok()).is_some_and(|d| d.is_matrix());
        let model = self.board().and_then(|b| self.model(b.model).ok()).map(|m| &m.model);
        let calculated = || self.to_calculate(&None).and_then(|id| self.model(id)).ok().map(|m| &m.model);
        let pls = |m: &Model| m.kind == Kind::PlsSem;
        let segments = || self.binder().and_then(|b| self.result(b.result).ok()).is_some_and(|r| matches!(r.how.analysis, Some(Analysis::Fimix(_) | Analysis::Pos(_))));
        let regression = || self.binder().and_then(|b| self.result(b.result).ok()).and_then(|r| r.how.procedure.as_ref()?.regression()).is_some();
        let method = || self.result(self.binder()?.result).ok()?.how.procedure.as_ref()?.offer().ok();
        let table = || {
            let report = |b: &Binder| self.project.as_ref().and_then(|p| p.known_report(b.result));
            self.binder().is_some_and(|b| {
                let pages = |r: &Report| b.section.and_then(|s| r.sections.get(s)).map_or(0, |s| s.tables.len());
                report(b).is_some_and(|r| b.page < b.group.and_then(|g| r.groups.get(g)).map_or_else(|| pages(&r), |g| pages(&g.report)))
            })
        };
        let all_groups = || self.binder().is_some_and(|b| b.group.is_none() && self.result(b.result).is_ok_and(|r| !r.how.groups.is_empty()));
        let comparison = || self.binder().and_then(|b| self.result(b.result).ok()).is_some_and(|r| !r.how.compared.is_empty());
        let nothing_to_add = || method().is_some_and(|o| o.adds.is_empty());
        match action.needs {
            Needs::Undo if steps().0.is_none() => Some("There is nothing to undo."),
            Needs::Redo if steps().1.is_none() => Some("There is nothing to redo."),
            Needs::Project if self.project.is_none() => Some("Open a project first."),
            Needs::Data | Needs::Answers if self.tab().is_none() => Some("Open some data first."),
            Needs::Tab if self.front.is_none() => Some("Open some data or a model first."),
            Needs::Results | Needs::Table | Needs::Segments | Needs::Scores | Needs::Regression if self.binder().is_none() => Some("Open some results first."),
            Needs::Table if !table() => Some("Turn to a table first."),
            Needs::Regression if !regression() => Some(crate::stages::NO_REGRESSION),
            Needs::SeveralResults if self.project.as_ref().is_none_or(|p| p.document.results.iter().filter(|r| r.how.compared.is_empty()).count() < 2) => Some(LACKS_RESULTS),
            Needs::Scores if comparison() => Some(crate::results::COMPARISON),
            Needs::Scores if nothing_to_add() => Some(crate::procedures::NOTHING_TO_ADD),
            Needs::Scores if all_groups() => Some("Turn to one of the groups first."),
            Needs::Rows if self.to_analyze(&None).is_err() => Some("Open some data with rows of answers first."),
            Needs::Segments if !segments() => Some("These results have no segments. FIMIX-PLS and PLS-POS look for them."),
            Needs::PlsSem | Needs::Higher | Needs::Invariance if calculated().is_none() => Some("Open a model first."),
            Needs::PlsSem | Needs::Higher if !calculated().is_some_and(pls) => Some("This is only for PLS-SEM models."),
            Needs::Invariance if calculated().is_some_and(pls) => Some("This is only for CB-SEM models. For PLS-SEM models, the permutation test says it."),
            Needs::Higher if calculated().is_some_and(|m| m.higher().is_empty()) => Some("The model has no higher-order construct."),
            Needs::Calculated if self.to_calculate(&None).is_err() => Some("Open a model first."),
            Needs::Model | Needs::Constructs | Needs::Several | Needs::Picked | Needs::CbSem | Needs::PlsModel if model.is_none() => Some("Open a model first."),
            Needs::PlsModel if !model.is_some_and(pls) => Some("This is only for PLS-SEM models."),
            Needs::Constructs | Needs::PlsModel if model.is_some_and(|m| m.constructs.is_empty()) => Some("The model has no constructs yet."),
            Needs::Several if self.board().is_some_and(|b| b.picked.constructs.len() < 2) => Some("Select two or more constructs first."),
            Needs::Picked if self.board().is_some_and(|b| b.picked.is_empty()) => Some("Select something in the model first."),
            Needs::CbSem if model.is_some_and(|m| m.kind != Kind::CbSem) => Some("Only CB-SEM models have covariances."),
            Needs::Answers if matrix() => Some("This data is a matrix without rows of answers."),
            _ => None,
        }
    }

    pub(crate) fn press(&mut self, action: &Action) {
        if self.lacks(action).is_none() {
            let (name, arguments) = (action.runs)(self);
            self.ask(name, arguments);
        }
    }

    /// Runs what a person asks for with the keyboard.
    pub(super) fn keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        let mut all: Vec<(&Action, KeyboardShortcut)> = ALL.iter().filter_map(|a| Some((*a, shortcut(a.keys)?))).collect();
        // `Cmd+Shift+Z` is not `Cmd+Z`.
        all.sort_by_key(|(_, s)| !(s.modifiers.shift || s.modifiers.alt));
        for (action, keys) in all {
            // While typing, taking back means the last words, and letters are letters.
            if typing && (matches!(action.needs, Needs::Undo | Needs::Redo) || keys.modifiers.is_none()) {
                continue;
            }
            if ctx.input_mut(|i| i.consume_shortcut(&keys)) {
                self.press(action);
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::K))) {
            self.drafts.search.begin();
        }
    }

    /// A menu with lines between its groups. In a small window it scrolls.
    pub(super) fn groups_of(&mut self, ui: &mut egui::Ui, groups: &[&[&'static Action]]) {
        let (one, apart) = (ui.spacing().interact_size.y, ui.spacing().item_spacing.y);
        let tall: f32 = groups.iter().map(|g| g.len() as f32 * (one + apart) + one / 2.0).sum();
        let room = ui.ctx().content_rect().height() - 2.0 * mimamsa_ui::space::L;
        if tall > room {
            mimamsa_ui::Scroll::vertical().auto_shrink([true, true]).max_height(room).show(ui, |ui| {
                // The scroll bar takes some of the width.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                self.all_groups(ui, groups);
            });
        } else {
            self.all_groups(ui, groups);
        }
    }

    fn all_groups(&mut self, ui: &mut egui::Ui, groups: &[&[&'static Action]]) {
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            self.menu(ui, group);
        }
    }

    /// What the page that is open can do, for menus.
    pub(super) fn menu(&mut self, ui: &mut egui::Ui, actions: &[&'static Action]) {
        for action in actions {
            let lacks = self.lacks(action);
            if !action.opens.is_empty() {
                let button = egui::Button::new(mimamsa_ui::icons::with(action.icon, action.title));
                ui.add_enabled_ui(lacks.is_none(), |ui| mimamsa_ui::menu_with(ui, button, false, |ui| self.groups_of(ui, action.opens)));
                continue;
            }
            let keys = if action.keys.is_empty() { String::new() } else { mimamsa_ui::icons::shortcut(action.keys) };
            let button = egui::Button::new(mimamsa_ui::icons::with(action.icon, action.title)).shortcut_text(keys);
            let r = ui.add_enabled(lacks.is_none(), button);
            if r.on_disabled_hover_text(lacks.unwrap_or_default()).clicked() {
                self.press(action);
                ui.close();
            }
        }
    }
}

/// The pages of some data, with their names.
pub(super) const PAGES: [(Page, &str); 4] = [(Page::Variables, "Variables"), (Page::Answers, "Answers"), (Page::Correlations, "Correlations"), (Page::Groups, "Groups")];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menus_have_everything_once() {
        let inner = |a: &&'static Action| if a.opens.is_empty() { vec![*a] } else { a.opens.iter().copied().flatten().copied().collect() };
        let mut titles: Vec<&str> = MENUS.iter().flat_map(|(_, groups)| groups.iter().copied().flatten()).flat_map(inner).map(|a| a.title).collect();
        titles.extend([SETTINGS.title, ABOUT.title]);
        let mut all: Vec<&str> = ALL.iter().map(|a| a.title).collect();
        titles.sort_unstable();
        all.sort_unstable();
        assert_eq!(titles, all);
    }

    #[test]
    fn every_action_can_be_found_and_shown() {
        let mut keys = std::collections::HashSet::new();
        for action in ALL {
            assert!(!action.title.is_empty() && !mimamsa_ui::icons::icon(action.icon).is_empty(), "{} has no picture called {}", action.title, action.icon);
            assert_eq!(action.also, action.also.to_lowercase(), "words to search by are in small letters");
            if !action.keys.is_empty() {
                assert!(shortcut(action.keys).is_some(), "{}", action.keys);
                assert!(keys.insert(action.keys), "{} is there twice", action.keys);
            }
        }
        let menus = MORE.opens.iter().chain(ANALYZE.opens).copied().flatten();
        for action in TOOLBAR.iter().chain(MODEL_TOOLBAR).chain(RESULTS_TOOLBAR).copied().flatten().filter(|a| a.opens.is_empty()).chain(menus) {
            assert!(ALL.iter().any(|a| a.title == action.title), "{} can't be searched for", action.title);
        }
        assert!(FILTER.is_called(&["cases"]) && FILTER.is_called(&["filter", "ro"]) && !FILTER.is_called(&["export"]));
    }

    #[test]
    fn every_action_runs_a_command_that_exists() {
        let app = App::new(&egui::Context::default(), crate::settings::Home::passing());
        for action in ALL {
            let (name, arguments) = (action.runs)(&app);
            let command = crate::command::find(name).unwrap_or_else(|| panic!("{} runs {name}", action.title));
            egui_inspection_tools::check_arguments(&command.input, arguments.as_object().unwrap()).unwrap_or_else(|e| panic!("{}: {e}", action.title));
            if let Some(dialog) = arguments.get("dialog") {
                serde_json::from_value::<crate::app::Dialog>(dialog.clone()).unwrap_or_else(|e| panic!("{}: {e}", action.title));
            }
        }
    }
}
