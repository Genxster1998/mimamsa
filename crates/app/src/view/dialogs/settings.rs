//! The pop-up windows for settings and about the app.

use mimamsa_ui::{self as ui, space};
use serde_json::json;

use super::Pick;
use crate::app::{App, Dialog};
use crate::settings::{Theme, shortened};

/// Which AI app the instructions are for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Connect {
    #[default]
    ClaudeCode,
    Others,
}

impl App {
    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context) {
        self.sheet(ctx, Dialog::Settings, "settings", "Settings", ui::width::MODAL_LG, |app, ui| {
            let mut theme = app.settings.theme;
            let changed = ui::setting_row(ui, "Theme", None, |ui| ui::segmented(ui, "Theme", &mut theme, &[(Theme::System, "System"), (Theme::Light, "Light"), (Theme::Dark, "Dark")]));
            if changed {
                app.ask("set_theme", json!({ "theme": theme }));
            }
            let folder = app.projects_folder();
            ui::setting_row(ui, "Projects folder", Some("Each project is a folder in it. Projects that are elsewhere aren't moved."), |ui| {
                if ui.button("Choose…").clicked() {
                    app.browse(Pick::Projects);
                }
                if app.settings.projects.is_some() && ui::row_icon(ui, "undo-2", "Go back to the usual folder").clicked() {
                    app.ask("set_projects_folder", json!({}));
                }
                let whole = shortened(&folder);
                ui.label(end_of(&whole, 40)).on_hover_text(whole);
            });
            let mut join = app.settings.ai_may_join;
            let about = "AI apps you have connected can always open a Mimamsa window of their own. With this on, they can also use the windows you opened, and see what is in them.";
            if ui::setting_toggle(ui, &mut join, "Let AI use windows I open", Some(about)) {
                app.let_ai_join(join);
            }
            app.connecting(ui);
        });
    }

    /// Only a person decides this: it is what lets AI into their windows.
    fn let_ai_join(&mut self, join: bool) {
        if self.ai.pressing {
            self.report("Only a person can change whether AI may use windows they open.".into());
            return;
        }
        self.settings.ai_may_join = join;
        if let Err(problem) = self.save_settings() {
            self.report(problem);
        }
    }

    fn connecting(&mut self, ui: &mut egui::Ui) {
        ui::section_title(ui, "Connect an AI app", None, |_| {});
        ui::segmented(ui, "AI app", &mut self.drafts.connect, &[(Connect::ClaudeCode, "Claude Code"), (Connect::Others, "Other apps")]);
        ui.add_space(space::S);
        let program = std::env::current_exe().map_or_else(|_| "mimamsa".into(), |p| p.display().to_string());
        let (how, text) = match self.drafts.connect {
            Connect::ClaudeCode => ("Run this once in a terminal:", format!("claude mcp add mimamsa -- {} mcp", quoted(&program))),
            Connect::Others => {
                ("Add this to the app's MCP settings:", serde_json::to_string_pretty(&json!({ "mcpServers": { "mimamsa": { "command": program, "args": ["mcp"] } } })).unwrap_or_default())
            }
        };
        ui.label(how);
        ui::copy_block(ui, "these instructions", &text);
    }

    pub(super) fn about_dialog(&mut self, ctx: &egui::Context) {
        self.sheet(ctx, Dialog::About, "info", "About Mimamsa", ui::width::MODAL_SM, |_, ui| {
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
    }
}

/// The end of a long path, which says the most about it.
fn end_of(path: &str, longest: usize) -> String {
    let all = path.chars().count();
    if all <= longest { path.to_string() } else { ['…'].into_iter().chain(path.chars().skip(all + 1 - longest)).collect() }
}

/// A path as a shell takes it.
fn quoted(path: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if path.chars().all(plain) { path.to_string() } else { format!("'{}'", path.replace('\'', r"'\''")) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_paths_keep_their_end() {
        assert_eq!(super::end_of("~/Mimamsa", 9), "~/Mimamsa");
        assert_eq!(super::end_of("/Volumes/Größe/Mimamsa", 13), "…röße/Mimamsa");
    }

    #[test]
    fn paths_survive_a_shell() {
        assert_eq!(super::quoted("/Applications/Mimamsa.app/Contents/MacOS/mimamsa"), "/Applications/Mimamsa.app/Contents/MacOS/mimamsa");
        assert_eq!(super::quoted("/Users/a b/it's"), r"'/Users/a b/it'\''s'");
    }
}
