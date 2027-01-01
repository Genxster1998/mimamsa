//! Every screen, as a person sees it and as AI reads it.
//!
//! `scripts/remote shots` also keeps a picture of each in `dist/shots/`.

use egui::vec2;
use egui_inspection::protocol::{Request, Response};
use mimamsa::app::Ai;
use mimamsa::command::Object;
use mimamsa::control::{Answer, Ask, headless::Headless};
use mimamsa::settings::{Home, Theme};
use serde_json::{Value, json};

#[path = "common/sweep.rs"]
mod sweep;

type Screen = (&'static str, fn(&mut Headless));

/// Add each new screen here.
const SCREENS: &[Screen] = &[
    ("start", |_| {}),
    ("start again", |h| {
        run(h, "open_example", json!({}));
        run(h, "create_project", json!({ "name": "Pilot study" }));
        run(h, "close_project", json!({}));
        run(h, "show_view", json!({ "view": "projects" }));
    }),
    ("no data", |h| run(h, "create_project", json!({ "name": "Pilot study" }))),
    ("variables", example),
    ("one variable", |h| {
        example(h);
        run(h, "select_variables", json!({ "variables": ["SAT1"] }));
    }),
    ("one metric variable", |h| {
        example(h);
        run(h, "combine_variables", json!({ "variables": ["QUAL1", "QUAL2", "QUAL3", "PRICE1", "PRICE2", "PRICE3"], "how": "average", "name": "MOOD" }));
        run(h, "select_variables", json!({ "variables": ["MOOD"] }));
    }),
    ("several variables", |h| {
        example(h);
        run(h, "select_variables", json!({ "variables": ["SAT1", "SAT2", "SAT3"] }));
    }),
    ("statistics of a group", |h| {
        example(h);
        let group = first_group(h);
        run(h, "describe_data", json!({ "group": group, "show": true }));
    }),
    ("answers", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "answers" }));
    }),
    ("answers in words", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "answers" }));
        run(h, "show_labels", json!({ "on": true }));
        run(h, "filter_data", json!({ "conditions": [{ "variable": "SAT1", "test": "at_least", "values": [5] }, { "variable": "QUAL1", "test": "is", "values": [6, 7] }] }));
        run(h, "sort_data", json!({ "by": [{ "variable": "SAT1", "descending": true }, { "variable": "QUAL1" }] }));
    }),
    ("no rows", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "answers" }));
        run(h, "filter_data", json!({ "conditions": [{ "variable": "SAT1", "test": "more_than", "values": [99] }] }));
    }),
    ("correlations", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "correlations" }));
    }),
    ("covariances", |h| {
        example(h);
        run(h, "correlations", json!({ "variables": ["SAT1", "SAT2", "LOY1", "LOY2"], "covariances": true, "missing": "casewise", "show": true }));
        run(h, "open_data", json!({ "page": "correlations" }));
    }),
    ("groups", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "groups" }));
    }),
    ("no groups", |h| {
        example(h);
        let groups = groups(h);
        run(h, "delete_groups", json!({ "groups": groups }));
        run(h, "open_data", json!({ "page": "groups" }));
    }),
    ("matrix", |h| {
        example(h);
        let file = beside(h, "matrix.csv", "cor,QUAL,PRICE,LOY,#mean,#stddev,#cases\nQUAL,1,,,3,1,250\nPRICE,0.42,1,,5,2,250\nLOY,-0.31,0.08,1,4,1.5,250\n");
        run(h, "import_data", json!({ "path": file }));
    }),
    ("several data", |h| {
        example(h);
        let group = first_group(h);
        run(h, "save_rows_as_data", json!({ "group": group }));
        run(h, "open_data", json!({ "page": "answers" }));
    }),
    ("folded", |h| {
        example(h);
        run(h, "show_sidebars", json!({ "left": false, "right": false }));
    }),
    ("no models", |h| {
        example(h);
        run(h, "delete_model", json!({ "model": "Loyalty" }));
        run(h, "show_view", json!({ "view": "models" }));
    }),
    ("model", model),
    ("model in full", |h| {
        model(h);
        run(h, "change_model", json!({ "kind": "cb_sem" }));
        run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }, { "from": "TRUST", "to": "SAT", "moderators": ["TRUST"] }] }));
        run(h, "add_covariances", json!({ "covariances": [{ "a": "PRICE", "b": "QUAL" }] }));
        run(h, "change_constructs", json!({ "changes": [{ "constructs": ["PRICE"], "measurement": "formative" }, { "constructs": ["TRUST"], "show_indicators": false }] }));
        run(h, "write_note", json!({ "text": "Switching costs weaken the effect of satisfaction. Compare this with the study from 2019." }));
        run(h, "zoom_model", json!({}));
    }),
    ("empty model", |h| {
        example(h);
        run(h, "create_model", json!({ "name": "Pilot" }));
    }),
    ("model without data", |h| {
        run(h, "create_project", json!({ "name": "Pilot study" }));
        run(h, "create_model", json!({ "kind": "cb_sem" }));
    }),
    ("model to fix", |h| {
        model(h);
        run(h, "delete_variables", json!({ "variables": ["SAT2", "LOY4"] }));
        run(h, "add_constructs", json!({ "constructs": [{ "name": "Word of mouth" }] }));
        run(h, "select_in_model", json!({ "parts": {} }));
        run(h, "zoom_model", json!({}));
    }),
    ("one construct", |h| picked(h, json!({ "constructs": ["SAT"] }))),
    ("one indicator", |h| picked(h, json!({ "indicators": [{ "construct": "SAT", "indicator": "SAT2" }] }))),
    ("one path", |h| {
        model(h);
        run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
        run(h, "place_in_model", json!({ "paths": [{ "from": "PRICE", "to": "SAT", "bends": [{ "x": 330, "y": -230 }] }] }));
        run(h, "select_in_model", json!({ "parts": { "paths": [{ "from": "PRICE", "to": "SAT" }] } }));
    }),
    ("one moderator", |h| {
        let on = json!({ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] });
        model(h);
        run(h, "add_moderators", json!({ "moderations": [on] }));
        run(h, "select_in_model", json!({ "parts": { "moderations": [on] } }));
    }),
    ("one note", |h| {
        model(h);
        run(h, "write_note", json!({ "text": "To discuss" }));
    }),
    ("several constructs", |h| picked(h, json!({ "constructs": ["QUAL", "PRICE", "TRUST"] }))),
    ("typing a name", |h| {
        model(h);
        press_twice(h, "Construct SAT");
    }),
    ("menu of a path", |h| {
        model(h);
        press_with(h, "Path from SAT to LOY", egui::PointerButton::Secondary, 1);
    }),
    ("covariance-based model", |h| {
        theory(h);
        constrained(h);
        run(h, "select_in_model", json!({ "parts": {} }));
    }),
    ("one constrained path", |h| {
        theory(h);
        constrained(h);
        run(h, "select_in_model", json!({ "parts": { "paths": [{ "from": "QUAL", "to": "SAT" }] } }));
    }),
    ("one indicator with its error", |h| {
        theory(h);
        constrained(h);
        run(h, "select_in_model", json!({ "parts": { "indicators": [{ "construct": "SAT", "indicator": "SAT1" }] } }));
    }),
    ("one covariance of errors", |h| {
        theory(h);
        constrained(h);
        run(h, "select_in_model", json!({ "parts": { "error_covariances": [{ "a": "SAT1", "b": "LOY1" }] } }));
    }),
    ("several indicators", |h| {
        theory(h);
        run(h, "select_in_model", json!({ "parts": { "indicators": [{ "construct": "SAT", "indicator": "SAT1" }, { "construct": "SAT", "indicator": "SAT2" }] } }));
    }),
    ("new model", |h| dialog(h, "new_model")),
    ("rename model", |h| of_model(h, "rename_model")),
    ("export model", |h| of_model(h, "export_model")),
    ("no results", |h| {
        model(h);
        run(h, "show_view", json!({ "view": "results" }));
    }),
    ("results", calculated),
    ("results of bootstrapping", |h| {
        bootstrapped(h);
        run(h, "choose_numbers", json!({ "paths": "P values" }));
    }),
    ("table of results", |h| section(h, "Reliability and validity", None)),
    ("matrix of results", |h| section(h, "Discriminant validity", None)),
    ("long table of results", |h| section(h, "Outer loadings", None)),
    ("charts of results", |h| section(h, "Path coefficients", Some("Charts"))),
    ("more charts of results", |h| section(h, "Reliability and validity", Some("Charts"))),
    ("settings of results", |h| section(h, "Settings", None)),
    ("simple slopes", |h| {
        moderated(h);
        run(h, "estimate_pls", json!({}));
        run(h, "open_results", json!({ "section": "Simple slopes", "page": "Charts" }));
    }),
    ("simple slopes at two answers", |h| {
        example(h);
        run(h, "change_variables", json!({ "changes": [{ "variables": ["customer"], "labels": [{ "value": 1, "label": "New" }, { "value": 2, "label": "Returning" }] }] }));
        run(h, "open_model", json!({ "model": "Loyalty" }));
        run(h, "add_constructs", json!({ "constructs": [{ "name": "Customer", "indicators": ["customer"] }] }));
        run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["Customer"] }, { "from": "TRUST", "to": "SAT", "moderators": ["QUAL"] }] }));
        run(h, "estimate_pls", json!({}));
        run(h, "open_results", json!({ "section": "Simple slopes" }));
    }),
    ("lines at two answers", |h| {
        example(h);
        run(h, "open_model", json!({ "model": "Loyalty" }));
        run(h, "add_constructs", json!({ "constructs": [{ "name": "Customer", "indicators": ["customer"] }] }));
        run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["Customer"] }] }));
        run(h, "estimate_pls", json!({}));
        run(h, "open_results", json!({ "section": "Simple slopes", "page": "Charts" }));
    }),
    ("tests of results", |h| {
        bootstrapped(h);
        run(h, "open_results", json!({ "section": "Path coefficients" }));
    }),
    ("charts of bootstrapping", |h| {
        bootstrapped(h);
        run(h, "open_results", json!({ "section": "Path coefficients", "page": "Charts" }));
    }),
    ("results of a model that changed", |h| {
        calculated(h);
        run(h, "delete_from_model", json!({ "model": "Loyalty", "parts": { "paths": [{ "from": "TRUST", "to": "LOY" }] } }));
        run(h, "open_results", json!({ "results": "Loyalty, PLS-SEM", "section": "R-square" }));
    }),
    ("results of cb-sem", |h| {
        theory(h);
        run(h, "estimate_cbsem", json!({}));
    }),
    ("results of a cfa", |h| {
        theory(h);
        run(h, "estimate_cbsem", json!({ "measurement_only": true }));
    }),
    ("model fit", |h| {
        theory(h);
        run(h, "estimate_cbsem", json!({}));
        run(h, "open_results", json!({ "section": "Model fit" }));
    }),
    ("modification indices", |h| {
        theory(h);
        run(h, "estimate_cbsem", json!({}));
        run(h, "open_results", json!({ "section": "Modification indices", "page": "Charts" }));
    }),
    ("residuals", |h| {
        theory(h);
        run(h, "estimate_cbsem", json!({}));
        run(h, "open_results", json!({ "section": "Residuals", "page": "In standard errors" }));
    }),
    ("numbers of a covariance-based model", |h| {
        theory(h);
        constrained(h);
        run(h, "estimate_cbsem", json!({}));
        run(h, "open_results", json!({ "section": "Numbers of the model" }));
    }),
    ("results of cb-sem bootstrapping", |h| {
        theory(h);
        run(h, "bootstrap_cbsem", json!({ "samples": 1000, "seed": 1, "complete": true }));
        run(h, "open_results", json!({ "section": "Path coefficients" }));
    }),
    ("calculate cb-sem", |h| {
        theory(h);
        run(h, "open_dialog", json!({ "dialog": "estimate_cbsem" }));
    }),
    ("calculate cb-sem bootstrapping", |h| {
        theory(h);
        run(h, "open_dialog", json!({ "dialog": "bootstrap_cbsem" }));
    }),
    ("calculate a moderated cb-sem", |h| {
        theory(h);
        run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
        run(h, "open_dialog", json!({ "dialog": "estimate_cbsem" }));
    }),
    ("results of a moderated cb-sem", |h| {
        theory(h);
        run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
        run(h, "estimate_cbsem", json!({ "estimator": "mlr" }));
    }),
    ("model fit of another estimator", |h| {
        theory(h);
        run(h, "estimate_cbsem", json!({ "estimator": "mlmv" }));
        run(h, "open_results", json!({ "section": "Model fit" }));
    }),
    ("steps of invariance", |h| {
        invariant(h);
        run(h, "open_results", json!({ "section": "Measurement invariance" }));
    }),
    ("what differs between groups", |h| {
        invariant(h);
        run(h, "open_results", json!({ "section": "What differs" }));
    }),
    ("cb-sem in two groups", |h| {
        theory(h);
        let two = two_groups_of(h, "Theory");
        run(h, "compare_cbsem_groups", json!({ "groups": two, "level": "weak" }));
    }),
    ("paths in two groups", |h| {
        theory(h);
        let two = two_groups_of(h, "Theory");
        run(h, "compare_cbsem_groups", json!({ "groups": two, "level": "weak" }));
        run(h, "open_results", json!({ "section": "Path coefficients" }));
    }),
    ("fit of two models", |h| {
        two_theories(h);
        run(h, "compare_cbsem_models", json!({ "model": "Theory", "with": "Simpler" }));
        run(h, "open_results", json!({ "section": "Which model fits better" }));
    }),
    ("test invariance", |h| {
        theory(h);
        two_groups_of(h, "Theory");
        run(h, "open_dialog", json!({ "dialog": "test_invariance" }));
    }),
    ("compare groups with cb-sem", |h| {
        theory(h);
        two_groups_of(h, "Theory");
        run(h, "open_dialog", json!({ "dialog": "compare_cbsem_groups" }));
    }),
    ("compare models with cb-sem", |h| {
        two_theories(h);
        run(h, "open_dialog", json!({ "dialog": "compare_cbsem_models" }));
        press(h, "More settings");
    }),
    ("calculate", |h| of_model(h, "estimate_pls")),
    ("calculate bootstrapping", |h| of_model(h, "bootstrap_pls")),
    ("calculate a model to fix", |h| {
        model(h);
        run(h, "add_constructs", json!({ "constructs": [{ "name": "Word of mouth" }] }));
        run(h, "open_dialog", json!({ "dialog": "estimate_pls" }));
    }),
    ("more calculations", |h| {
        model(h);
        press(h, "More calculations");
    }),
    ("predictions", |h| {
        model(h);
        run(h, "predict_pls", json!({ "repeats": 2, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Indicator predictions" }));
    }),
    ("charts of predictions", |h| {
        model(h);
        run(h, "predict_pls", json!({ "repeats": 2, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Indicator predictions", "page": "Charts" }));
    }),
    ("predictive ability", |h| {
        model(h);
        run(h, "predict_pls", json!({ "repeats": 2, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Predictive ability test (CVPAT)" }));
    }),
    ("two models", |h| {
        two_models(h);
        run(h, "compare_models", json!({ "model": "Loyalty", "with": "Simpler", "repeats": 2, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Model selection" }));
    }),
    ("invariance", |h| {
        permuted(h);
        run(h, "open_results", json!({ "section": "Measurement invariance (MICOM)" }));
    }),
    ("differences between groups", |h| {
        permuted(h);
        run(h, "open_results", json!({ "section": "Path coefficients", "page": "Charts" }));
    }),
    ("multigroup analysis", |h| {
        model(h);
        let two = two_groups(h);
        run(h, "compare_groups", json!({ "groups": two, "samples": 500, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Path coefficients" }));
    }),
    ("importance-performance map", |h| {
        model(h);
        run(h, "map_importance", json!({ "target": "LOY" }));
        run(h, "open_results", json!({ "section": "Importance-performance map", "page": "Charts" }));
    }),
    ("number of segments", |h| {
        fimix(h);
        run(h, "open_results", json!({ "section": "Number of segments" }));
    }),
    ("charts of segments", |h| {
        fimix(h);
        run(h, "open_results", json!({ "section": "Number of segments", "page": "Charts" }));
    }),
    ("segments", |h| {
        fimix(h);
        run(h, "open_results", json!({ "section": "2 segments" }));
    }),
    ("add segments", |h| {
        fimix(h);
        run(h, "open_results", json!({ "section": "2 segments" }));
        run(h, "open_dialog", json!({ "dialog": "add_segments" }));
    }),
    ("segments of pls-pos", |h| {
        model(h);
        run(h, "pos_segments", json!({ "segments": 2, "starts": 1, "depth": 5, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Path coefficients" }));
    }),
    ("tetrads", |h| {
        model(h);
        run(h, "test_tetrads", json!({ "samples": 500, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Tetrads of QUAL" }));
    }),
    ("principal components", |h| {
        model(h);
        run(h, "find_components", json!({}));
        run(h, "open_results", json!({ "section": "Components", "page": "Charts" }));
    }),
    ("blindfolding results", |h| {
        model(h);
        run(h, "blindfold_pls", json!({}));
        run(h, "open_results", json!({ "section": "Cross-validated redundancy" }));
    }),
    ("fit of gsca", |h| {
        model(h);
        run(h, "estimate_pls", json!({ "scheme": "gsca" }));
        run(h, "open_results", json!({ "section": "Model fit" }));
    }),
    ("calculate with gsca", |h| {
        of_model(h, "estimate_pls");
        press(h, "Method: GSCA");
    }),
    ("calculate with starting weights", |h| {
        of_model(h, "estimate_pls");
        press(h, "Starting weights: My own");
    }),
    ("index of moderated mediation", |h| {
        moderated(h);
        run(h, "bootstrap_pls", json!({ "samples": 200, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Index of moderated mediation" }));
    }),
    ("conditional indirect effects", |h| {
        moderated(h);
        run(h, "bootstrap_pls", json!({ "samples": 200, "seed": 1 }));
        run(h, "open_results", json!({ "section": "Conditional indirect effects" }));
    }),
    ("paths with regressions", |h| {
        paths_analyzed(h);
        run(h, "open_results", json!({ "section": "Coefficients" }));
    }),
    ("moderated paths", |h| {
        paths_analyzed(h);
        run(h, "open_results", json!({ "section": "Moderated paths", "page": "Charts" }));
    }),
    ("regions of significance", |h| {
        paths_analyzed(h);
        run(h, "open_results", json!({ "section": "Regions of significance", "page": "Charts" }));
    }),
    ("moderated mediation", |h| {
        paths_analyzed(h);
        run(h, "open_results", json!({ "section": "Conditional indirect effects" }));
    }),
    ("picture of paths", |h| {
        paths_analyzed(h);
        run(h, "open_results", json!({ "section": "Model" }));
    }),
    ("sample size", |h| section(h, "Sample size", None)),
    ("endogeneity", |h| {
        copula(h);
        run(h, "estimate_pls", json!({}));
        run(h, "open_results", json!({ "section": "Endogeneity" }));
    }),
    ("model with a copula", |h| {
        copula(h);
        run(h, "select_in_model", json!({ "parts": { "paths": [{ "from": "SAT", "to": "LOY" }] } }));
    }),
    ("higher-order construct", |h| {
        higher(h);
        run(h, "select_in_model", json!({ "parts": { "constructs": ["VALUE"] } }));
    }),
    ("second stage", |h| {
        higher(h);
        run(h, "make_two_stages", json!({}));
    }),
    ("add higher order", |h| {
        picked(h, json!({ "constructs": ["QUAL", "PRICE"] }));
        run(h, "open_dialog", json!({ "dialog": "add_higher_order" }));
    }),
    ("make two stages", |h| {
        higher(h);
        run(h, "open_dialog", json!({ "dialog": "make_two_stages" }));
    }),
    ("predict", |h| of_model(h, "predict_pls")),
    ("predict with more settings", |h| {
        of_model(h, "predict_pls");
        press(h, "More settings");
    }),
    ("compare models", |h| {
        two_models(h);
        run(h, "open_dialog", json!({ "dialog": "compare_models" }));
    }),
    ("compare models without another", |h| of_model(h, "compare_models")),
    ("permute groups", |h| of_model(h, "permute_groups")),
    ("compare groups", |h| of_model(h, "compare_groups")),
    ("compare groups without any", |h| {
        example(h);
        let groups = groups(h);
        run(h, "delete_groups", json!({ "groups": groups }));
        run(h, "open_model", json!({ "model": "Loyalty" }));
        run(h, "open_dialog", json!({ "dialog": "compare_groups" }));
    }),
    ("map importance", |h| {
        of_model(h, "map_importance");
        press(h, "Possible answers: The same for all");
        press(h, "More settings");
    }),
    ("look for segments", |h| {
        of_model(h, "fimix_segments");
        press(h, "More settings");
    }),
    ("form segments", |h| {
        of_model(h, "pos_segments");
        press(h, "More settings");
    }),
    ("test tetrads", |h| of_model(h, "test_tetrads")),
    ("find components", |h| of_model(h, "find_components")),
    ("blindfold", |h| of_model(h, "blindfold_pls")),
    ("analyze paths", |h| {
        model(h);
        run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
        run(h, "open_dialog", json!({ "dialog": "analyze_paths" }));
        press(h, "More settings");
    }),
    ("regress", |h| {
        example(h);
        run(h, "select_variables", json!({ "variables": ["SAT1", "TRUST1"] }));
        run(h, "open_dialog", json!({ "dialog": "regress" }));
    }),
    ("regress again", |h| {
        regression(h);
        run(h, "open_dialog", json!({ "dialog": "regress" }));
        press(h, "More settings");
    }),
    ("endogeneity of a regression", |h| {
        example(h);
        run(h, "regress", json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1", "QUAL1"], "copulas": ["SAT1", "TRUST1"] }));
        run(h, "open_results", json!({ "section": "Endogeneity" }));
    }),
    ("calculate several groups", |h| {
        several(h);
        run(h, "open_dialog", json!({ "dialog": "estimate_pls" }));
    }),
    ("groups side by side", |h| {
        several(h);
        run(h, "open_results", json!({ "section": "Path coefficients" }));
    }),
    ("bars of groups", |h| {
        several(h);
        run(h, "open_results", json!({ "section": "Path coefficients", "page": "Charts" }));
    }),
    ("model of one of several groups", |h| {
        several(h);
        let one = groups(h).into_iter().rfind(|g| g.starts_with("customer"));
        run(h, "open_results", json!({ "results": "Loyalty by customer", "group": one, "section": "Model" }));
    }),
    ("regression of several groups", |h| {
        example(h);
        let two = two_groups(h);
        run(h, "regress", json!({ "data": "Simulated survey", "dependent": "LOY1", "independent": ["SAT1", "TRUST1", "QUAL1"], "groups": two }));
        run(h, "open_results", json!({ "section": "Coefficients" }));
    }),
    ("make a model of a regression", |h| {
        regression(h);
        run(h, "open_dialog", json!({ "dialog": "make_model_of_regression" }));
    }),
    ("model of a regression", |h| {
        regression(h);
        run(h, "make_model_of_regression", json!({}));
    }),
    ("choose what is explained", |h| {
        example(h);
        run(h, "open_dialog", json!({ "dialog": "regress" }));
        press(h, "Dependent variable");
    }),
    ("bootstrap a regression", |h| {
        regression(h);
        run(h, "open_dialog", json!({ "dialog": "bootstrap_regression" }));
    }),
    ("regress logistic", |h| {
        logistic(h);
        run(h, "open_dialog", json!({ "dialog": "regress_logistic" }));
    }),
    ("find necessary conditions", |h| {
        example(h);
        run(h, "open_dialog", json!({ "dialog": "find_necessary_conditions" }));
        press(h, "More settings");
    }),
    ("regression", regression),
    ("regression model", |h| {
        regression(h);
        run(h, "open_results", json!({ "section": "Model" }));
    }),
    ("coefficients with intervals", |h| {
        regression(h);
        run(h, "open_results", json!({ "section": "Coefficients", "page": "Charts" }));
    }),
    ("residuals", |h| {
        regression(h);
        run(h, "open_results", json!({ "section": "Residuals", "page": "Charts" }));
    }),
    ("roc curve", |h| {
        logistic(h);
        run(h, "open_results", json!({ "section": "ROC curve", "page": "Charts" }));
    }),
    ("predicted outcomes", |h| {
        logistic(h);
        run(h, "open_results", json!({ "section": "Predictions", "page": "Charts" }));
    }),
    ("necessary conditions", necessary),
    ("ceiling lines", |h| {
        necessary(h);
        run(h, "open_results", json!({ "section": "Ceiling lines", "page": "Charts" }));
    }),
    ("bottlenecks", |h| {
        necessary(h);
        run(h, "open_results", json!({ "section": "Bottlenecks" }));
    }),
    ("sensitivity of necessary conditions", |h| {
        necessary(h);
        run(h, "open_results", json!({ "section": "Sensitivity", "page": "Charts" }));
    }),
    ("analyze data", |h| {
        example(h);
        press(h, "Analyze data");
    }),
    ("summarize variables", |h| {
        of_some(h, "summarize_variables");
        press(h, "More settings");
    }),
    ("descriptive statistics", described),
    ("distributions", |h| {
        described(h);
        run(h, "open_results", json!({ "section": "Distributions", "page": "Charts" }));
    }),
    ("described groups", |h| {
        example(h);
        run(h, "summarize_variables", json!({ "variables": ["age", "QUAL1"], "by": "region" }));
        run(h, "open_results", json!({ "section": "Descriptive statistics", "page": "Charts" }));
    }),
    ("normal distribution", |h| {
        described(h);
        run(h, "open_results", json!({ "section": "Normal distribution", "page": "Charts" }));
    }),
    ("tabulate values", |h| {
        of_some(h, "tabulate_values");
    }),
    ("frequencies", |h| {
        example(h);
        run(h, "tabulate_values", json!({ "variables": ["region", "QUAL1"] }));
    }),
    ("frequencies as bars", |h| {
        example(h);
        run(h, "tabulate_values", json!({ "variables": ["region", "QUAL1"] }));
        run(h, "open_results", json!({ "section": "QUAL1", "page": "Charts" }));
    }),
    ("cross tabulate", |h| {
        dialog(h, "cross_tabulate");
    }),
    ("crosstab", crossed),
    ("crosstab percentages", |h| {
        crossed(h);
        run(h, "open_results", json!({ "section": "Percentages", "page": "Charts" }));
    }),
    ("crosstab cells", |h| {
        crossed(h);
        run(h, "open_results", json!({ "section": "Cells" }));
    }),
    ("correlate with tests", |h| {
        of_some(h, "test_correlations");
        press(h, "More settings");
    }),
    ("tests of correlations", |h| {
        example(h);
        run(h, "test_correlations", json!({ "variables": ["QUAL1", "SAT1", "LOY1", "age"] }));
        run(h, "open_results", json!({ "section": "Tests" }));
    }),
    ("intervals of correlations", |h| {
        example(h);
        run(h, "test_correlations", json!({ "variables": ["QUAL1", "SAT1", "LOY1", "age"] }));
        run(h, "open_results", json!({ "section": "Tests", "page": "Charts" }));
    }),
    ("compare means", |h| {
        of_some(h, "compare_means");
    }),
    ("compare pairs", |h| {
        example(h);
        run(h, "compare_means", json!({ "against": "pairs", "variables": ["QUAL1", "QUAL2"] }));
        run(h, "open_dialog", json!({ "dialog": "compare_means" }));
    }),
    ("compare with a value", |h| {
        example(h);
        run(h, "compare_means", json!({ "against": "value", "variables": ["QUAL1", "QUAL2"], "value": 4 }));
        run(h, "open_dialog", json!({ "dialog": "compare_means" }));
        press(h, "More settings");
    }),
    ("t-tests", two_means),
    ("means of two groups", |h| {
        two_means(h);
        run(h, "open_results", json!({ "section": "Means", "page": "Charts" }));
    }),
    ("effect sizes", |h| {
        two_means(h);
        run(h, "open_results", json!({ "section": "Effect sizes" }));
    }),
    ("analyze variance", |h| {
        dialog(h, "analyze_variance");
        press(h, "More settings");
    }),
    ("analysis of variance", variance),
    ("means of groups", |h| {
        variance(h);
        run(h, "open_results", json!({ "section": "Means", "page": "Charts" }));
    }),
    ("comparisons of groups", |h| {
        variance(h);
        run(h, "open_results", json!({ "section": "Comparisons" }));
    }),
    ("intervals of comparisons", |h| {
        variance(h);
        run(h, "open_results", json!({ "section": "Comparisons", "page": "Charts" }));
    }),
    ("compare measures", |h| {
        dialog(h, "compare_measures");
    }),
    ("repeated measures", |h| {
        measured(h);
    }),
    ("means of measures", |h| {
        measured(h);
        run(h, "open_results", json!({ "section": "Means", "page": "Charts" }));
    }),
    ("find factors", |h| {
        of_some(h, "find_factors");
    }),
    ("find this many factors", |h| {
        factors(h);
        run(h, "open_dialog", json!({ "dialog": "find_factors" }));
    }),
    ("factors", factors),
    ("loadings of factors", |h| {
        factors(h);
        run(h, "open_results", json!({ "section": "Loadings", "page": "Charts" }));
    }),
    ("number of factors", |h| {
        factors(h);
        run(h, "open_results", json!({ "section": "Number of factors", "page": "Charts" }));
    }),
    ("check reliability", |h| {
        of_some(h, "check_reliability");
    }),
    ("reliability", |h| {
        example(h);
        run(h, "check_reliability", json!({ "variables": ["LOY1", "LOY2", "LOY3", "LOY4"] }));
        run(h, "open_results", json!({ "section": "Variables" }));
    }),
    ("regress a panel", |h| {
        panel(h);
        run(h, "open_dialog", json!({ "dialog": "regress_panel" }));
        press(h, "More settings");
    }),
    ("panel regression", panel),
    ("all panel models", |h| {
        panel(h);
        run(h, "open_results", json!({ "section": "All models" }));
    }),
    ("which panel model", |h| {
        panel(h);
        run(h, "open_results", json!({ "section": "Which model" }));
    }),
    ("the panel", |h| {
        panel(h);
        run(h, "open_results", json!({ "section": "The panel", "page": "Charts" }));
    }),
    ("an arranged table", |h| {
        arranged(h);
    }),
    ("arrange a table", |h| {
        arranged(h);
        run(h, "open_dialog", json!({ "dialog": "arrange_table" }));
    }),
    ("an arranged table without rows", |h| {
        arranged(h);
        run(h, "arrange_table", json!({ "containing": "nobody" }));
    }),
    ("compare results", |h| {
        compared(h);
        run(h, "open_dialog", json!({ "dialog": "compare_results" }));
    }),
    ("results side by side", |h| {
        compared(h);
        run(h, "open_results", json!({ "section": "Path coefficients" }));
    }),
    ("bars of results side by side", |h| {
        compared(h);
        run(h, "open_results", json!({ "section": "Path coefficients", "page": "Charts" }));
    }),
    ("export arranged results", |h| {
        arranged(h);
        run(h, "open_dialog", json!({ "dialog": "export_results" }));
    }),
    ("rename results", |h| {
        calculated(h);
        run(h, "open_dialog", json!({ "dialog": "rename_results" }));
    }),
    ("export results", |h| {
        calculated(h);
        run(h, "open_dialog", json!({ "dialog": "export_results" }));
    }),
    ("search", |h| {
        example(h);
        let k = |pressed| egui::Event::Key { key: egui::Key::K, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::COMMAND };
        h.person(vec![k(true), k(false), egui::Event::Text("sat".into())]);
    }),
    ("settings", |h| run(h, "open_dialog", json!({ "dialog": "settings" }))),
    ("about", |h| run(h, "open_dialog", json!({ "dialog": "about" }))),
    ("new project", |h| run(h, "open_dialog", json!({ "dialog": "new_project" }))),
    ("rename project", |h| dialog(h, "rename_project")),
    ("delete project", |h| dialog(h, "delete_project")),
    ("import", |h| run(h, "open_dialog", json!({ "dialog": "import_data" }))),
    ("import a file", |h| {
        let file = beside(h, "pilot.csv", "id;age;city;Q1;Q2\n1;34,5;Pune;4;5\n2;28;Goa;-99;3\n3;41;Delhi;2;n/a\n");
        import(h, &file);
    }),
    ("import a wrong file", |h| {
        let file = beside(h, "pilot.sav", "This is no SPSS file.");
        import(h, &file);
    }),
    ("export", |h| dialog(h, "export_data")),
    ("rename data", |h| dialog(h, "rename_data")),
    ("filter rows", |h| {
        example(h);
        run(h, "filter_data", json!({ "conditions": [{ "variable": "SAT1", "test": "between", "values": [3, 5] }, { "variable": "QUAL1", "test": "is", "values": [6, 7] }] }));
        run(h, "open_dialog", json!({ "dialog": "filter_rows" }));
    }),
    ("sort rows", |h| {
        example(h);
        run(h, "sort_data", json!({ "by": [{ "variable": "SAT1", "descending": true }, { "variable": "QUAL1" }] }));
        run(h, "open_dialog", json!({ "dialog": "sort_rows" }));
    }),
    ("save rows", |h| dialog(h, "save_rows")),
    ("add group", |h| dialog(h, "add_group")),
    ("change group", |h| {
        example(h);
        run(h, "open_data", json!({ "page": "groups" }));
        let group = first_group(h);
        press(h, &group);
        run(h, "open_dialog", json!({ "dialog": "change_group" }));
    }),
    ("make groups", |h| dialog(h, "make_groups")),
    ("reverse variables", |h| of_some(h, "reverse_variables")),
    ("recode variables", |h| of_some(h, "recode_variables")),
    ("combine variables", |h| of_some(h, "combine_variables")),
    ("combine with a fixed number", |h| {
        of_some(h, "combine_variables");
        press(h, "Combine as: Product");
    }),
    ("make dummies", |h| dialog(h, "make_dummies")),
    ("several dialogs", |h| {
        of_some(h, "combine_variables");
        run(h, "open_dialog", json!({ "dialog": "sort_rows" }));
        run(h, "open_dialog", json!({ "dialog": "settings" }));
    }),
    ("problem", |h| {
        h.app.report("The settings couldn't be saved in /Users/someone/Library/Application Support/Mimamsa/settings.json: No space left on device (os error 28)".into());
        h.settle();
    }),
    ("ai connected", |h| {
        h.app.set_ai(Ai { connected: 1, pressing: false });
        h.settle();
    }),
];

fn example(h: &mut Headless) {
    run(h, "open_example", json!({}));
}

/// A dialog, over the example.
fn dialog(h: &mut Headless, name: &str) {
    example(h);
    run(h, "open_dialog", json!({ "dialog": name }));
}

/// A dialog that is about some variables.
fn of_some(h: &mut Headless, name: &str) {
    example(h);
    run(h, "select_variables", json!({ "variables": ["SAT1", "SAT2", "SAT3"] }));
    run(h, "open_dialog", json!({ "dialog": name }));
}

/// The example's model.
fn model(h: &mut Headless) {
    example(h);
    run(h, "open_model", json!({ "model": "Loyalty" }));
}

/// A covariance-based copy of it with reflective constructs only.
fn theory(h: &mut Headless) {
    model(h);
    run(h, "copy_model", json!({ "name": "Theory", "kind": "cb_sem" }));
    run(h, "change_constructs", json!({ "changes": [{ "constructs": ["QUAL", "PRICE", "TRUST", "SAT", "LOY", "SWITCH"], "measurement": "reflective" }] }));
    run(h, "zoom_model", json!({}));
}

/// Lays down something of each kind.
fn constrained(h: &mut Headless) {
    run(h, "add_covariances", json!({ "covariances": [{ "a": "QUAL", "b": "PRICE" }], "error_covariances": [{ "a": "SAT1", "b": "LOY1" }] }));
    let path = |from: &str, to: &str| json!({ "kind": "path", "from": from, "to": to });
    let all = json!([
        { "of": path("QUAL", "SAT"), "label": "a" },
        { "of": path("PRICE", "SAT"), "label": "a" },
        { "of": { "kind": "loading", "construct": "SAT", "indicator": "SAT1" } , "start": 0.9 },
        { "of": { "kind": "variance", "construct": "SAT" }, "fixed": 1 },
        { "of": { "kind": "error_variance", "indicator": "SAT1" }, "start": 0.5 },
        { "of": { "kind": "error_covariance", "a": "SAT1", "b": "LOY1" }, "fixed": 0.1 },
    ]);
    run(h, "constrain_model", json!({ "constraints": all }));
    run(h, "zoom_model", json!({}));
}

/// The same with something selected in it.
fn picked(h: &mut Headless, parts: Value) {
    model(h);
    run(h, "select_in_model", json!({ "parts": parts }));
}

fn of_model(h: &mut Headless, name: &str) {
    model(h);
    run(h, "open_dialog", json!({ "dialog": name }));
}

/// The example's model with a moderator, worked out with regressions.
fn paths_analyzed(h: &mut Headless) {
    model(h);
    run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
    run(h, "analyze_paths", json!({ "samples": 500, "seed": 1 }));
}

/// The results of the example's model.
fn calculated(h: &mut Headless) {
    model(h);
    run(h, "estimate_pls", json!({}));
}

fn section(h: &mut Headless, title: &str, page: Option<&str>) {
    calculated(h);
    run(h, "open_results", json!({ "section": title, "page": page }));
}

/// A regression on the example's data.
fn regression(h: &mut Headless) {
    example(h);
    run(h, "regress", json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1", "QUAL1"], "categories": ["region"] }));
}

fn logistic(h: &mut Headless) {
    example(h);
    run(h, "regress_logistic", json!({ "dependent": "customer", "independent": ["SAT1", "LOY1", "age"] }));
}

fn necessary(h: &mut Headless) {
    example(h);
    run(h, "find_necessary_conditions", json!({ "dependent": "LOY1", "independent": ["SAT1", "TRUST1"], "permutations": 200, "seed": 1 }));
}

fn described(h: &mut Headless) {
    example(h);
    run(h, "summarize_variables", json!({ "variables": ["age", "QUAL1", "LOY1"] }));
}

fn crossed(h: &mut Headless) {
    example(h);
    run(h, "cross_tabulate", json!({ "rows": "region", "columns": "customer" }));
}

fn two_means(h: &mut Headless) {
    example(h);
    run(h, "compare_means", json!({ "variables": ["SAT1", "TRUST1", "LOY1"], "by": "customer" }));
}

fn variance(h: &mut Headless) {
    example(h);
    run(h, "analyze_variance", json!({ "dependent": "LOY1", "factors": ["region", "customer"], "covariates": ["QUAL1"] }));
}

fn measured(h: &mut Headless) {
    example(h);
    run(h, "compare_measures", json!({ "variables": ["QUAL1", "QUAL2", "QUAL3", "QUAL4"], "by": "customer" }));
}

/// More questions than belong together, with a number of factors that was chosen.
fn factors(h: &mut Headless) {
    example(h);
    let some = ["QUAL1", "QUAL2", "QUAL3", "QUAL4", "TRUST1", "TRUST2", "TRUST3", "LOY1", "LOY2", "LOY3", "LOY4"];
    run(h, "find_factors", json!({ "variables": some, "keep": "fixed", "number": 3 }));
}

/// Made-up companies over some years.
fn panel(h: &mut Headless) {
    run(h, "import_data", json!({ "path": concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/simulated-panel.csv"), "name": "Companies" }));
    run(h, "regress_panel", json!({ "unit": "company", "time": "year", "dependent": "sales", "independent": ["advertising", "price", "staff"], "categories": ["industry"] }));
}

fn moderated(h: &mut Headless) {
    model(h);
    run(h, "add_moderators", json!({ "moderations": [{ "from": "SAT", "to": "LOY", "moderators": ["SWITCH"] }] }));
}

/// The example's model, and one with a path less.
fn two_models(h: &mut Headless) {
    model(h);
    run(h, "copy_model", json!({ "name": "Simpler" }));
    run(h, "delete_from_model", json!({ "parts": { "paths": [{ "from": "TRUST", "to": "LOY" }] } }));
}

/// The covariance-based model, and one with a path less.
fn two_theories(h: &mut Headless) {
    theory(h);
    run(h, "copy_model", json!({ "name": "Simpler" }));
    run(h, "delete_from_model", json!({ "parts": { "paths": [{ "from": "TRUST", "to": "LOY" }] } }));
}

fn invariant(h: &mut Headless) {
    theory(h);
    let two = two_groups_of(h, "Theory");
    run(h, "test_invariance", json!({ "groups": two, "measurement_only": true }));
}

fn two_groups(h: &mut Headless) -> Vec<String> {
    two_groups_of(h, "Loyalty")
}

/// Outer loadings as someone wants to see them.
fn arranged(h: &mut Headless) {
    model(h);
    run(h, "bootstrap_pls", json!({ "samples": 200, "seed": 1 }));
    let how = json!({
        "section": "Outer loadings",
        "sort_by": [{ "column": "T statistics (|O/STDEV|)", "descending": true }],
        "containing": "LOY",
        "limits": [{ "column": "P values", "test": "good" }],
        "hidden_columns": ["Sample mean (M)"],
    });
    run(h, "arrange_table", how);
}

/// The example's model with and without one of its constructs.
fn compared(h: &mut Headless) {
    model(h);
    run(h, "estimate_pls", json!({}));
    run(h, "copy_model", json!({ "model": "Loyalty", "name": "Without price" }));
    run(h, "delete_from_model", json!({ "parts": { "constructs": ["PRICE"] } }));
    run(h, "estimate_pls", json!({}));
    run(h, "compare_results", json!({ "results": ["Loyalty, PLS-SEM", "Without price, PLS-SEM"] }));
}

/// The example's model for two groups and for all rows, side by side.
fn several(h: &mut Headless) {
    model(h);
    let two = two_groups(h);
    run(h, "estimate_pls", json!({ "groups": two, "with_all": true, "name": "Loyalty by customer" }));
}

/// Two groups of which nobody is in both, with this model in front.
fn two_groups_of(h: &mut Headless, model: &str) -> Vec<String> {
    run(h, "make_groups", json!({ "data": "Simulated survey", "variables": ["customer"] }));
    run(h, "open_model", json!({ "model": model }));
    groups(h).into_iter().filter(|g| g.starts_with("customer")).collect()
}

fn permuted(h: &mut Headless) {
    model(h);
    let two = two_groups(h);
    run(h, "permute_groups", json!({ "groups": two, "samples": 500, "seed": 1 }));
}

fn fimix(h: &mut Headless) {
    model(h);
    run(h, "fimix_segments", json!({ "starts": 10, "seed": 1 }));
}

fn copula(h: &mut Headless) {
    model(h);
    run(h, "set_copulas", json!({ "paths": [{ "from": "SAT", "to": "LOY" }], "on": true }));
}

/// A construct that two others form.
fn higher(h: &mut Headless) {
    model(h);
    run(h, "add_higher_order", json!({ "name": "VALUE", "parts": ["QUAL", "PRICE"], "measurement": "formative" }));
    run(h, "delete_from_model", json!({ "parts": { "paths": [{ "from": "QUAL", "to": "SAT" }, { "from": "PRICE", "to": "SAT" }] } }));
    run(h, "add_paths", json!({ "paths": [{ "from": "VALUE", "to": "SAT" }] }));
    run(h, "arrange_model", json!({}));
}

fn bootstrapped(h: &mut Headless) {
    moderated(h);
    run(h, "bootstrap_pls", json!({ "samples": 1000, "seed": 1 }));
}

fn groups(h: &mut Headless) -> Vec<String> {
    let arguments = json!({ "data": "Simulated survey" }).as_object().cloned().unwrap();
    let answer = h.ask(Ask::Command { name: "list_groups".into(), arguments });
    let Answer::Done(found) = answer else { panic!("{answer:?}") };
    found["result"]["groups"].as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap().into()).collect()
}

fn first_group(h: &mut Headless) -> String {
    groups(h).remove(0)
}

/// A file next to the projects, for this app alone.
fn beside(h: &Headless, name: &str, text: &str) -> std::path::PathBuf {
    let folder = h.app.projects_folder().with_file_name("Files");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(name);
    std::fs::write(&file, text).unwrap();
    file
}

/// Chooses a file in the import window, as a person who types its path.
fn import(h: &mut Headless, file: &std::path::Path) {
    run(h, "open_dialog", json!({ "dialog": "import_data" }));
    press(h, "File");
    h.person(vec![egui::Event::Text(file.display().to_string())]);
    // The file is looked at in another thread.
    run(h, "app_status", json!({}));
}

/// Presses the first control of this name, as a person would.
fn press(h: &mut Headless, name: &str) {
    press_with(h, name, egui::PointerButton::Primary, 1);
}

fn press_twice(h: &mut Headless, name: &str) {
    press_with(h, name, egui::PointerButton::Primary, 2);
}

fn press_with(h: &mut Headless, name: &str, button: egui::PointerButton, times: usize) {
    let tree = tree(h);
    let named = |n: &egui::accesskit::Node| [n.label(), n.value(), n.placeholder()].contains(&Some(name)) && n.bounds().is_some();
    let node = tree.nodes.iter().map(|(_, n)| n).find(|n| named(n)).unwrap_or_else(|| panic!("nothing is called {name}"));
    let place = node.bounds().unwrap();
    let pos = egui::pos2(((place.x0 + place.x1) / 2.0) as f32, ((place.y0 + place.y1) / 2.0) as f32);
    let button = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE };
    let presses = (0..times).flat_map(|_| [button(true), button(false)]);
    h.person([egui::Event::PointerMoved(pos)].into_iter().chain(presses).chain([egui::Event::PointerGone]).collect());
}

fn run(h: &mut Headless, name: &str, arguments: Value) {
    let arguments: Object = arguments.as_object().cloned().unwrap();
    if let Answer::Failed(problem) = h.ask(Ask::Command { name: name.into(), arguments }) {
        panic!("{name}: {problem}");
    }
}

fn tree(h: &mut Headless) -> egui::accesskit::TreeUpdate {
    match h.ask(Ask::Screen(Request::GetTree)) {
        Answer::Screen(Response::Tree { accesskit: Some(tree), .. }) => tree,
        other => panic!("no tree: {other:?}"),
    }
}

#[test]
fn every_control_on_every_screen_has_a_name() {
    for (name, show) in SCREENS {
        let mut h = Headless::for_person(Home::passing());
        show(&mut h);
        let tree = tree(&mut h);
        assert_eq!(mimamsa_ui::names::unnamed(&tree), Vec::<String>::new(), "on `{name}`");
        let icon = |s: Option<&str>| s.is_some_and(|s| s.contains(mimamsa_ui::icons::is_picture));
        for (_, node) in &tree.nodes {
            assert!(!icon(node.label()) && !icon(node.value()), "on `{name}`: AI is shown a picture as text: {node:?}");
        }
    }
}

/// AI's next look comes a few frames after it did something. By then all has
/// to be in its place.
#[test]
fn every_screen_is_ready_for_ais_next_look() {
    for (name, show) in SCREENS {
        let mut h = Headless::new(Home::passing());
        show(&mut h);
        let soon = tree(&mut h);
        for _ in 0..5 {
            h.settle();
        }
        let sorted = |mut t: egui::accesskit::TreeUpdate| {
            t.nodes.sort_by_key(|(id, _)| id.0);
            t.nodes
        };
        let (soon, later) = (sorted(soon), sorted(tree(&mut h)));
        let new: Vec<_> = later.iter().filter(|n| !soon.contains(n)).take(3).collect();
        assert!(soon == later, "`{name}` still changed after AI's next look: {new:?}");
    }
}

#[test]
fn pictures_of_every_screen() {
    let Some(dir) = std::env::var_os("MIMAMSA_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    for (name, show) in SCREENS {
        for (look, theme, size) in [("light", Theme::Light, vec2(1280.0, 800.0)), ("dark", Theme::Dark, vec2(1280.0, 800.0)), ("small", Theme::Light, vec2(640.0, 420.0))] {
            let mut h = Headless::for_person(Home::passing());
            h.app.settings.theme = theme;
            h.app.apply_theme();
            h.resize(size, 2.0);
            show(&mut h);
            // A person's window fades things in.
            h.settle();
            match h.ask(Ask::Screen(Request::GetScreenshot { pixels_per_point: None })) {
                Answer::Screen(Response::Screenshot(png)) => std::fs::write(dir.join(format!("{}-{look}.png", name.replace(' ', "-"))), png.bytes).unwrap(),
                other => panic!("no picture of `{name}`: {other:?}"),
            }
        }
    }
}
