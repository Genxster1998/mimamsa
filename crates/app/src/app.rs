//! The app's state and what its window shows.
//!
//! Nothing here depends on there being a window, so tests and AI can run the
//! whole app without one (see [`crate::control::headless`]).

use std::path::PathBuf;
use std::time::SystemTime;

use mimamsa_ui::{self as ui, ResponseExt as _, Status, control, space};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::command::{self, Object};
use crate::settings::{Settings, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Dialog {
    Settings,
    About,
}

/// What the window knows about AI connected to it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ai {
    pub connected: usize,
    /// AI is pressing or typing in this very frame.
    pub pressing: bool,
}

pub struct App {
    pub settings: Settings,
    pub dialog: Option<Dialog>,
    pub ai: Ai,
    pub quitting: bool,
    ctx: egui::Context,
    /// Where settings are kept; `None` forgets them.
    file: Option<PathBuf>,
    /// When the settings read last were saved.
    saved: Option<SystemTime>,
    /// Commands from this frame's buttons, run once it is drawn.
    asked: Vec<(&'static str, Object)>,
    /// What went wrong last, shown until it is dismissed.
    pub problem: Option<String>,
    connect: Connect,
}

/// Which AI app the instructions in Settings are for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Connect {
    #[default]
    ClaudeCode,
    Others,
}

impl App {
    pub fn new(ctx: &egui::Context, file: Option<PathBuf>) -> Self {
        ui::apply(ctx);
        let mut app = Self {
            settings: Settings::default(),
            dialog: None,
            ai: Ai::default(),
            quitting: false,
            ctx: ctx.clone(),
            file,
            saved: None,
            asked: Vec::new(),
            problem: None,
            connect: Connect::default(),
        };
        app.reload_settings();
        app.apply_theme();
        app
    }

    /// Takes over what was changed in another window. Called on every frame,
    /// so that taking a permission away counts everywhere at once.
    pub fn reload_settings(&mut self) {
        let Some(file) = &self.file else { return };
        let saved = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if saved != self.saved {
            self.saved = saved;
            let theirs = Settings::load(file);
            if theirs != self.settings {
                self.settings = theirs;
                self.apply_theme();
            }
        }
    }

    pub fn quit(&mut self) {
        self.quitting = true;
        self.ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }

    pub fn set_ai(&mut self, ai: Ai) {
        if (ai.connected > 0) != (self.ai.connected > 0) {
            // AI sees the outcome sooner without things fading in.
            let time = if ai.connected > 0 { 0.0 } else { egui::Style::default().animation_time };
            self.ctx.all_styles_mut(|style| style.animation_time = time);
        }
        self.ai = ai;
    }

    pub fn apply_theme(&self) {
        ui::set_theme(&self.ctx, self.settings.theme.name());
    }

    pub fn save_settings(&self) -> Result<(), String> {
        self.file.as_deref().map_or(Ok(()), |file| self.settings.save(file))
    }

    /// Shows the person what went wrong.
    pub fn report(&mut self, problem: String) {
        self.problem = Some(problem);
    }

    /// Has a button run a command, once this frame is drawn.
    fn ask(&mut self, name: &'static str, arguments: Value) {
        let Value::Object(arguments) = arguments else { unreachable!("arguments have names") };
        self.asked.push((name, arguments));
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui::escape_on_top(ui.ctx(), true);
        self.bar(ui);
        egui::CentralPanel::default().show(ui, |ui| self.start(ui));
        let ctx = ui.ctx().clone();
        match self.dialog {
            Some(Dialog::Settings) => self.settings_dialog(&ctx),
            Some(Dialog::About) => self.about_dialog(&ctx),
            None => {}
        }
        if !self.asked.is_empty() {
            ctx.request_repaint();
        }
        for (name, arguments) in std::mem::take(&mut self.asked) {
            if let Err(problem) = command::run(self, name, arguments) {
                self.problem = Some(problem);
            }
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("bar").frame(ui::top_bar_frame(ui.style())).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(control::BTN_TOOLBAR);
                ui.label(ui::strong("Mimamsa", ui::size::TITLE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::toolbar_button(ui, "info", "About Mimamsa").clicked() {
                        self.ask("open_dialog", json!({ "dialog": Dialog::About }));
                    }
                    if ui::toolbar_button(ui, "settings", "Settings").clicked() {
                        self.ask("open_dialog", json!({ "dialog": Dialog::Settings }));
                    }
                    if self.ai.connected > 0 {
                        ui::status_pill(ui, Status::Good, "AI connected").with_tip("AI connected", "An AI app can see this window and use it.");
                    }
                });
            });
        });
        if let Some(problem) = self.problem.clone() {
            egui::Panel::top("problem").frame(ui::panel_frame(ui.style())).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let room = ui.available_width() - ui::ROW - ui.spacing().item_spacing.x;
                    ui.vertical(|ui| {
                        ui.set_width(room);
                        ui::notice(ui, Status::Error, &problem);
                    });
                    if ui::row_icon(ui, "x", "Dismiss this message").clicked() {
                        self.ask("dismiss_message", json!({}));
                    }
                });
            });
        }
    }

    fn start(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2.0 - space::XL * 4.0).max(0.0));
            ui.add(egui::Label::new(egui::RichText::new(ui::icons::icon("folder-open")).size(32.0).weak()).selectable(false));
            ui.add_space(space::M);
            ui.label(ui::strong("No project open", ui::size::TITLE));
            ui.add_space(space::XS);
            ui.label(ui::hint("Projects and data import come in the next version."));
        });
    }

    fn settings_dialog(&mut self, ctx: &egui::Context) {
        let mut open = true;
        ui::window(ctx, "settings", "Settings", egui::Id::unique("settings")).open(&mut open).resizable(false).default_width(ui::width::MODAL_LG).show(ctx, |ui| {
            ui.set_width(ui::width::MODAL_LG);
            let mut theme = self.settings.theme;
            let changed = ui::setting_row(ui, "Theme", None, |ui| ui::segmented(ui, "Theme", &mut theme, &[(Theme::System, "System"), (Theme::Light, "Light"), (Theme::Dark, "Dark")]));
            if changed {
                self.ask("set_theme", json!({ "theme": theme }));
            }
            let mut join = self.settings.ai_may_join;
            let about = "AI apps you have connected can always open a Mimamsa window of their own. With this on, they can also use the windows you opened, and see what is in them.";
            if ui::setting_toggle(ui, &mut join, "Let AI use windows I open", Some(about)) {
                self.let_ai_join(join);
            }
            self.connecting(ui);
        });
        if !open {
            self.ask("close_dialog", json!({}));
        }
    }

    /// Only a person decides this: it is what lets AI into their windows.
    fn let_ai_join(&mut self, join: bool) {
        if self.ai.pressing {
            self.problem = Some("Only a person can change whether AI may use windows they open.".into());
            return;
        }
        self.settings.ai_may_join = join;
        if let Err(problem) = self.save_settings() {
            self.problem = Some(problem);
        }
    }

    fn connecting(&mut self, ui: &mut egui::Ui) {
        ui::section_title(ui, "Connect an AI app", None, |_| {});
        ui::segmented(ui, "AI app", &mut self.connect, &[(Connect::ClaudeCode, "Claude Code"), (Connect::Others, "Other apps")]);
        ui.add_space(space::S);
        let program = std::env::current_exe().map_or_else(|_| "mimamsa".into(), |p| p.display().to_string());
        let (how, text) = match self.connect {
            Connect::ClaudeCode => ("Run this once in a terminal:", format!("claude mcp add mimamsa -- {} mcp", quoted(&program))),
            Connect::Others => {
                ("Add this to the app's MCP settings:", serde_json::to_string_pretty(&json!({ "mcpServers": { "mimamsa": { "command": program, "args": ["mcp"] } } })).unwrap_or_default())
            }
        };
        ui.label(how);
        ui::copy_block(ui, "these instructions", &text);
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        let mut open = true;
        ui::window(ctx, "info", "About Mimamsa", egui::Id::unique("about")).open(&mut open).resizable(false).default_width(ui::width::MODAL_SM).show(ctx, |ui| {
            ui.set_width(ui::width::MODAL_SM);
            ui.label(ui::strong(format!("Mimamsa {}", env!("CARGO_PKG_VERSION")), ui::size::TITLE));
            ui.label("Statistics for social science, starting with PLS-SEM and CB-SEM.");
            ui.add_space(space::M);
            ui.label("Free software under the GNU General Public License, version 3 or later. It comes with no warranty.");
            ui.add_space(space::M);
            ui.label("Its buttons, windows and lists are adapted from Mapache. The fonts are Inter and JetBrains Mono, and the icons are Lucide's.");
            ui.horizontal(|ui| {
                ui::web_link(ui, "Licence", "https://www.gnu.org/licenses/gpl-3.0.html");
                ui::web_link(ui, "Mapache", "https://github.com/oxcar/mapache");
            });
        });
        if !open {
            self.ask("close_dialog", json!({}));
        }
    }
}

/// A path as a shell takes it.
fn quoted(path: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if path.chars().all(plain) { path.to_string() } else { format!("'{}'", path.replace('\'', r"'\''")) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn paths_survive_a_shell() {
        assert_eq!(super::quoted("/Applications/Mimamsa.app/Contents/MacOS/mimamsa"), "/Applications/Mimamsa.app/Contents/MacOS/mimamsa");
        assert_eq!(super::quoted("/Users/a b/it's"), r"'/Users/a b/it'\''s'");
    }
}
