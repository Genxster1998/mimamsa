use super::state::{is_open, set_open};
use super::tokens::{ROW, ROW_RADIUS, hint, size, space, strong};

pub fn panel_title(ui: &mut egui::Ui, title: impl Into<String>, right: impl FnOnce(&mut egui::Ui)) {
    let title = title.into();
    header(ui, |ui| ui.add(egui::Label::new(strong(title.as_str(), size::TITLE)).truncate()).on_hover_text(&title), None, None, right);
    ui.add_space(space::S);
}

pub fn panel_title_with(ui: &mut egui::Ui, title: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(egui::vec2(w, ROW), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_min_size(egui::vec2(w, ROW));
        right(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), title);
    });
    ui.add_space(space::S);
}

pub fn group_title(ui: &mut egui::Ui, title: impl Into<String>, about: Option<&str>) {
    ui.horizontal(|ui| {
        section_label(ui, &title.into());
        if let Some(a) = about {
            info(ui, a);
        }
    });
    ui.add_space(space::XS);
}

pub fn info(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    let text = text.into();
    let i = egui::RichText::new(crate::icons::icon("info")).size(size::ROW_ICON).color(ui.visuals().weak_text_color());
    let r = ui.add(egui::Label::new(i).sense(egui::Sense::hover()).selectable(false));
    crate::names::say(ui, &r, &text);
    r.on_hover_ui(|ui| {
        ui.set_max_width(ROW * 14.0);
        ui.label(text);
    })
}

pub fn fold(ui: &mut egui::Ui, id: &str, title: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui)) {
    let mut open = is_open(id, false);
    let title: egui::WidgetText = title.into();
    let name = title.text().to_string();
    let line = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::XS;
        let chevron = egui::RichText::new(crate::icons::icon(if open { "chevron-down" } else { "chevron-right" })).size(size::ROW_ICON).weak();
        ui.add(egui::Label::new(chevron).selectable(false));
        let shown = ui.add(egui::Label::new(title).selectable(false));
        crate::names::said_already(ui, &shown);
    });
    let r = ui.interact(line.response.rect, ui.scope_id().with(("fold", id)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    crate::names::name_fold(ui, &r, open, &name);
    if r.clicked() {
        open = !open;
        set_open(id, open);
    }
    if open {
        ui.indent(id, add);
    }
}

pub fn show_more(ui: &mut egui::Ui, id: &str, text: impl Into<String>, open_text: impl Into<String>, add: impl FnOnce(&mut egui::Ui)) {
    let open = is_open(id, false);
    ui.add_space(space::S);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let words = if open { open_text.into() } else { text.into() };
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        if r.hovered() {
            ui.painter().rect_filled(rect, ROW_RADIUS, v.widgets.hovered.weak_bg_fill);
        }
        let edge = rect.shrink(0.5);
        let corners = vec![edge.left_top(), edge.right_top(), edge.right_bottom(), edge.left_bottom(), edge.left_top()];
        ui.painter().extend(egui::Shape::dashed_line(&corners, egui::Stroke::new(1.0, v.widgets.inactive.bg_stroke.color), 4.0, 3.0));
        let ink = if r.hovered() { v.text_color() } else { v.weak_text_color() };
        let chevron = crate::icons::icon(if open { "chevron-up" } else { "chevron-down" });
        let galley = ui.painter().layout_no_wrap(format!("{words}  {chevron}"), egui::FontId::proportional(size::BODY), ink);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    }
    crate::names::name_fold(ui, &r, open, &words);
    let open = if r.clicked() {
        set_open(id, !open);
        !open
    } else {
        open
    };
    if open {
        ui.add_space(space::S);
        add(ui);
    }
}

pub fn more(ui: &mut egui::Ui, id: &str) -> bool {
    let open = is_open(id, false);
    let color = if open { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
    let i = egui::RichText::new(crate::icons::icon("ellipsis")).size(size::ROW_ICON).color(color);
    let tip = if open { "Show less" } else { "Show more" };
    let r = ui.add(egui::Label::new(i).sense(egui::Sense::click()).selectable(false)).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
    crate::names::name_fold(ui, &r, open, tip);
    if r.clicked() {
        set_open(id, !open);
        return !open;
    }
    open
}

pub fn more_text(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.spacing_mut().indent = space::L;
    ui.indent(ui.next_auto_id(), |ui| {
        ui.add(egui::Label::new(hint(text)).wrap());
    });
}

pub fn indent_marked(ui: &mut egui::Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut egui::Ui, &mut Vec<egui::Rect>)) {
    let mut rows = Vec::new();
    let left = ui.indent(id, |ui| {
        add(ui, &mut rows);
        ui.max_rect().left()
    });
    let x = left.inner - 0.5 * ui.spacing().indent;
    for r in rows {
        ui.painter().circle_filled(egui::pos2(x, r.center().y), 3.0, ui.visuals().weak_text_color());
    }
}

pub fn group_gap(ui: &mut egui::Ui) {
    ui.add_space(space::XL + space::S);
}

pub fn section_rule(ui: &mut egui::Ui) {
    let w = 2.0;
    let y = ui.cursor().top() + w / 2.0;
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(w, super::tokens::color::border_default(ui)));
    ui.add_space(w);
}

fn section_text(ui: &egui::Ui, title: &str) -> egui::RichText {
    strong(title.to_uppercase(), size::CAPS).extra_letter_spacing(0.6).color(ui.visuals().strong_text_color())
}

/// Drawn in capitals, and read as it was written.
fn section_label(ui: &mut egui::Ui, title: &str) -> egui::Response {
    let r = ui.add(egui::Label::new(section_text(ui, title)).truncate()).on_hover_text(title);
    crate::names::say(ui, &r, title);
    r
}

pub fn section_title(ui: &mut egui::Ui, title: impl Into<String>, count: Option<usize>, right: impl FnOnce(&mut egui::Ui)) {
    if ui.min_rect().height() > 0.0 {
        ui.add_space(space::M);
    }
    let title = title.into();
    header(ui, |ui| section_label(ui, &title), count, None, right);
}

pub fn section_title_about(ui: &mut egui::Ui, title: impl Into<String>, count: Option<usize>, about: &str, right: impl FnOnce(&mut egui::Ui)) {
    if ui.min_rect().height() > 0.0 {
        ui.add_space(space::M);
    }
    let title = title.into();
    header(ui, |ui| section_label(ui, &title), count, Some(about), right);
}

pub fn section_title_info(ui: &mut egui::Ui, title: impl Into<String>, about: &str) {
    ui.add_space(space::M);
    info_header(ui, title, about);
}

pub fn section_info_after_rule(ui: &mut egui::Ui, title: impl Into<String>, about: &str) {
    group_gap(ui);
    info_header(ui, title, about);
}

fn info_header(ui: &mut egui::Ui, title: impl Into<String>, about: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(ROW);
        section_label(ui, &title.into());
        info(ui, about);
    });
}

pub fn section_after_rule(ui: &mut egui::Ui, title: impl Into<String>, count: Option<usize>, right: impl FnOnce(&mut egui::Ui)) {
    group_gap(ui);
    let title = title.into();
    header(ui, |ui| section_label(ui, &title), count, None, right);
}

pub fn collapsible(ui: &mut egui::Ui, id: &str, title: impl Into<String>, count: Option<usize>, right: impl FnOnce(&mut egui::Ui)) -> bool {
    collapsible_with(ui, id, title, count, true, right)
}

pub fn collapsible_with(ui: &mut egui::Ui, id: &str, title: impl Into<String>, count: Option<usize>, open: bool, right: impl FnOnce(&mut egui::Ui)) -> bool {
    let open = is_open(id, open);
    let title = title.into();
    ui.add_space(space::S);
    let w = ui.available_width();
    let mut clicked = false;
    ui.allocate_ui_with_layout(egui::vec2(w, ROW), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_min_size(egui::vec2(w, ROW));
        if ui.rect_contains_pointer(ui.max_rect()) {
            ui.painter().rect_filled(ui.max_rect(), ROW_RADIUS, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        ui.spacing_mut().item_spacing.x = space::S;
        ui.add_space(space::XS);
        right(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(space::XS);
            let chevron = egui::RichText::new(crate::icons::icon(if open { "chevron-down" } else { "chevron-right" })).size(size::CAPS + 1.0).color(super::tokens::color::ink_tertiary(ui));
            ui.add(egui::Label::new(chevron).selectable(false));
            let text = section_text(ui, &title);
            let shown = ui.add(egui::Label::new(text).truncate().selectable(false));
            crate::names::said_already(ui, &shown);
            if let Some(n) = count {
                ui.add(egui::Label::new(hint(n.to_string())).selectable(false));
            }
            // The whole line opens it, up to the buttons on the right.
            let r = ui.interact(ui.max_rect(), ui.scope_id().with(("collapsible", id)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            crate::names::name_fold(ui, &r, open, &title);
            clicked = r.clicked();
        });
    });
    let open = if clicked {
        set_open(id, !open);
        !open
    } else {
        open
    };
    if open {
        ui.add_space(space::XS);
    }
    open
}

fn header(ui: &mut egui::Ui, title: impl FnOnce(&mut egui::Ui) -> egui::Response, count: Option<usize>, about: Option<&str>, right: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(egui::vec2(w, ROW), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_min_size(egui::vec2(w, ROW));
        right(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            title(ui);
            if let Some(n) = count {
                ui.label(hint(n.to_string()));
            }
            if let Some(about) = about {
                info(ui, about);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_button_and_show_more_keep_their_panels_width() {
        let ctx = egui::Context::default();
        let mut widths = Vec::new();
        for _ in 0..12 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))), ..Default::default() };
            let mut w = 0.0;
            let mut out = ctx.run_ui(input, |ui| {
                w = crate::right_panel("props")
                    .default_size(340.0)
                    .min_size(310.0)
                    .show(ui, |ui| {
                        let title = |ui: &mut egui::Ui| {
                            let chevron = egui::RichText::new(crate::icons::icon("chevron-down")).size(size::ROW_ICON).weak();
                            ui.add(egui::Button::new(strong("A type with a rather long name to cut", size::TITLE)).right_text(chevron).truncate());
                        };
                        panel_title_with(ui, title, |ui| {
                            ui.add(egui::Button::new(crate::icons::icon("history")).min_size(egui::vec2(ROW, ROW)));
                        });
                        show_more(ui, "test.more", "Show 54 more fields", "Hide 54 fields", |ui| {
                            ui.label("A field");
                        });
                    })
                    .response
                    .rect
                    .width();
                egui::CentralPanel::default().show(ui, |_| {});
            });
            out.textures_delta.clear();
            widths.push(w);
        }
        assert!(widths.iter().all(|w| (*w - widths[0]).abs() < 0.5), "the panel's width changed: {widths:?}");
        assert!(widths[0] <= 341.0, "wider than it starts: {widths:?}");
    }
}
