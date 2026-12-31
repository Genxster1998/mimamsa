use egui::{FontId, Stroke};

use super::tokens::{ROW, ROW_RADIUS, color, size, space, stroke};

#[derive(Clone, Copy)]
pub struct RowOpts {
    pub height: f32,
    pub width: Option<f32>,
    pub selected: bool,
    pub soft: bool,
    pub draggable: bool,
    pub flash: f32,
}

impl RowOpts {
    pub fn new(height: f32) -> Self {
        Self { height, width: None, selected: false, soft: false, draggable: false, flash: 0.0 }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn soft(mut self, soft: bool) -> Self {
        self.soft = soft;
        self
    }

    pub fn draggable(mut self, draggable: bool) -> Self {
        self.draggable = draggable;
        self
    }

    pub fn flash(mut self, flash: f32) -> Self {
        self.flash = flash.clamp(0.0, 1.0);
        self
    }
}

pub fn row_with(ui: &mut egui::Ui, opts: RowOpts) -> (egui::Rect, egui::Response) {
    let w = opts.width.unwrap_or_else(|| ui.available_width());
    let sense = if opts.draggable { egui::Sense::click_and_drag() } else { egui::Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, opts.height), sense);
    let v = ui.visuals();
    if opts.selected {
        if opts.soft {
            ui.painter().rect_filled(rect, ROW_RADIUS, color::accent_soft(ui));
        } else {
            ui.painter().rect(rect, ROW_RADIUS, color::accent_fill(ui), color::accent_edge(ui), egui::StrokeKind::Inside);
        }
    } else if opts.flash > 0.0 {
        ui.painter().rect_filled(rect, ROW_RADIUS, color::accent_indicator(ui).gamma_multiply(0.25 * opts.flash));
    } else if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, ROW_RADIUS, v.widgets.hovered.weak_bg_fill);
    }
    (rect, resp)
}

pub fn row(ui: &mut egui::Ui, h: f32, selected: bool) -> (egui::Rect, egui::Response) {
    row_with(ui, RowOpts::new(h).selected(selected))
}

pub fn row_sized(ui: &mut egui::Ui, size: egui::Vec2, selected: bool, soft: bool) -> (egui::Rect, egui::Response) {
    row_with(ui, RowOpts::new(size.y).width(size.x).selected(selected).soft(soft))
}

pub fn list_row(ui: &mut egui::Ui, selected: bool, text: &str, weak: bool) -> egui::Response {
    list_row_note(ui, selected, text, "", weak)
}

pub fn list_row_note(ui: &mut egui::Ui, selected: bool, text: &str, note: &str, weak: bool) -> egui::Response {
    list_row_actions(ui, selected, text, note, weak, &[]).0
}

pub fn list_row_actions(ui: &mut egui::Ui, selected: bool, text: &str, note: &str, weak: bool, icons: &[(&str, &str)]) -> (egui::Response, Vec<egui::Response>) {
    let (rect, resp) = row(ui, ROW, selected);
    crate::names::name_choice(&resp, selected, text);
    let icons = if ui.rect_contains_pointer(rect) { icons } else { &[] };
    let room = icons.len() as f32 * ROW;
    let v = ui.visuals();
    let color = if selected {
        v.selection.stroke.color
    } else if weak {
        v.weak_text_color()
    } else {
        v.text_color()
    };
    let font = FontId::proportional(size::BODY);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font.clone(), color);
    if !note.is_empty() {
        job.append(&format!(" · {note}"), 0.0, egui::TextFormat::simple(font, v.weak_text_color()));
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 2.0 * space::M - room);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let pos = egui::pos2(rect.left() + space::M, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, color);
    let mut out = Vec::new();
    for (i, (icon, name)) in icons.iter().enumerate() {
        let at = egui::Rect::from_min_size(egui::pos2(rect.right() - room + i as f32 * ROW, rect.top()), egui::vec2(ROW, rect.height()));
        let r = ui.put(at, egui::Button::new(crate::icons::icon(icon)).frame(true).frame_when_inactive(false));
        out.push(crate::names::named(r, &format!("{name}: {text}")));
    }
    (resp, out)
}

/// How a row of [`icon_row`] looks.
#[derive(Clone, Copy, Default)]
pub struct IconRow<'a> {
    pub icon: &'a str,
    pub text: &'a str,
    /// Stands at the right end, less visible.
    pub note: &'a str,
    pub selected: bool,
    pub weak: bool,
    /// How many steps it is moved to the right.
    pub depth: usize,
    /// It can be dragged somewhere else.
    pub drags: bool,
}

/// A low row with a picture in front, for long lists.
pub fn icon_row(ui: &mut egui::Ui, look: IconRow) -> egui::Response {
    let (rect, resp) = row_with(ui, RowOpts::new(crate::grid::GRID_ROW).selected(look.selected).soft(true).draggable(look.drags));
    crate::names::name_choice(&resp, look.selected, look.text);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let (plain, weak) = (color::ink_primary(ui), color::ink_secondary(ui));
    let ink = if look.weak { weak } else { plain };
    let mut left = rect.left() + space::S + look.depth as f32 * space::L;
    if !look.icon.is_empty() {
        let at = egui::pos2(left + size::ROW_ICON / 2.0 + 1.0, rect.center().y);
        ui.painter().text(at, egui::Align2::CENTER_CENTER, crate::icons::icon(look.icon), FontId::proportional(size::ROW_ICON), weak);
        left += size::ROW_ICON + space::S + space::XS;
    }
    let mut right = rect.right() - space::S;
    let within = |text: &str, font: f32, ink: egui::Color32, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(font), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let mut cut = false;
    if !look.note.is_empty() {
        // The name matters more than the note, which gets what the name leaves
        // it, but at least a third.
        let room = right - left;
        let name = within(look.text, size::BODY, ink, room).size().x;
        let note = within(look.note, size::SMALL, weak, (room - name - space::M).max(room / 3.0));
        cut = note.elided;
        right -= note.size().x;
        ui.painter().galley(egui::pos2(right, rect.center().y - note.size().y / 2.0), note, weak);
        right -= space::M;
    }
    let text = within(look.text, size::BODY, ink, right - left);
    cut |= text.elided;
    ui.painter().galley(egui::pos2(left, rect.center().y - text.size().y / 2.0), text, ink);
    match cut {
        true if look.note.is_empty() => resp.on_hover_text(look.text),
        true => resp.on_hover_text(format!("{}\n{}", look.text, look.note)),
        false => resp,
    }
}

pub fn drop_line(ui: &egui::Ui, x_range: egui::Rangef, y: f32) {
    let accent = color::accent_indicator(ui);
    ui.painter().hline(x_range, y, Stroke::new(stroke::STRONG, accent));
    ui.painter().circle_filled(egui::pos2(x_range.min + 4.0, y), 4.0, accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_with_supports_draggable_and_flash() {
        let ctx = egui::Context::default();
        let mut rect = egui::Rect::NOTHING;
        let mut draggable_sense = false;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let (r, resp) = row_with(ui, RowOpts::new(ROW).width(200.0).draggable(true).flash(0.5));
            rect = r;
            draggable_sense = resp.sense.senses_drag();
        });
        out.textures_delta.clear();
        assert_eq!(rect.height(), ROW);
        assert_eq!(rect.width(), 200.0);
        assert!(draggable_sense);
    }
}
