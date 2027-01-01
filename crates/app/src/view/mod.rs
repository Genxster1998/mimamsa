//! What the window shows: a toolbar on top, a strip of icons with a sidebar on
//! the left, another sidebar on the right, a status bar at the bottom, and the
//! open data or model in the middle.

pub(crate) mod actions;
mod canvas;
mod details;
mod dialogs;
mod fields;
mod models;
mod moves;
mod pages;
mod parts;
mod results;
mod search;
mod sidebar;
mod start;
mod status;
mod tab_row;
mod toolbar;

use mimamsa_ui::{self as ui, space};
use serde_json::json;

use crate::app::App;
use crate::settings::{Settings, Side};

pub(crate) use dialogs::Drafts;

/// The least room for the strip and what is in the middle, next to two sidebars.
const NARROWEST: f32 = 400.0;

impl App {
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui::escape_on_top(&ctx, true);
        self.keys(&ctx);
        self.toolbar(ui);
        self.status(ui);
        self.strip(ui);
        self.left(ui);
        self.right(ui);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ui.visuals().panel_fill)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.message_bar(ui);
            self.middle(ui);
        });
        self.dialogs(&ctx);
        self.dropped(&ctx);
        self.carried(&ctx);
        if let Some(folds) = ui::take_folds() {
            self.settings.folds = folds;
            self.write_settings();
        }
        self.run_asked();
    }

    /// Something went wrong, or there is something to know.
    fn message_bar(&mut self, ui: &mut egui::Ui) {
        let Some(message) = self.message.clone() else { return };
        egui::Frame::new().fill(ui::color::status_fill(ui, message.status)).inner_margin(egui::Margin::symmetric(space::M as i8, space::S as i8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                if ui::row_icon(ui, "x", "Dismiss").clicked() {
                    self.ask("dismiss_message", json!({}));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| ui::notice(ui, message.status, &message.text));
            });
        });
    }

    /// Files that are dropped on the window are imported.
    fn dropped(&mut self, ctx: &egui::Context) {
        let (hovering, files) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>()));
        self.import_files(files);
        if hovering {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            let room = ctx.content_rect();
            painter.rect_filled(room, 0.0, egui::Color32::from_black_alpha(140));
            let font = egui::FontId::proportional(ui::size::TITLE);
            painter.text(room.center(), egui::Align2::CENTER_CENTER, ui::icons::with("file-down", "Drop to import"), font, egui::Color32::WHITE);
        }
    }

    /// Which sidebars are shown, the left one first. A narrow window only has
    /// room for one of them: the one that was opened last.
    /// The right one has nothing to say while nothing is open.
    pub(crate) fn sides(&self) -> [bool; 2] {
        let (left, right) = (self.settings.left, self.settings.right);
        let middle = self.ctx.content_rect().width() - left.width - right.width;
        match [left.open, right.open && self.front.is_some()] {
            [true, true] if middle < NARROWEST => [!self.right_first, self.right_first],
            sides => sides,
        }
    }

    /// Opens or folds away the sidebars. What isn't said stays as it looks now.
    pub(crate) fn show_sides(&mut self, left: Option<bool>, right: Option<bool>) {
        let mut now = self.sides();
        if self.front.is_none() {
            now[1] = self.settings.right.open;
        }
        (self.settings.left.open, self.settings.right.open) = (left.unwrap_or(now[0]), right.unwrap_or(now[1]));
        if left == Some(true) || right == Some(true) {
            self.right_first = right == Some(true);
        }
        self.write_settings();
    }

    /// Remembers a sidebar's new width, once the person lets go of its edge.
    fn widened(&mut self, ctx: &egui::Context, side: fn(&mut Settings) -> &mut Side, width: f32) {
        let side = side(&mut self.settings);
        if (side.width - width).abs() > 0.5 && !ctx.input(|i| i.pointer.any_down()) {
            side.width = width;
            self.write_settings();
        }
    }
}

/// A sidebar's frame: little room lost at its edges.
fn side_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(space::S as i8 + 2, space::S as i8))
}

/// The name of what a sidebar shows, with a few buttons at its end. Those are
/// drawn from the right.
fn title(ui: &mut egui::Ui, icon: &str, text: &str, buttons: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), ui::ROW), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_min_size(egui::vec2(ui.available_width(), ui::ROW));
        ui.spacing_mut().item_spacing.x = space::S;
        buttons(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(space::S);
            let shown = if icon.is_empty() { text.to_string() } else { ui::icons::with(icon, text) };
            ui.add(egui::Label::new(ui::strong(shown, ui::size::BODY)).truncate());
        });
    });
}

/// How likely something is by chance, as such numbers are usually given.
fn chance(value: Option<f64>) -> String {
    match value {
        Some(p) if p < 0.001 => "<0.001".into(),
        p => three(p),
    }
}

/// The lowest or highest answer. Few of those need more than three decimals.
fn end(value: Option<f64>) -> String {
    if value.is_some_and(|v| v.fract() != 0.0) { three(value) } else { plain(value) }
}

/// A number with three decimals, as statistics are shown.
fn three(value: Option<f64>) -> String {
    match value {
        None => String::new(),
        Some(v) if v != 0.0 && !(5e-4..1e9).contains(&v.abs()) => format!("{v:.2e}"),
        Some(v) => format!("{v:.3}"),
    }
}

/// Skewness and kurtosis, which mean nothing beyond the third digit.
fn bend(value: Option<f64>) -> String {
    value.map_or_else(String::new, |v| format!("{:.3}", if v.abs() < 5e-4 { 0.0 } else { v }))
}

/// A value from the data.
fn plain(value: Option<f64>) -> String {
    value.map_or_else(String::new, mimamsa_data::short)
}

/// How much of a whole, in percent.
fn percent(some: usize, all: usize) -> String {
    if all == 0 { String::new() } else { format!("{:.1}%", some as f64 * 100.0 / all as f64) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!((three(Some(4.5)), three(Some(-0.123_45)), three(None)), ("4.500".into(), "-0.123".into(), String::new()));
        assert_eq!((bend(Some(-4.5e-4)), bend(Some(-0.556)), bend(None)), ("0.000".into(), "-0.556".into(), String::new()));
        assert_eq!((three(Some(0.0)), three(Some(3.2e-7)), three(Some(5.25e12))), ("0.000".into(), "3.20e-7".into(), "5.25e12".into()));
        assert_eq!((chance(Some(0.0004)), chance(Some(0.026)), chance(None)), ("<0.001".into(), "0.026".into(), String::new()));
        assert_eq!((end(Some(7.0)), end(Some(5.0 / 3.0)), end(Some(1234567.0))), ("7".into(), "1.667".into(), "1234567".into()));
        assert_eq!((percent(1, 8), percent(0, 0)), ("12.5%".into(), String::new()));
    }
}
