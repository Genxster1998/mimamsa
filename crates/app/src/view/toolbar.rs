//! The bar on top: icons for what is done most, and the search in the middle.

use egui::ViewportCommand;
use mimamsa_ui::{self as ui, control::BTN_TOOLBAR, space};

use super::actions::{Action, LEFT, MODEL_TOOLBAR, RESULTS_TOOLBAR, RIGHT, TOOLBAR};
use crate::app::{App, Front};

/// The room for a Mac window's own buttons.
const LIGHTS: f32 = 72.0;
const GAP: f32 = space::XS;
const SEARCH: std::ops::RangeInclusive<f32> = 120.0..=380.0;

impl App {
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let frame = ui::top_bar_frame(ui.style()).inner_margin(egui::Margin::symmetric(space::M as i8, space::S as i8));
        egui::Panel::top("toolbar").frame(frame).show(ui, |ui| {
            let lights = self.in_title_bar && !ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
            if self.in_title_bar {
                title_bar(ui);
            }
            ui.horizontal(|ui| {
                ui.set_min_height(BTN_TOOLBAR);
                ui.spacing_mut().item_spacing.x = GAP;
                if lights {
                    ui.add_space(LIGHTS);
                }
                // What doesn't fit goes into a menu.
                let one = BTN_TOOLBAR + GAP;
                let mut room = ui.available_width() - 2.0 * one - SEARCH.start() - 2.0 * space::L;
                let mut hidden: Vec<&'static Action> = Vec::new();
                let groups = match self.front {
                    Some(Front::Model(_)) => MODEL_TOOLBAR,
                    Some(Front::Results(_)) => RESULTS_TOOLBAR,
                    _ => TOOLBAR,
                };
                for (i, group) in groups.iter().enumerate() {
                    let width = group.len() as f32 * one + if i > 0 { space::L + GAP } else { 0.0 };
                    let menu = if i + 1 < groups.len() { one } else { 0.0 };
                    if !hidden.is_empty() || room < width + menu {
                        hidden.extend(*group);
                        continue;
                    }
                    room -= width;
                    if i > 0 {
                        ui::bar_line(ui);
                    }
                    for action in *group {
                        self.tool(ui, action);
                    }
                }
                if !hidden.is_empty() {
                    let button = egui::Button::new(egui::RichText::new(ui::icons::icon("ellipsis")).size(ui::size::ICON)).frame_when_inactive(false).min_size(egui::Vec2::splat(BTN_TOOLBAR));
                    let menu = ui::menu_with(ui, button, false, |ui| self.menu(ui, &hidden));
                    ui::names::named(menu.response, "More");
                }
                let middle = ui.ctx().content_rect().center().x;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.tool(ui, &RIGHT);
                    self.tool(ui, &LEFT);
                    let room = ui.available_rect_before_wrap().shrink2(egui::vec2(space::M, 0.0));
                    let width = room.width().clamp(*SEARCH.start(), *SEARCH.end()).min(room.width());
                    let left = (middle - width / 2.0).clamp(room.left(), (room.right() - width).max(room.left()));
                    let at = egui::Rect::from_min_size(egui::pos2(left, room.top()), egui::vec2(width, room.height()));
                    let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("search").max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    self.search(&mut inner);
                });
            });
        });
    }

    /// A button for an action.
    pub(super) fn tool(&mut self, ui: &mut egui::Ui, action: &'static Action) -> egui::Response {
        let lacks = self.lacks(action);
        if !action.opens.is_empty() {
            let button = egui::Button::new(egui::RichText::new(ui::icons::icon(action.icon)).size(ui::size::ICON)).frame_when_inactive(false).min_size(egui::Vec2::splat(BTN_TOOLBAR));
            let menu = ui.add_enabled_ui(lacks.is_none(), |ui| ui::menu_with(ui, button, false, |ui| self.groups_of(ui, action.opens)).response).inner;
            ui::names::name(&menu, action.title);
            return menu.on_hover_text(action.tip(None)).on_disabled_hover_text(action.tip(lacks));
        }
        let r = ui::toolbar_item(ui, lacks.is_none(), action.icon, action.title, &action.tip(lacks), action.is_on(self));
        if r.clicked() {
            self.press(action);
        }
        r
    }
}

/// Lets a person move the window by the toolbar, as by any title bar.
fn title_bar(ui: &mut egui::Ui) {
    let bar = ui.max_rect().expand2(egui::vec2(space::M, space::S));
    // It is no control: neither the keyboard nor AI needs to find it.
    let r = ui.interact(bar, ui.scope_id().with("title bar"), egui::Sense::CLICK | egui::Sense::DRAG);
    ui::names::said_already(ui, &r);
    if r.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if r.double_clicked() {
        let large = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!large));
    }
}
