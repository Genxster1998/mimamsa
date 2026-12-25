use egui::{RichText, Stroke};

use super::tokens::{MARGIN, ROW, Status, color, hint, radius, size, stroke, strong};

fn status_icon(status: Status) -> &'static str {
    match status {
        Status::Info => "info",
        Status::Good => "circle-check",
        Status::Warning => "triangle-alert",
        Status::Error => "circle-x",
    }
}

pub fn notice(ui: &mut egui::Ui, status: Status, text: &str) -> egui::Response {
    beside_icon(ui, status, |s| RichText::new(s), text)
}

pub fn notice_small(ui: &mut egui::Ui, status: Status, text: &str) -> egui::Response {
    beside_icon(ui, status, |s| RichText::new(s).size(super::tokens::size::SMALL), text)
}

/// Text that wraps next to its icon and not below it.
fn beside_icon(ui: &mut egui::Ui, status: Status, style: impl Fn(&str) -> RichText, text: &str) -> egui::Response {
    let ink = color::status_ink(ui, status);
    ui.horizontal_top(|ui| {
        ui.add(egui::Label::new(style(&crate::icons::icon(status_icon(status))).color(ink)).selectable(false));
        ui.vertical(|ui| ui.add(egui::Label::new(style(text).color(ink)).wrap())).inner
    })
    .inner
}

pub fn notice_with(ui: &mut egui::Ui, status: Status, text: &str, actions: impl FnOnce(&mut egui::Ui)) {
    let ink = color::status_ink(ui, status);
    let label = crate::icons::with(status_icon(status), text);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(label).color(ink));
        actions(ui);
    });
}

pub fn alert_card<R>(ui: &mut egui::Ui, status: Status, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ink = color::status_ink(ui, status);
    let fill = color::status_fill(ui, status);
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(stroke::HAIRLINE, ink))
        .corner_radius(radius::L)
        .inner_margin(MARGIN)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn loading_row(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(hint(text));
    });
}

pub fn legend(ui: &mut egui::Ui, items: impl IntoIterator<Item = (egui::Color32, String)>) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        legend_lines(ui, items);
    });
}

fn legend_lines(ui: &mut egui::Ui, items: impl IntoIterator<Item = (egui::Color32, String)>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::new(super::tokens::space::S, super::tokens::space::XS);
        let font = egui::FontId::proportional(size::SMALL);
        let ink = ui.visuals().weak_text_color();
        for (c, label) in items {
            let mut job = egui::text::LayoutJob::default();
            job.append("■", 0.0, egui::TextFormat::simple(font.clone(), c));
            job.append(&label, super::tokens::space::XS, egui::TextFormat::simple(font.clone(), ink));
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
        }
    });
}

pub fn empty_state(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.add(egui::Label::new(hint(text)).wrap())
}

pub trait ResponseExt {
    fn with_tip(self, title: impl Into<String>, description: impl Into<String>) -> Self;
    fn with_disabled_tip(self, reason: impl Into<String>) -> Self;
}

impl ResponseExt for egui::Response {
    fn with_tip(self, title: impl Into<String>, description: impl Into<String>) -> Self {
        let title = title.into();
        let description = description.into();
        self.on_hover_ui(move |ui| {
            ui.set_max_width(ROW * 14.0);
            ui.label(strong(&title, size::BODY));
            if !description.is_empty() {
                ui.label(hint(&description));
            }
        })
    }

    fn with_disabled_tip(self, reason: impl Into<String>) -> Self {
        self.on_disabled_hover_text(reason.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_widgets_render_without_panicking() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            notice_with(ui, Status::Error, "Failed", |ui| {
                let _ = ui.small_button("Retry");
            });
            alert_card(ui, Status::Warning, |ui| {
                loading_row(ui, "Loading");
                empty_state(ui, "Nothing yet");
            });
        });
        out.textures_delta.clear();
    }
}
