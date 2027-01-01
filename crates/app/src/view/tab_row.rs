//! The row of open tabs. It always begins with a whole tab, and is moved with
//! the wheel or with the arrows at its end.

use std::sync::Arc;

use egui::{Color32, Event, Galley, MouseWheelUnit, Rect, Sense, Stroke, UiBuilder, Vec2, pos2, vec2};
use mimamsa_ui::{self as ui, space};
use serde_json::json;

use super::results::results_icon;
use crate::app::{App, Front};
use crate::project::Document;

/// How high it is.
const HIGH: f32 = 28.0;
/// The room for its two arrows.
const ARROWS: f32 = 2.0 * ui::ROW + 2.0 * space::S;
/// A tab isn't wider than this, without its cross.
const WIDEST: f32 = 200.0;
/// Once the wheel has been still for so long, the row comes to rest.
const STILL: f64 = 0.12;

/// Where the row stands. Everything is counted from the start of the first tab.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    /// What is at the left edge now.
    at: f32,
    /// What will be there once it has come to rest.
    to: f32,
    /// When somebody last turned the wheel.
    turned: f64,
    front: Option<Front>,
}

/// Where each tab begins, and last where all of them end.
struct Starts(Vec<f32>);

impl Starts {
    fn new(widths: impl Iterator<Item = f32>) -> Self {
        let mut all = vec![0.0];
        for width in widths {
            all.push(all[all.len() - 1] + width);
        }
        Self(all)
    }

    fn end(&self) -> f32 {
        self.0[self.0.len() - 1]
    }

    /// The tabs without the end.
    fn tabs(&self) -> &[f32] {
        &self.0[..(self.0.len() - 1).max(1)]
    }

    /// The first tab from which on `end` is in view, or the last one before it.
    fn until(&self, end: f32, room: f32) -> f32 {
        let before = || self.tabs().iter().copied().filter(|s| *s < end.max(0.1));
        before().find(|s| end - s <= room + 0.5).or_else(|| before().next_back()).unwrap_or(0.0)
    }

    /// As far as it goes: there, the last tab is in view.
    fn farthest(&self, room: f32) -> f32 {
        self.until(self.end(), room)
    }

    fn nearest(&self, at: f32) -> f32 {
        self.tabs().iter().copied().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())).unwrap_or(0.0)
    }

    /// So many tabs further to the right, or to the left if it is below zero.
    fn step(&self, from: f32, by: isize) -> f32 {
        let here = self.tabs().iter().rposition(|s| *s <= from + 0.5).unwrap_or(0);
        // Halfway through a tab, going back means to its own start.
        let back = by < 0 && from - self.tabs()[here] > 0.5;
        self.tabs()[here.saturating_add_signed(by + isize::from(back)).min(self.tabs().len() - 1)]
    }

    /// Where the row has to stand for this tab to be in view.
    fn showing(&self, tab: usize, at: f32, room: f32) -> f32 {
        let (start, end) = (self.0[tab], self.0[tab + 1]);
        if start < at {
            start
        } else if end > at + room + 0.5 {
            self.until(end, room)
        } else {
            at
        }
    }
}

/// A tab before it is drawn.
struct Face {
    this: Front,
    name: String,
    text: Arc<Galley>,
    ink: Color32,
}

impl Face {
    fn wide(&self) -> f32 {
        self.text.size().x + space::M + space::S + ui::ROW
    }
}

impl App {
    pub(super) fn tab_row(&mut self, ui: &mut egui::Ui, document: &Document) {
        let front = self.front;
        let one = |tab: &Front| match tab {
            Front::Data(id) => document.get(*id).map(|d| (d.name.clone(), if d.is_matrix() { "grid-3x3" } else { "table-2" })),
            Front::Model(id) => document.model(*id).map(|m| (m.name.clone(), "waypoints")),
            Front::Results(id) => document.result(*id).map(|r| (r.name.clone(), results_icon(r))),
        };
        let face = |this: &Front| {
            let (name, icon) = one(this)?;
            let ink = if front == Some(*this) { ui::color::ink_primary(ui) } else { ui::color::ink_secondary(ui) };
            let mut job = egui::text::LayoutJob::simple_singleline(ui::icons::with(icon, &name), egui::FontId::proportional(ui::size::LABEL), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(WIDEST);
            Some(Face { this: *this, name, text: ui.fonts_mut(|f| f.layout_job(job)), ink })
        };
        let faces: Vec<Face> = self.row.iter().filter_map(face).collect();
        let starts = Starts::new(faces.iter().map(Face::wide));

        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, ui::color::surface_window(ui));
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, ui.visuals().widgets.noninteractive.bg_stroke);
        let more = starts.end() > bar.width() + 0.5;
        let room = if more { bar.with_max_x((bar.right() - ARROWS).max(bar.left())) } else { bar };

        let id = ui.scope_id().with("tab row");
        let mut place = ui.data(|d| d.get_temp::<Place>(id)).unwrap_or_default();
        // What just came to the front comes into view.
        if place.front != front {
            place.front = front;
            if let Some(tab) = faces.iter().position(|f| Some(f.this) == front) {
                place.to = starts.showing(tab, place.to, room.width());
            }
        }
        if more {
            self.turn_tabs(ui, bar, room, &starts, &mut place);
        }
        place.settle(ui, &starts, room.width());

        let shift = vec2(-place.at.round(), 0.0);
        let mut inner = ui.new_child(UiBuilder::new().id_salt("tabs").max_rect(room));
        inner.set_clip_rect(room.intersect(ui.clip_rect()));
        for (at, face) in faces.iter().enumerate() {
            let (open, close, what) = match face.this {
                Front::Data(_) => ("open_data", "close_data", "data"),
                Front::Model(_) => ("open_model", "close_model", "model"),
                Front::Results(_) => ("open_results", "close_results", "results"),
            };
            let rect = Rect::from_min_size(pos2(bar.left() + starts.0[at], bar.top()), vec2(face.wide(), HIGH)).translate(shift);
            let on = front == Some(face.this);
            let (shown, closed) = tab(&mut inner, face, rect, on);
            if shown.gained_focus() {
                // Reached with the keyboard.
                place.to = starts.showing(at, place.to, room.width());
                ui.ctx().request_repaint();
            }
            if closed || shown.middle_clicked() {
                self.ask(close, json!({ what: face.name }));
            } else if shown.clicked() && !on {
                self.ask(open, json!({ what: face.name }));
            }
        }
        ui.data_mut(|d| d.insert_temp(id, place));
    }

    /// The wheel over the row, and the arrows at its end.
    fn turn_tabs(&mut self, ui: &mut egui::Ui, bar: Rect, room: Rect, starts: &Starts, place: &mut Place) {
        if ui.rect_contains_pointer(bar) {
            let (now, turns) = ui.input(|i| {
                let turn = |e: &Event| match e {
                    Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.command => Some((*unit, if delta.x == 0.0 { delta.y } else { delta.x })),
                    _ => None,
                };
                (i.time, i.events.iter().filter_map(turn).collect::<Vec<_>>())
            });
            for (unit, by) in turns {
                if unit == MouseWheelUnit::Point {
                    // The tabs stay below the fingers.
                    place.at = (place.at - by).clamp(0.0, starts.farthest(room.width()));
                    (place.to, place.turned) = (place.at, now);
                } else if by != 0.0 {
                    place.to = starts.step(place.to, if by < 0.0 { 1 } else { -1 });
                }
            }
        }
        let arrows = Rect::from_min_max(pos2(room.right(), bar.top()), bar.max);
        ui.painter().vline(arrows.left(), arrows.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
        let mut side = ui.new_child(UiBuilder::new().id_salt("arrows").max_rect(arrows.shrink2(vec2(space::S, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        side.spacing_mut().item_spacing = Vec2::ZERO;
        let farthest = starts.farthest(room.width());
        for (icon, name, by, on) in [("chevron-left", "Tabs further left", -1, place.to > 0.5), ("chevron-right", "Tabs further right", 1, place.to < farthest - 0.5)] {
            if ui::row_icon_if(&mut side, on, icon, name).clicked() {
                place.to = starts.step(place.to, by);
            }
        }
    }
}

impl Place {
    /// Goes on towards where the row is to stand: at the start of a tab.
    fn settle(&mut self, ui: &egui::Ui, starts: &Starts, room: f32) {
        let (now, passed) = ui.input(|i| (i.time, i.stable_dt.min(0.1)));
        let farthest = starts.farthest(room);
        (self.at, self.to) = (self.at.min(farthest), self.to.min(farthest));
        let still = now - self.turned;
        if still < STILL {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(STILL - still + 0.01));
            return;
        }
        self.to = starts.nearest(self.to);
        let left = self.to - self.at;
        // Nothing glides while AI looks.
        if left.abs() < 0.5 || ui.style().animation_time == 0.0 {
            self.at = self.to;
        } else {
            self.at += left * (1.0 - (-passed * 25.0).exp());
            ui.ctx().request_repaint();
        }
    }
}

/// A tab, and whether its cross was pressed.
fn tab(ui: &mut egui::Ui, face: &Face, rect: Rect, on: bool) -> (egui::Response, bool) {
    let r = ui.allocate_rect(rect, Sense::click());
    ui::names::name_choice(&r, on, &face.name);
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    if on {
        ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
        ui.painter().hline(rect.x_range(), rect.top() + 1.0, Stroke::new(2.0, ui::color::accent_indicator(ui)));
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 0.0, ui::color::row_hover(ui));
    }
    ui.painter().vline(rect.right() - 0.5, rect.y_range(), line);
    ui.painter().galley(pos2(rect.left() + space::M, rect.center().y - face.text.size().y / 2.0), face.text.clone(), face.ink);
    let cross = Rect::from_center_size(pos2(rect.right() - ui::ROW / 2.0, rect.center().y), Vec2::splat(18.0));
    let close = ui.interact(cross, r.id.with("close"), Sense::click());
    let close = ui::names::named(close, &format!("Close {}", face.name));
    if on || r.hovered() || close.hovered() || close.has_focus() {
        if close.hovered() {
            ui.painter().rect_filled(cross, ui::radius::S, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        ui.painter().text(cross.center(), egui::Align2::CENTER_CENTER, ui::icons::icon("x"), egui::FontId::proportional(ui::size::SMALL), face.ink);
    }
    let closed = close.clicked();
    // Its whole name, if that can't be read.
    let cut = face.text.elided || rect.right() > ui.clip_rect().right() + 0.5;
    (if cut { r.on_hover_text(&face.name) } else { r }, closed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tabs of 100, 150, 120 and 80 points.
    fn starts() -> Starts {
        Starts::new([100.0, 150.0, 120.0, 80.0].into_iter())
    }

    #[test]
    fn the_row_stands_at_the_start_of_a_tab() {
        let s = starts();
        assert_eq!((s.end(), s.farthest(450.0), s.farthest(449.0), s.farthest(349.0)), (450.0, 0.0, 100.0, 250.0));
        assert_eq!(s.farthest(10.0), 370.0, "a tab that is wider than the room still begins at the edge");
        assert_eq!((s.nearest(40.0), s.nearest(60.0), s.nearest(999.0)), (0.0, 100.0, 370.0));
        assert_eq!((s.step(0.0, 1), s.step(0.0, -1), s.step(370.0, 1), s.step(250.0, -1), s.step(180.0, -1)), (100.0, 0.0, 370.0, 100.0, 100.0));
        let none = Starts::new(std::iter::empty());
        assert_eq!((none.end(), none.farthest(100.0), none.nearest(5.0), none.step(0.0, 1)), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn a_tab_comes_into_view_as_a_whole() {
        let s = starts();
        assert_eq!(s.showing(0, 250.0, 200.0), 0.0);
        assert_eq!(s.showing(1, 100.0, 200.0), 100.0, "nothing moves if it is there already");
        assert_eq!(s.showing(3, 0.0, 200.0), 250.0);
        assert_eq!(s.showing(1, 0.0, 50.0), 100.0);
    }
}
