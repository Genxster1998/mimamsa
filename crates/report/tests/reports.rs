//! Whole reports of the simulated survey, and the files made from them.

mod common;

use std::io::Cursor;

use calamine::{Data as Value, Reader, Xlsx, open_workbook_from_rs};
use common::{dot, model, survey, table, value, whole};
use mimamsa_data::{Progress, Rows};
use mimamsa_model::{Kind, Measurement, Model};
use mimamsa_report::{About, Cell, Chart, Chosen, Grouped, Report, bootstrap_report, cb_bootstrap_report, cbsem_report, excel, html, pls_report, sheet_names, side_by_side};
use mimamsa_stats::{Bootstrap, CbSem, Layout, Means, Plan, Pls, Sample, Units, bootstrap, bootstrap_cb, estimate, estimate_cb, fit};

fn reports(m: &Model, how: &Pls, complete: bool) -> (Report, Report) {
    let data = survey();
    let plan = Plan::new(m).unwrap();
    let sample = Sample::new(&data, &Rows::All(data.rows), &plan.variables, how.missing, &Progress::default()).unwrap();
    let e = estimate(&plan, &sample, how).unwrap();
    let about = About { model_name: "Loyalty <1>".into(), data_name: "Survey".into(), group: None };
    let fits = fit(&plan, &e, &sample.correlations, sample.cases);
    let settings = Bootstrap { samples: 200, complete, ..Bootstrap::default() };
    let b = bootstrap(&plan, &sample, how, &settings, 7, &e, &Progress::default()).unwrap();
    (pls_report(&about, m, &plan, &sample, how, &e, &fits, None), bootstrap_report(&about, m, &plan, &sample, how, &settings, &e, &b))
}

fn cb_reports(m: &Model, how: &CbSem, complete: bool) -> (Report, Report) {
    let data = survey();
    let layout = Layout::new(m, how).unwrap();
    let sample = Sample::new(&data, &Rows::All(data.rows), &layout.variables, how.missing, &Progress::default()).unwrap();
    let e = estimate_cb(&layout, &sample, how, &Progress::default()).unwrap();
    let about = About { model_name: "Loyalty <1>".into(), data_name: "Survey".into(), group: None };
    let settings = Bootstrap { samples: 200, complete, ..Bootstrap::default() };
    let b = bootstrap_cb(&layout, &sample, how, &settings, 7, &e, &Progress::default()).unwrap();
    (cbsem_report(&about, m, &layout, &sample, how, &e), cb_bootstrap_report(&about, m, &layout, &sample, how, &settings, &e, &b))
}

fn cb_model(formative: bool) -> Model {
    let mut m = model();
    m.set_kind(Kind::CbSem);
    if !formative {
        m.constructs[1].measurement = Measurement::Reflective;
    }
    m
}

#[test]
fn a_report_has_all_results() {
    let (pls, boot) = reports(&model(), &Pls::default(), true);
    whole(&pls);
    whole(&boot);
    let paths = table(&pls, "Path coefficients", "Path coefficients");
    assert_eq!(paths.rows.len(), 7);
    assert!((value(paths, "SAT → LOY", "Path coefficient") - 0.4008).abs() < 1e-3);
    assert_eq!(table(&pls, "Path coefficients", "As a matrix").rows.len(), 5);
    assert!((value(table(&pls, "Indirect effects", "Specific indirect effects"), "QUAL → TRUST → SAT", "Specific indirect effect") - 0.155).abs() < 2e-3);
    assert!((value(table(&pls, "Total effects", "Total effects"), "QUAL → LOY", "Total effect") - 0.287).abs() < 2e-3);
    let quality = table(&pls, "Reliability and validity", "Reliability and validity");
    assert_eq!(quality.rows.len(), 5, "PRICE is formative");
    assert!((value(quality, "QUAL", "Cronbach's alpha") - 0.8707).abs() < 1e-3);
    assert!(table(&pls, "Outer loadings", "Formative indicators").rows[0].name == "PRICE1 → PRICE");
    assert!((value(table(&pls, "Discriminant validity", "Heterotrait-monotrait ratio (HTMT)"), "SAT", "QUAL") - 0.6265).abs() < 1e-3);
    assert!(pls.notes.iter().any(|n| n == "46 missing answers replaced with the mean of the indicator."), "{:?}", pls.notes);

    let tested = table(&boot, "Path coefficients", "Path coefficients");
    let titles: Vec<&str> = tested.columns.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, ["Original sample (O)", "Sample mean (M)", "Standard deviation (STDEV)", "T statistics (|O/STDEV|)", "P values", "2.5%", "97.5%"]);
    assert!(value(tested, "QUAL → TRUST", "P values") < 0.001);
    assert!(boot.section("model fit").is_ok() && boot.section("Nothing").unwrap_err().contains("Path coefficients, Indirect effects"));
    let counted = boot.section("Path coefficients").unwrap().charts.iter().map(|c| if let Chart::Histogram { counts, .. } = c { counts.iter().sum::<u32>() } else { 0 });
    assert_eq!(counted.collect::<Vec<_>>(), [200; 7]);

    let (_, quick) = reports(&model(), &Pls::default(), false);
    assert!(quick.section("Model fit").is_err() && quick.section("Outer weights").is_ok());
}

#[test]
fn numbers_stand_on_the_model() {
    let mut m = model();
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let (pls, boot) = reports(&m, &Pls::default(), false);
    whole(&pls);
    whole(&boot);
    let n = pls.numbers(Chosen::FIRST, 3);
    assert_eq!(n.constructs[0], "", "nothing explains QUAL");
    assert!(n.constructs[5].starts_with("0.37") && n.paths.len() == 7 && n.moderations[0].starts_with("-0.15"), "{n:?}");
    assert_eq!(n.arms.iter().map(Vec::len).collect::<Vec<_>>(), [4, 3, 3, 3, 3, 4]);
    let b = boot.numbers(Chosen::FIRST, 3);
    assert!(b.moderations[0].starts_with("-0.15") && b.moderations[0].ends_with("(0.000)"), "{b:?}");
    let slopes = pls.section("Simple slopes").unwrap();
    assert_eq!((slopes.tables.len(), slopes.charts.len()), (2, 1));
    let Chart::Slopes { lines, .. } = &slopes.charts[0] else { panic!("not a chart of slopes") };
    // The lines are as steep as the table says.
    let steep = |l: &[[f64; 2]; 2]| (l[1][1] - l[0][1]) / (l[1][0] - l[0][0]);
    let t = &slopes.tables[0];
    for (line, column) in lines.iter().zip(["At −1 SD", "At the mean", "At +1 SD"]) {
        assert!((steep(line) - value(t, "SAT → LOY, moderated by SWITCH", column)).abs() < 1e-9);
    }
    // In the units of the answers, lines and loadings stay finite and sensible.
    let (raw, _) = reports(&m, &Pls { units: Units::Unstandardized, ..Pls::default() }, false);
    let Chart::Slopes { lines, .. } = &raw.section("Simple slopes").unwrap().charts[0] else { panic!("not a chart of slopes") };
    assert!(lines.iter().flatten().all(|[x, y]| (1.0..=7.5).contains(x) && (1.0..=7.5).contains(y)), "{lines:?}");
}

#[test]
fn a_covariance_based_report_has_all_results() {
    let (cb, boot) = cb_reports(&cb_model(false), &CbSem::default(), true);
    whole(&cb);
    whole(&boot);
    assert_eq!((cb.method.as_str(), boot.method.as_str()), ("CB-SEM", "CB-SEM bootstrapping"));
    let paths = table(&cb, "Path coefficients", "Path coefficients");
    assert!((value(paths, "QUAL → TRUST", "Standardized") - 0.5638).abs() < 1e-3 && value(paths, "QUAL → TRUST", "P values") < 1e-6);
    let loadings = table(&cb, "Outer loadings", "Outer loadings");
    assert!(value(loadings, "QUAL1 ← QUAL", "Unstandardized") == 1.0 && loadings.rows[0].cells[2].is_none(), "it is fixed");
    assert!(loadings.columns[0].rule.is_some() && loadings.columns[1].rule.is_none());
    assert!((value(table(&cb, "Model fit", "Model fit"), "Chi-square", "Estimated model") - 159.603).abs() < 1e-2);
    assert!((value(table(&cb, "Model fit", "Size"), "Degrees of freedom", "Null model") - 190.0).abs() < 1e-9);
    assert_eq!(table(&cb, "Covariances", "Covariances of constructs").rows.len(), 3);
    assert_eq!(table(&cb, "Variances", "Variances of constructs").rows[2].name, "TRUST (unexplained)");
    let first = &table(&cb, "Modification indices", "Covariances of errors").rows[0];
    assert!(first.name == "TRUST3 ↔ SWITCH1" && matches!(first.cells[0], Some(Cell::Number(v)) if (v - 7.2029).abs() < 1e-3), "{first:?}");
    assert!(cb.section("Means and intercepts").is_err() && cb.section("Normality").is_ok());

    let tested = table(&boot, "Path coefficients", "Standardized path coefficients");
    assert!(tested.rows.len() == 7 && value(tested, "QUAL → TRUST", "P values") < 0.001);
    assert_eq!(boot.section("Path coefficients").unwrap().charts.len(), 7);
    assert_eq!(table(&boot, "Outer loadings", "Unstandardized outer loadings").rows.len(), 14, "the other six are fixed");
    assert!(value(table(&boot, "Model fit", "Chi-square"), "Chi-square", "P values") > 0.2);
    assert_eq!(boot.sections[1].title, "Indirect effects");
}

#[test]
fn a_measurement_model_is_shown_as_it_was_calculated() {
    let (cfa, boot) = cb_reports(&cb_model(false), &CbSem { measurement_only: true, means: Means::Indicators, ..CbSem::default() }, false);
    whole(&cfa);
    whole(&boot);
    assert_eq!(cfa.method, "CFA");
    assert!(cfa.section("Path coefficients").is_err() && cfa.section("Means and intercepts").is_ok() && boot.section("Total effects").is_err());
    let drawn = cfa.shown();
    assert_eq!((drawn.paths.len(), drawn.covariances.len(), cfa.model.paths.len()), (0, 15, 7));
    let n = cfa.numbers(Chosen::FIRST, 3);
    assert!(n.covariances.len() == 15 && n.covariances.iter().all(|c| c.starts_with("0.") || c.starts_with("-0.")), "{n:?}");
    assert!(n.errors.iter().flatten().all(|e| !e.is_empty()) && n.rests.iter().all(|r| r == "1.000"));
}

#[test]
fn formative_constructs_have_weights() {
    let mut m = cb_model(true);
    m.covary_errors("SAT1", "LOY1").unwrap();
    let (cb, boot) = cb_reports(&m, &CbSem::default(), true);
    whole(&cb);
    whole(&boot);
    assert_eq!(table(&cb, "Outer loadings", "Weights of formative indicators").rows.len(), 3);
    assert_eq!(table(&cb, "Covariances", "Covariances of formative indicators").rows.len(), 3);
    let n = cb.numbers(Chosen { indicators: Some(1), ..Chosen::FIRST }, 2);
    assert!(n.arms[1][0] == "1.00" && !n.error_covariances[0].is_empty() && !n.errors[1][0].is_empty());
    assert!(cb.section("Reliability and validity").unwrap().tables[0].rows.iter().all(|r| r.name != "PRICE"));
    let page = html(&cb, Chosen::FIRST, 3, "Made with Mimamsa", "Mimamsa (2026).");
    assert!(!page.contains("NaN") && !page.contains(">inf"));
}

#[test]
fn excel_files_hold_every_table() {
    let (pls, boot) = reports(&model(), &Pls::default(), true);
    let (cb, cb_boot) = cb_reports(&cb_model(false), &CbSem::default(), true);
    for report in [&pls, &boot, &cb, &cb_boot] {
        let bytes = excel(report, Chosen::FIRST, 3, "Made with Mimamsa", &dot).unwrap();
        let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).unwrap();
        let names = book.sheet_names();
        assert_eq!(names[1..], sheet_names(report)[..]);
        assert!(names.iter().all(|n| n.chars().count() <= 31), "{names:?}");
        for (section, name) in report.sections.iter().zip(&names[1..]) {
            let sheet = book.worksheet_range(name).unwrap();
            let rows: Vec<&[Value]> = sheet.rows().collect();
            for t in &section.tables {
                // The sheet's own title stands above all tables.
                let at = 3 + rows[3..].iter().position(|r| r[0] == Value::String(t.title.clone())).unwrap_or_else(|| panic!("{} isn't on {name}", t.title));
                for (i, row) in t.rows.iter().enumerate() {
                    let line = rows[at + 2 + usize::from(t.colours().is_some()) + i];
                    assert_eq!(line[0], Value::String(row.name.clone()));
                    for (c, cell) in row.cells.iter().enumerate() {
                        match cell {
                            Some(Cell::Number(v)) => assert_eq!(line[c + 1], Value::Float(*v), "{} of {} in {}", t.columns[c].title, row.name, t.title),
                            Some(Cell::Text(s)) => assert_eq!(line[c + 1], Value::String(s.clone())),
                            None => assert!(line.get(c + 1).is_none_or(|v| *v == Value::Empty)),
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn files_of_several_groups_hold_all_of_them() {
    let (pls, _) = reports(&model(), &Pls::default(), false);
    let groups = ["New customers: all", "Returning customers"].map(|name| Grouped { name: name.into(), report: std::sync::Arc::new(pls.clone()) });
    let all = side_by_side(groups.into());
    let each = pls.sections.len() + 1;
    let names = sheet_names(&all);
    assert_eq!(names.len(), all.sections.len() + 2 * each);
    assert!(names.iter().all(|n| n.chars().count() <= 31) && names.iter().any(|n| n == "Path coefficient, New custom"), "{names:?}");
    let bytes = excel(&all, Chosen::FIRST, 3, "Made with Mimamsa", &dot).unwrap();
    let book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).unwrap();
    assert_eq!(book.sheet_names()[1..], names[..]);

    let page = html(&all, Chosen::FIRST, 3, "Made with Mimamsa", "Mimamsa (2026).");
    assert_eq!(page.matches("<figure class=\"model\">").count(), 2);
    for (i, _) in page.match_indices("href=\"#") {
        let id = page[i + 7..].split('"').next().unwrap();
        assert_eq!(page.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
    }

    // All of them together have no number of rows, and each has its own.
    assert_eq!((all.rows(), all.groups[0].report.rows()), (None, pls.rows()));
    assert!(pls.rows().is_some_and(|n| n > 100));

    // They can be kept and read again.
    let back: Report = serde_json::from_str(&serde_json::to_string(&all).unwrap()).unwrap();
    assert_eq!(back, all);
}

#[test]
fn html_files_need_nothing_else() {
    let (pls, _) = reports(&model(), &Pls::default(), false);
    let page = html(&pls, Chosen::FIRST, 3, "Made with Mimamsa 0.1.0", "Mimamsa (2026).");
    assert!(page.starts_with("<!DOCTYPE html>") && page.contains("Loyalty &lt;1&gt;, PLS-SEM") && !page.contains("Loyalty <1>"));
    assert!(!page.contains("src=\"http") && !page.contains("href=\"http") && !page.contains("url("), "nothing is loaded from elsewhere");
    assert!(page.contains("<td class=\"good\">0.871</td>") && page.contains("0.658"));
    for tag in ["section", "table", "div", "svg", "figure", "tr", "nav", "main"] {
        assert_eq!(page.matches(&format!("<{tag}")).count(), page.matches(&format!("</{tag}>")).count(), "{tag}");
    }
    assert!(!page.contains("NaN") && !page.contains(">inf"));
}
