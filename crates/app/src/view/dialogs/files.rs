//! Pop-up windows that read and write files, and the system's own dialog for
//! choosing one.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use mimamsa_data::import::ENDINGS;
use mimamsa_data::{Decimal, Kind, Options, Preview, Separator, preview, tidy};
use mimamsa_ui::{self as ui, Cell, Grid, GridColumn, GridState, Look, Status, space};
use serde_json::json;

use super::{Subject, arguments, choose_rows, heading, or_null, picked, which_arguments};
use crate::app::{App, Dialog};
use crate::commands::weight;
use crate::jobs::{Who, wake};
use crate::settings::{expanded, shortened};
use crate::tabs::Which;

/// What a file or folder is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Import,
    Export,
    /// A picture of a model.
    Image,
    /// A file of results.
    Results,
    Projects,
}

type Picking = (Pick, mpsc::Receiver<Option<PathBuf>>);

#[derive(Default)]
pub(crate) struct Drafts {
    /// The system's dialog is open.
    picking: Option<Picking>,
    import: Import,
    export: Export,
}

#[derive(Default)]
struct Import {
    path: String,
    name: String,
    options: Options,
    /// The words for missing answers and the two rows, as they are typed.
    missing: Option<String>,
    names_row: String,
    data_row: String,
    /// What was looked at last, and since when it is asked for.
    looked: Option<(String, Options)>,
    since: Option<Instant>,
    preview: Option<Result<Preview, String>>,
    table: GridState,
    /// Files that were dropped with this one, and come after it.
    next: Vec<PathBuf>,
}

#[derive(Default)]
struct Export {
    path: String,
    which: Which,
    labels: bool,
    without_marks: bool,
    only_picked: bool,
    replace: bool,
}

/// How long after the last letter a path is looked at.
const PAUSE: Duration = Duration::from_millis(350);

impl App {
    pub(super) fn prepare_file(&mut self, dialog: Dialog) {
        if dialog == Dialog::ImportData {
            self.drafts.files.import = Import::default();
            return;
        }
        let name = self.drafts.on.get(&dialog).and_then(|id| self.set(*id).ok()).map(|d| d.name.clone()).unwrap_or_default();
        // A project's own folder can always be written to.
        let folder = self.project.as_ref().map(|p| p.folder().to_path_buf()).unwrap_or_default();
        let file: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
        let filtered = self.tab().is_some_and(|t| !t.filter.is_empty());
        self.drafts.files.export = Export { path: shortened(&folder.join(format!("{}.csv", tidy(&file)))), which: Which { filtered, group: None }, ..Export::default() };
    }

    /// Opens the import window for these files, one after the other.
    pub(in crate::view) fn import_files(&mut self, mut files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let first = files.remove(0);
        self.drafts.problem(Dialog::ImportData, None);
        self.drafts.files.import = Import { path: shortened(&first), next: files, ..Import::default() };
        self.bring_up(Dialog::ImportData);
    }

    /// Whether a window that is done stays open for something else.
    pub(crate) fn go_on(&mut self, dialog: Dialog) -> bool {
        if dialog != Dialog::ImportData || self.drafts.files.import.next.is_empty() {
            return false;
        }
        let next = std::mem::take(&mut self.drafts.files.import.next);
        self.import_files(next);
        true
    }

    /// Lets a person choose a file or folder in the system's own dialog.
    pub(in crate::view) fn browse(&mut self, what: Pick) {
        if self.ai.pressing {
            return self.report("Choosing a file here takes a person. AI can type its path instead.".into());
        }
        if self.drafts.files.picking.is_some() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new();
        let names: PathBuf = match what {
            Pick::Import => expanded(&self.drafts.files.import.path),
            Pick::Export => expanded(&self.drafts.files.export.path),
            Pick::Image => expanded(&self.drafts.models.path),
            Pick::Results => expanded(&self.drafts.results.path),
            Pick::Projects => self.projects_folder(),
        };
        let folder = if what == Pick::Projects { Some(names.clone()) } else { names.parent().map(PathBuf::from) };
        let dialog = match folder.filter(|f| f.is_dir()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        };
        // It has to be made in this thread. Another one waits for its answer.
        let chosen: std::pin::Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>> = match what {
            Pick::Import => Box::pin(dialog.set_title("Import data").add_filter("Data", &ENDINGS).pick_file()),
            Pick::Export => {
                let name = names.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "data.csv".into());
                Box::pin(dialog.set_title("Export data").set_file_name(name).add_filter("CSV", &["csv"]).save_file())
            }
            Pick::Image => {
                let name = names.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "model.png".into());
                let ending = crate::image::Image::of(&names).map_or("png", crate::image::Image::ending);
                Box::pin(dialog.set_title("Export model").set_file_name(name).add_filter("Image", &[ending]).save_file())
            }
            Pick::Results => {
                let name = names.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "results.xlsx".into());
                let ending = names.extension().map_or_else(|| "xlsx".into(), |e| e.to_string_lossy().into_owned());
                Box::pin(dialog.set_title("Export results").set_file_name(name).add_filter("Results", &[ending]).save_file())
            }
            Pick::Projects => Box::pin(dialog.set_title("Folder for projects").pick_folder()),
        };
        let (send, receive) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(pollster::block_on(chosen).map(|f| f.path().to_path_buf()));
            wake(&ctx);
        });
        self.drafts.files.picking = Some((what, receive));
    }

    /// Takes over what was chosen there. Called on every frame.
    pub(crate) fn finish_picking(&mut self) {
        let Some((what, answer)) = &self.drafts.files.picking else { return };
        let (what, chosen) = match answer.try_recv() {
            Ok(chosen) => (*what, chosen),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => (*what, None),
        };
        self.drafts.files.picking = None;
        let Some(path) = chosen else { return };
        match what {
            Pick::Import => {
                let next = std::mem::take(&mut self.drafts.files.import.next);
                self.import_files([path].into_iter().chain(next).collect());
            }
            // The system's dialog has asked about replacing a file.
            Pick::Export => (self.drafts.files.export.replace, self.drafts.files.export.path) = (path.exists(), shortened(&path)),
            Pick::Image => (self.drafts.models.replace, self.drafts.models.path) = (path.exists(), shortened(&path)),
            Pick::Results => (self.drafts.results.replace, self.drafts.results.path) = (path.exists(), shortened(&path)),
            Pick::Projects => self.ask("set_projects_folder", json!({ "path": path })),
        }
    }

    pub(super) fn import_dialog(&mut self, ctx: &egui::Context) {
        self.look_at_file();
        self.sheet(ctx, Dialog::ImportData, "file-down", "Import data", 640.0, |app, ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Browse…").clicked() {
                        app.browse(Pick::Import);
                    }
                    let path = &mut app.drafts.files.import.path;
                    ui.add(ui::TextEdit::singleline(path).name("File").hint_text("~/Downloads/survey.csv").desired_width(f32::INFINITY));
                });
            });
            let d = &mut app.drafts.files.import;
            let preview = d.preview.take();
            let ready = match &preview {
                _ if d.path.trim().is_empty() => {
                    ui.add_space(space::S);
                    ui.label(ui::hint("CSV and other text files, Excel, OpenDocument, SPSS, Stata, and covariance or correlation matrices. You can also drop files on the window."));
                    Err("Choose a file.".to_string())
                }
                None => {
                    ui.add_space(space::S);
                    ui::loading_row(ui, "Looking at the file");
                    Err(String::new())
                }
                Some(Err(problem)) => {
                    ui.add_space(space::S);
                    ui::notice(ui, Status::Error, problem);
                    // Other options may help, if it is a text file or has sheets.
                    let known = Kind::of(&expanded(d.path.trim())).ok();
                    if d.options != Options::default()
                        && let Some(kind) = known
                    {
                        options(ui, kind, &Options::default(), &[], d);
                    }
                    Err(String::new())
                }
                Some(Ok(found)) => {
                    options(ui, found.kind, &found.options, &found.sheets, d);
                    look(ui, found, d);
                    Ok(())
                }
            };
            d.preview = preview;
            let next = d.next.len();
            if next > 0 {
                ui.label(ui::hint(format!("{} after this one.", mimamsa_data::count(next, "more file comes", "more files come"))));
            }
            let ready = ready.map(|()| ("import_data", arguments(json!({ "path": d.path.trim(), "name": or_null(&d.name), "options": d.options }))));
            app.end(ui, Dialog::ImportData, "Import", true, ready);
        });
    }

    /// Looks at the file again when its path or an option has changed.
    fn look_at_file(&mut self) {
        let d = &mut self.drafts.files.import;
        d.options.names_row = d.names_row.trim().parse().ok();
        d.options.data_row = d.data_row.trim().parse().ok();
        d.options.missing_words = d.missing.as_ref().map(|t| t.split(',').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect());
        let now = (d.path.trim().to_string(), d.options.clone());
        if now.0.is_empty() || d.looked.as_ref() == Some(&now) {
            d.since = None;
            return;
        }
        if d.looked.as_ref().is_some_and(|l| l.0 != now.0) {
            d.preview = None;
        }
        // Not after every letter.
        let since = *d.since.get_or_insert_with(Instant::now);
        let path = expanded(&now.0);
        let whole = path.is_file();
        if since.elapsed() < PAUSE && !(whole && d.looked.is_none()) {
            self.ctx.request_repaint_after(PAUSE);
            return;
        }
        (d.looked, d.since) = (Some(now.clone()), None);
        if !path.is_absolute() {
            d.preview = Some(Err("Give the whole path, starting with / or ~.".into()));
            return;
        }
        if !whole {
            d.preview = Some(Err("There is no file here.".into()));
            return;
        }
        let options = now.1.clone();
        let cells = weight(&path) / 8;
        let started = self.start_for(
            Who::Window,
            "Looking at the file",
            cells,
            move |_| Ok(preview(&path, &options)),
            move |app, found| {
                let d = &mut app.drafts.files.import;
                if d.looked.as_ref() == Some(&now) {
                    d.preview = Some(found);
                }
                Ok(())
            },
        );
        if let Err(problem) = started {
            self.drafts.files.import.preview = Some(Err(problem));
        }
    }

    pub(super) fn export_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::ExportData, "file-up", format!("Export {}", on.name()), ui::width::MODAL_LG, |app, ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Browse…").clicked() {
                        app.browse(Pick::Export);
                    }
                    let d = &mut app.drafts.files.export;
                    if ui.add(ui::TextEdit::singleline(&mut d.path).name("File").desired_width(f32::INFINITY)).changed() {
                        d.replace = false;
                    }
                });
            });
            let matrix = on.set().is_matrix();
            if !matrix {
                heading(ui, "Rows");
                let mut which = std::mem::take(&mut app.drafts.files.export.which);
                choose_rows(app, ui, "export", on.id, &mut which);
                app.drafts.files.export.which = which;
            }
            let some = picked(app, on.id, |_| true);
            let d = &mut app.drafts.files.export;
            if !matrix {
                ui.add_space(space::S);
                if !some.is_empty() {
                    ui.checkbox(&mut d.only_picked, format!("Only the {} selected variables", some.len()));
                }
                ui.checkbox(&mut d.labels, "Write what values stand for, such as Never instead of 1");
                ui.checkbox(&mut d.without_marks, "Leave out values that stand for a missing answer, such as -99");
            }
            let path = expanded(d.path.trim());
            if path.is_file() {
                ui.add_space(space::S);
                ui.checkbox(&mut d.replace, "Replace the file that is there");
            }
            let ready = if d.path.trim().is_empty() {
                Err("Choose a file.".into())
            } else if path.is_file() && !d.replace {
                Err("There is a file of this name.".into())
            } else {
                let chosen = if d.only_picked && !some.is_empty() { json!(some) } else { json!(null) };
                let mut given = json!({ "data": on.name(), "path": d.path.trim(), "replace": d.replace });
                if !matrix {
                    given = which_arguments(&d.which, given);
                    (given["variables"], given["labels"], given["without_missing_values"]) = (chosen, json!(d.labels), json!(d.without_marks));
                }
                Ok(("export_data", arguments(given)))
            };
            app.end(ui, Dialog::ExportData, "Export", true, ready);
        });
    }
}

/// How the file is read. What the person hasn't said is found out from the file.
fn options(ui: &mut egui::Ui, kind: Kind, found: &Options, sheets: &[String], d: &mut Import) {
    ui.add_space(space::S);
    ui::flow(ui, "options", |bar| {
        if kind == Kind::Text {
            let shown = d.options.separator.or(found.separator);
            labelled(bar, "Separator", |ui| {
                ui::select("separator", "Separator").selected_text(shown.map_or("", Separator::name)).width(96.0).show_ui(ui, |ui| {
                    for one in Separator::ALL {
                        if ui.selectable_label(shown == Some(one), one.name()).clicked() {
                            d.options.separator = Some(one);
                        }
                    }
                });
            });
            let shown = d.options.decimal.or(found.decimal);
            labelled(bar, "Decimals", |ui| {
                let name = |d: Decimal| if d == Decimal::Comma { "1,5" } else { "1.5" };
                ui::select("decimal", "Decimals").selected_text(shown.map_or("", name)).width(56.0).show_ui(ui, |ui| {
                    for one in [Decimal::Point, Decimal::Comma] {
                        if ui.selectable_label(shown == Some(one), name(one)).clicked() {
                            d.options.decimal = Some(one);
                        }
                    }
                });
            });
        }
        if matches!(kind, Kind::Text | Kind::Spss | Kind::Stata) {
            let shown = d.options.encoding.clone().or(found.encoding.clone()).unwrap_or_default();
            labelled(bar, "Encoding", |ui| {
                ui::select("encoding", "Encoding").selected_text(shown.as_str()).width(112.0).truncate().show_ui(ui, |ui| {
                    for one in ENCODINGS {
                        if ui.selectable_label(shown.eq_ignore_ascii_case(one), *one).clicked() {
                            d.options.encoding = Some((*one).into());
                        }
                    }
                });
            });
        }
        if sheets.len() > 1 {
            let shown = d.options.sheet.clone().or(found.sheet.clone()).unwrap_or_default();
            labelled(bar, "Sheet", |ui| {
                ui::select("sheet", "Sheet").selected_text(shown.as_str()).width(ui::width::INPUT_SM).truncate().show_ui(ui, |ui| {
                    for sheet in sheets {
                        if ui.selectable_label(shown == *sheet, sheet).clicked() {
                            d.options.sheet = Some(sheet.clone());
                        }
                    }
                });
            });
        }
        if matches!(kind, Kind::Text | Kind::Excel) {
            let row = |n: Option<usize>| n.map_or_else(String::new, |n| n.to_string());
            for (label, name, text, now) in [("Names in row", "Row with the names", &mut d.names_row, found.names_row), ("Data from row", "First row of data", &mut d.data_row, found.data_row)] {
                labelled(bar, label, |ui| ui.add(ui::TextEdit::singleline(text).name(name).hint_text(row(now)).desired_width(32.0)));
            }
            labelled(bar, "Missing answers", |ui| {
                let mut text = d.missing.clone().unwrap_or_else(|| found.missing_words.as_deref().unwrap_or_default().join(", "));
                let field = ui.add(ui::TextEdit::singleline(&mut text).name("Words for missing answers").desired_width(112.0));
                if field.changed() {
                    d.missing = Some(text);
                }
                field.on_hover_text("Cells with one of these words count as empty. Separate them with commas.");
            });
        }
    });
}

const ENCODINGS: &[&str] = &["UTF-8", "windows-1252", "UTF-16LE", "UTF-16BE", "ISO-8859-2", "windows-1250", "windows-1251", "windows-1254", "Shift_JIS", "EUC-KR", "GB18030", "Big5"];

fn labelled<R>(bar: &mut ui::Flow, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    bar.piece(|ui| {
        ui.spacing_mut().item_spacing.x = space::S;
        ui.label(ui::field_label(label));
        add(ui)
    })
}

/// The first rows, and what the file holds.
fn look(ui: &mut egui::Ui, found: &Preview, d: &mut Import) {
    ui.add_space(space::S);
    let numbers = GridColumn { title: "Row".into(), width: 36.0, right: true, ..Default::default() };
    let titles = found.variables.iter().map(|v| GridColumn { title: v.name.clone(), width: if v.text { 120.0 } else { 72.0 }, right: !v.text, about: v.label.clone(), ..Default::default() });
    let columns: Vec<GridColumn> = [numbers].into_iter().chain(titles).collect();
    egui::Frame::new().stroke(ui.visuals().widgets.noninteractive.bg_stroke).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_height(ui::GRID_ROW * 8.0 + 24.0);
        Grid::new("First rows", found.first_rows.len(), &columns).numbered().show(ui, &mut d.table, |row, column, cell: &mut Cell| {
            let Some(v) = column.checked_sub(1) else { return cell.set(&(row + 1).to_string(), Look::Weak) };
            let text = found.first_rows[row].get(v).map_or("", String::as_str);
            cell.set(text, if found.variables[v].text { Look::Plain } else { Look::Number });
        });
    });
    ui.add_space(space::XS);
    ui.horizontal(|ui| {
        let kind = if found.matrix { format!("{}, with a matrix", found.kind.name()) } else { found.kind.name().into() };
        let rows = if found.matrix { format!("from {} cases", mimamsa_data::grouped(found.rows as usize)) } else { mimamsa_data::count(found.rows as usize, "row", "rows") };
        ui.label(ui::hint(format!("{kind} · {rows} · {}", mimamsa_data::count(found.variables.len(), "variable", "variables"))));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let name = expanded(d.path.trim()).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.add(ui::TextEdit::singleline(&mut d.name).name("Name of the data").hint_text(name).desired_width(ui::width::INPUT_SM));
            ui.label(ui::field_label("Name"));
        });
    });
}
