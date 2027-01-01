//! The canvas on which a model is drawn. While something is moved, only the
//! picture changes. Letting go runs one command, so it is one step to undo.

use std::borrow::Cow;

use egui::{Align2, Color32, CursorIcon, FontFamily, FontId, Key, Modifiers, PointerButton, Pos2, Sense, Stroke, vec2};
use mimamsa_data::Variable;
use mimamsa_model::{Ink, Kind, Measurement, Model, Parts, Place, Places, Point, Rect, Shape, light, tip};
use mimamsa_ui::{self as ui, space};
use serde_json::{Value as Json, json};

use super::actions::{ARRANGE, EXPORT_MODEL, FROM_NAMES, HIGHER_ORDER, IMPORT, TOOL_CONSTRUCT};
use super::dialogs::take_keyboard;
use super::moves::{Hit, View, apart, bent, equal, hit, inside, line_up, lined_up, middle, moved, placement, segment};
use crate::app::App;
use crate::board::{Board, Checked, Hand, Named, Tool, Typing, ZOOM};

/// Variables that are dragged from the list to the canvas.
#[derive(Clone, Debug)]
pub(super) struct Carried(pub Vec<String>);

/// How far beside a line, or from lining up, still counts, on the screen.
const NEAR: f32 = 6.0;
/// From dot to dot.
const DOTS: f32 = 24.0;
/// How far an arrow key moves things, and with Shift.
const STEP: [f32; 2] = [1.0, 10.0];
const ARROWS: [(Key, Point); 4] = [(Key::ArrowLeft, Point::new(-1.0, 0.0)), (Key::ArrowRight, Point::new(1.0, 0.0)), (Key::ArrowUp, Point::new(0.0, -1.0)), (Key::ArrowDown, Point::new(0.0, 1.0))];

type Asked = Vec<(&'static str, Json)>;

/// Everything the canvas needs while a frame is drawn.
struct Canvas<'a> {
    name: &'a str,
    model: &'a Model,
    checked: &'a Checked,
    variables: &'a dyn Fn(&str) -> Option<&'a Variable>,
    board: &'a mut Board,
    view: View,
    /// What its buttons and moves ask for.
    asked: Asked,
}

impl App {
    pub(super) fn model_page(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(document) = self.project.as_ref().map(|p| p.document.clone()) else { return };
        let Some(set) = document.model(id) else { return };
        let data = set.data.and_then(|d| document.get(d));
        let checked = self.checked(id);
        let busy = !self.dialogs.is_empty();
        let room = ui.available_rect_before_wrap();
        let bar = zoom_bar(room);
        let Some(board) = self.board_mut() else { return };
        if std::mem::take(&mut board.fit) {
            let view = View::of_all(room, set.model.bounds_with(&set.model.laid_down()));
            (board.zoom, board.centre) = (view.zoom, view.centre);
        }
        let find = |name: &str| data.and_then(|d| d.variables().iter().find(|v| v.variable.name == name)).map(|v| &v.variable);
        let view = View { room, centre: board.centre, zoom: board.zoom };
        let mut canvas = Canvas { name: &set.name, model: &set.model, checked: &checked, variables: &find, board, view, asked: Vec::new() };
        canvas.show(ui, bar, busy);
        for (name, arguments) in canvas.asked {
            self.ask(name, arguments);
        }
        if set.model.constructs.is_empty() && set.model.notes.is_empty() {
            self.empty_canvas(ui, room, data.is_some());
        }
        if let Some(zoom) = self.board().map(|b| b.zoom) {
            self.zoom_buttons(ui, bar, zoom, "zoom_model");
        }
    }

    /// How to begin.
    fn empty_canvas(&mut self, ui: &mut egui::Ui, room: egui::Rect, data: bool) {
        if self.board().is_some_and(|b| b.typing.is_some()) || egui::DragAndDrop::has_any_payload(ui.ctx()) {
            return;
        }
        let at = egui::Rect::from_center_size(room.center(), vec2(ui::width::INPUT_LG.min(room.width() - 2.0 * space::L), 140.0));
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("empty canvas").max_rect(at).layout(egui::Layout::top_down(egui::Align::Center)));
        let text = if data {
            "Drag variables from the list on the left to here. Those you drag together become one construct."
        } else {
            "This model has no data yet. Import some, or choose it on the right."
        };
        inner.add(egui::Label::new(ui::hint(text)).wrap());
        inner.add_space(space::M);
        for action in if data { [&FROM_NAMES, &TOOL_CONSTRUCT] } else { [&IMPORT, &TOOL_CONSTRUCT] } {
            self.large(&mut inner, action);
        }
    }

    /// The buttons for the size. They run this command.
    pub(super) fn zoom_buttons(&mut self, ui: &mut egui::Ui, bar: egui::Rect, zoom: f32, command: &'static str) {
        let frame = egui::Frame::new()
            .fill(ui::color::surface_popup(ui))
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(ui::radius::M)
            .inner_margin(egui::Margin::symmetric(space::S as i8, 0));
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("zoom").max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)));
        frame.show(&mut inner, |ui| {
            ui.set_min_size(vec2(bar.width() - 2.0 * space::S - 2.0, bar.height() - 2.0));
            ui.spacing_mut().item_spacing.x = space::XS;
            let mut to = |percent: Json| self.ask(command, percent);
            // To the next step, wherever it is now.
            let step = |up: bool| {
                let steps = [10.0, 25.0, 50.0, 75.0, 100.0, 125.0, 150.0, 200.0, 300.0, 400.0];
                let now = f64::from(zoom) * 100.0;
                let next = if up { steps.into_iter().find(|s| *s > now + 0.5) } else { steps.into_iter().rev().find(|s| *s < now - 0.5) };
                json!({ "percent": next.unwrap_or(now) })
            };
            if ui::row_icon(ui, "minus", "Zoom out").clicked() {
                to(step(false));
            }
            let text = egui::RichText::new(format!("{:.0}%", zoom * 100.0)).size(ui::size::SMALL);
            let size = ui.add(egui::Button::new(text).frame_when_inactive(false).min_size(vec2(44.0, 0.0)));
            if size.on_hover_text("Back to the usual size").clicked() {
                to(json!({ "percent": 100 }));
            }
            if ui::row_icon(ui, "plus", "Zoom in").clicked() {
                to(step(true));
            }
            if ui::row_icon(ui, "maximize", "Show the whole model").clicked() {
                to(json!({}));
            }
        });
    }

    /// What is dragged, beside the pointer.
    pub(super) fn carried(&self, ctx: &egui::Context) {
        let Some((carried, at)) = egui::DragAndDrop::payload::<Carried>(ctx).zip(ctx.pointer_hover_pos()) else { return };
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("carried")));
        let visuals = &ctx.global_style().visuals;
        let text = painter.layout_no_wrap(mimamsa_data::listed(&carried.0), FontId::proportional(ui::size::BODY), visuals.text_color());
        let room = egui::Rect::from_min_size(at + vec2(12.0, 10.0), text.size() + vec2(2.0 * space::M, 2.0 * space::S));
        painter.rect(room, ui::radius::M, visuals.window_fill, visuals.widgets.active.bg_stroke, egui::StrokeKind::Inside);
        painter.galley(room.min + vec2(space::M, space::S), text, visuals.text_color());
    }
}

/// Where the buttons for the size are.
pub(super) fn zoom_bar(room: egui::Rect) -> egui::Rect {
    let size = vec2(112.0, 28.0);
    egui::Rect::from_min_size(room.right_bottom() - size - vec2(space::L, space::L), size)
}

impl Canvas<'_> {
    fn show(&mut self, ui: &mut egui::Ui, bar: egui::Rect, busy: bool) {
        let room = self.view.room;
        // Not `Sense::click`: the arrow keys are for what is selected here, not
        // for going from one control to the next.
        let r = ui.allocate_rect(room, Sense::CLICK | Sense::DRAG);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Canvas, true, format!("Canvas of {}", self.name)));
        self.wheel(ui, &r);
        let places = self.model.places();
        // The buttons at the edge lie on top.
        let pointer = ui.input(|i| i.pointer.latest_pos()).filter(|p| room.contains(*p) && !bar.contains(*p));
        let at = pointer.map(|p| self.view.at(p));
        self.hands(ui, &r, &places, at);
        self.keys(ui, &r, busy);

        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("canvas").max_rect(room));
        ui.set_clip_rect(room.intersect(ui.clip_rect()));
        let ui = &mut ui;
        let (shown, guides) = self.shown(ui, &places, at);
        let now = if matches!(shown, Cow::Borrowed(_)) { places } else { shown.places() };
        self.paint(ui, &shown, &now);
        self.nodes(ui, &shown, &now);
        self.paint_picked(ui, &shown, &now);
        self.paint_hand(ui, &r, &now, at, &guides);
        self.menu(&r);
        self.typing(ui, &now);
    }

    fn ask(&mut self, name: &'static str, arguments: Json) {
        self.asked.push((name, arguments));
    }

    fn near(&self) -> f32 {
        NEAR / self.view.zoom
    }

    fn hit(&self, places: &Places, at: Option<Point>) -> Option<Hit> {
        hit(self.model, places, &self.board.picked, at?, self.near())
    }

    /// Scrolling and zooming.
    fn wheel(&mut self, ui: &egui::Ui, r: &egui::Response) {
        if !r.contains_pointer() {
            return;
        }
        let (zoom, scroll, pointer) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta(), i.pointer.hover_pos()));
        if let Some(pointer) = pointer.filter(|_| zoom != 1.0) {
            self.view = self.view.zoomed((self.view.zoom * zoom).clamp(*ZOOM.start(), *ZOOM.end()), pointer);
        } else if scroll != egui::Vec2::ZERO {
            self.pan(scroll);
        }
        (self.board.zoom, self.board.centre) = (self.view.zoom, self.view.centre);
    }

    fn pan(&mut self, by: egui::Vec2) {
        self.view = self.view.panned(by);
        self.board.centre = self.view.centre;
    }

    // What the pointer does

    fn hands(&mut self, ui: &egui::Ui, r: &egui::Response, places: &Places, at: Option<Point>) {
        let keys = ui.input(|i| i.modifiers);
        if ui.input(|i| i.pointer.any_pressed()) {
            if r.contains_pointer() {
                self.board.keys = true;
            } else if !egui::Popup::is_any_open(ui.ctx()) {
                self.board.keys = false;
            }
        }
        if let Some(carried) = r.dnd_release_payload::<Carried>() {
            return self.drop_here(&carried.0, places, at);
        }
        if r.secondary_clicked() {
            self.board.menu = at.unwrap_or(self.view.centre);
            match self.hit(places, at) {
                Some(hit) if !hit.is_in(&self.board.picked) => self.board.picked = hit.alone(),
                Some(_) => {}
                None => self.board.picked = Parts::default(),
            }
        }
        if r.drag_started() {
            let from = ui.input(|i| i.pointer.press_origin()).map(|p| self.view.at(p));
            self.take(ui, r, places, from.or(at), keys);
        }
        if r.dragged() && self.board.hand == Hand::Pan {
            self.pan(r.drag_delta());
        }
        if let (Hand::Frame { from, before }, Some(at)) = (&self.board.hand, at) {
            let mut parts = inside(self.model, places, Rect::NOTHING.with(*from).with(at));
            for old in before.constructs.iter().filter(|c| !parts.constructs.contains(c)).cloned().collect::<Vec<_>>() {
                parts.constructs.push(old);
            }
            for old in before.indicators.iter().filter(|i| !parts.indicators.contains(i)).cloned().collect::<Vec<_>>() {
                parts.indicators.push(old);
            }
            self.board.picked = parts;
        }
        if r.drag_stopped() {
            self.let_go(places, at, keys);
        }
        if r.clicked() {
            self.click(places, at, keys);
        }
        if r.double_clicked() && self.board.tool == Tool::Select {
            match self.hit(places, at) {
                Some(Hit::Construct(name)) => self.board.type_in(Named::Construct(name.clone()), &name),
                Some(Hit::Note(n)) => self.board.type_in(Named::Note(n), &self.model.notes[n - 1].text),
                Some(Hit::Bend(path, n)) => {
                    let mut bends = self.model.path(&path.from, &path.to).map(|p| p.bends.clone()).unwrap_or_default();
                    bends.remove(n);
                    self.ask("place_in_model", json!({ "paths": [{ "from": path.from, "to": path.to, "bends": bends }] }));
                }
                _ => {}
            }
        }
        if r.contains_pointer() && !r.context_menu_opened() {
            ui.ctx().set_cursor_icon(self.cursor(ui, places, at));
        }
    }

    /// Something was taken hold of.
    fn take(&mut self, ui: &egui::Ui, r: &egui::Response, places: &Places, from: Option<Point>, keys: Modifiers) {
        let Some(from) = from else { return };
        let pans = keys.command || ui.input(|i| i.key_down(Key::Space));
        if r.drag_started_by(PointerButton::Secondary) {
            return;
        }
        if r.drag_started_by(PointerButton::Middle) || pans {
            self.board.hand = Hand::Pan;
            return;
        }
        let hit = self.hit(places, Some(from));
        self.board.hand = match (self.board.tool, hit) {
            (Tool::Construct | Tool::Note, _) => Hand::Empty,
            (Tool::Connect | Tool::Covary, hit) => self.begun(hit.as_ref()).unwrap_or(Hand::Pan),
            (Tool::Select, Some(Hit::Bend(path, at))) => Hand::Bend { path: (path.from, path.to), at, new: false },
            (Tool::Select, Some(hit)) => {
                if !hit.is_in(&self.board.picked) {
                    if keys.shift { hit.flip(&mut self.board.picked) } else { self.board.picked = hit.alone() }
                }
                match hit {
                    Hit::Path(path) => {
                        let n = self.model.paths.iter().position(|p| p.from == path.from && p.to == path.to).unwrap_or(0);
                        Hand::Bend { at: segment(&places.paths[n], from), path: (path.from, path.to), new: true }
                    }
                    Hit::Moderation(_) | Hit::Covariance(_) | Hit::ErrorCovariance(_) => Hand::Empty,
                    _ => Hand::Move { from },
                }
            }
            (Tool::Select, None) => Hand::Frame { from, before: if keys.shift { self.board.picked.clone() } else { Parts::default() } },
        };
    }

    /// It was let go of.
    fn let_go(&mut self, places: &Places, at: Option<Point>, keys: Modifiers) {
        let hand = std::mem::take(&mut self.board.hand);
        match (hand, at) {
            (Hand::Move { from }, Some(at)) => {
                if let Some(to) = self.new_home(places, at) {
                    self.ask("move_indicators", json!({ "indicators": self.board.picked.indicators, "to": to }));
                    return;
                }
                let (by, _) = lined_up(self.model, places, &self.board.picked, at - from, self.near());
                self.put(by);
            }
            (line @ (Hand::Line { .. } | Hand::Bow { .. }), at) => {
                self.join(&line, self.hit(places, at));
            }
            (Hand::Bend { path, at: n, new }, Some(at)) => {
                let bends = self.bend(&path, n, new, at);
                if self.model.path(&path.0, &path.1).is_some_and(|p| p.bends != bends) {
                    self.ask("place_in_model", json!({ "paths": [{ "from": path.0, "to": path.1, "bends": bends }] }));
                }
            }
            (Hand::Empty, Some(_)) if matches!(self.board.tool, Tool::Construct | Tool::Note) => self.click(places, at, keys),
            _ => {}
        }
    }

    fn click(&mut self, places: &Places, at: Option<Point>, keys: Modifiers) {
        let hit = self.hit(places, at);
        let Some(at) = at else { return };
        match self.board.tool {
            Tool::Select => match hit {
                Some(hit) if keys.shift || keys.command => hit.flip(&mut self.board.picked),
                Some(hit) => self.board.picked = hit.alone(),
                None if keys.shift || keys.command => {}
                None => self.board.picked = Parts::default(),
            },
            Tool::Connect | Tool::Covary => match std::mem::take(&mut self.board.hand) {
                // The second press ends the line that the first one began.
                line @ (Hand::Line { .. } | Hand::Bow { .. }) => {
                    if !self.join(&line, hit.clone()) && hit.is_some() {
                        self.board.hand = line;
                    }
                }
                _ => self.board.hand = self.begun(hit.as_ref()).unwrap_or_default(),
            },
            Tool::Construct => {
                self.ask("add_constructs", json!({ "constructs": [{ "x": at.x, "y": at.y }] }));
                self.added(keys);
            }
            Tool::Note => {
                self.ask("write_note", json!({ "text": "Note", "x": at.x, "y": at.y }));
                self.added(keys);
            }
        }
    }

    /// What was just added gets its name. With Shift, the tool stays for more.
    fn added(&mut self, keys: Modifiers) {
        self.board.adding = Some(self.board.picked.clone());
        if !keys.shift {
            self.board.tool = Tool::Select;
        }
    }

    /// The line that begins at what was hit.
    fn begun(&self, hit: Option<&Hit>) -> Option<Hand> {
        match hit? {
            Hit::Indicator(one) if self.board.tool == Tool::Covary => Some(Hand::Bow { from: one.clone() }),
            hit => hit.construct().map(|name| Hand::Line { from: name.into() }),
        }
    }

    /// Ends a line at what was hit. False if that can't be.
    fn join(&mut self, line: &Hand, to: Option<Hit>) -> bool {
        let covary = self.board.tool == Tool::Covary;
        let from = match line {
            Hand::Line { from } => from.as_str(),
            Hand::Bow { from } => {
                let Some(Hit::Indicator(to)) = to.filter(|_| covary) else { return false };
                if to.indicator == from.indicator {
                    return false;
                }
                self.ask("add_covariances", json!({ "error_covariances": [{ "a": from.indicator, "b": to.indicator }] }));
                return true;
            }
            _ => return false,
        };
        match to {
            Some(hit) if hit.construct().is_some_and(|to| to != from) => {
                let to = hit.construct().unwrap_or_default();
                if covary {
                    self.ask("add_covariances", json!({ "covariances": [{ "a": from, "b": to }] }));
                } else {
                    self.ask("add_paths", json!({ "paths": [{ "from": from, "to": to }] }));
                }
            }
            Some(Hit::Path(path)) if !covary => self.ask("add_moderators", json!({ "moderations": [{ "from": path.from, "to": path.to, "moderators": [from] }] })),
            Some(Hit::Moderation(m)) if !covary => {
                let moderators: Vec<&str> = m.moderators.iter().map(String::as_str).chain([from]).collect();
                self.ask("add_moderators", json!({ "moderations": [{ "from": m.from, "to": m.to, "moderators": moderators }] }));
            }
            _ => return false,
        }
        true
    }

    /// Variables were dropped: on a construct, or beside all of them.
    fn drop_here(&mut self, names: &[String], places: &Places, at: Option<Point>) {
        let Some(at) = at else { return };
        self.board.keys = true;
        if let Some(construct) = self.hit(places, Some(at)).as_ref().and_then(Hit::construct) {
            return self.ask("add_indicators", json!({ "construct": construct, "indicators": names }));
        }
        self.ask("add_constructs", json!({ "constructs": [{ "indicators": names, "x": at.x, "y": at.y }] }));
        self.board.adding = Some(self.board.picked.clone());
    }

    /// The other construct that indicators are being given to.
    fn new_home(&self, places: &Places, at: Point) -> Option<String> {
        let picked = &self.board.picked;
        if picked.indicators.is_empty() || picked.len() > picked.indicators.len() {
            return None;
        }
        let on = self.model.constructs.iter().zip(&places.constructs).rev().find(|(_, p)| p.has(at, 0.0))?.0;
        picked.indicators.iter().any(|i| i.construct != on.name).then(|| on.name.clone())
    }

    fn put(&mut self, by: Point) {
        if let Some(change) = placement(self.model, &moved(self.model, &self.board.picked, by)) {
            self.ask("place_in_model", change);
        }
    }

    /// The bends of a path while one of them is pulled here.
    fn bend(&self, path: &(String, String), n: usize, new: bool, to: Point) -> Vec<Point> {
        let Some(at) = self.model.paths.iter().position(|p| p.from == path.0 && p.to == path.1) else { return Vec::new() };
        let bends = &self.model.paths[at].bends;
        let centre = |name: &str| self.model.construct(name).map(|c| c.at).unwrap_or(to);
        let ends = [centre(&path.0), centre(&path.1)];
        if let (straight, true) = bent(ends, bends, n, new, to, self.near()) {
            return straight;
        }
        // Lines at right angles are what bends are mostly for.
        let others: Vec<Point> = bends.iter().enumerate().filter(|(i, _)| new || *i != n).map(|(_, b)| *b).chain(ends).collect();
        let (to, _) = line_up(&[Point::default()], &others, to, self.near());
        bent(ends, bends, n, new, to, self.near()).0
    }

    fn cursor(&self, ui: &egui::Ui, places: &Places, at: Option<Point>) -> CursorIcon {
        match (&self.board.hand, self.board.tool) {
            (Hand::Pan, _) => return CursorIcon::Grabbing,
            (Hand::Move { .. } | Hand::Bend { .. }, _) => return CursorIcon::Move,
            (Hand::Frame { .. } | Hand::Line { .. } | Hand::Bow { .. }, _) | (_, Tool::Construct | Tool::Note) => return CursorIcon::Crosshair,
            _ => {}
        }
        if ui.input(|i| i.key_down(Key::Space)) {
            return CursorIcon::Grab;
        }
        match (self.board.tool, self.hit(places, at)) {
            (Tool::Select, Some(Hit::Construct(_) | Hit::Indicator(_) | Hit::Note(_) | Hit::Bend(..))) => CursorIcon::Move,
            (Tool::Select, Some(_)) => CursorIcon::PointingHand,
            (Tool::Connect | Tool::Covary, Some(hit)) if hit.construct().is_some() => CursorIcon::Crosshair,
            _ => CursorIcon::Default,
        }
    }

    // What the keyboard does

    fn keys(&mut self, ui: &egui::Ui, r: &egui::Response, busy: bool) {
        let ctx = ui.ctx();
        if ctx.egui_wants_keyboard_input() || self.board.typing.is_some() || egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        // Escape closes a pop-up window first.
        if !busy && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.board.hand != Hand::Empty {
                self.board.hand = Hand::Empty;
            } else if self.board.tool != Tool::Select {
                self.board.tool = Tool::Select;
            } else {
                self.board.picked = Parts::default();
            }
        }
        if !self.board.keys || r.dragged() {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.pick_all();
        }
        if self.board.picked.is_empty() {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace)) {
            let parts = json!(self.board.picked);
            self.ask("delete_from_model", json!({ "parts": parts }));
            return;
        }
        // Holding an arrow key down is one move.
        let mut by = Point::default();
        for (key, way) in ARROWS {
            // Without Shift last, as that takes the others too.
            let (more, some) = ui.input_mut(|i| (i.count_and_consume_key(Modifiers::SHIFT, key), i.count_and_consume_key(Modifiers::NONE, key)));
            by = by + way * (some as f32 * STEP[0] + more as f32 * STEP[1]);
        }
        let before = if let Hand::Nudge { by } = &self.board.hand { *by } else { Point::default() };
        if by != Point::default() {
            self.board.hand = Hand::Nudge { by: before + by };
        }
        if let Hand::Nudge { by } = self.board.hand
            && !ui.input(|i| ARROWS.iter().any(|(key, _)| i.key_down(*key)))
        {
            self.board.hand = Hand::Empty;
            self.put(by);
        }
    }

    fn pick_all(&mut self) {
        self.board.picked = Parts { constructs: self.model.constructs.iter().map(|c| c.name.clone()).collect(), notes: (1..=self.model.notes.len()).collect(), ..Parts::default() };
    }

    // What is shown

    /// The model as it is while something is moved, and the lines that show
    /// with what that lines up.
    fn shown(&self, ui: &egui::Ui, places: &Places, at: Option<Point>) -> (Cow<'_, Model>, Vec<[Point; 2]>) {
        let picked = &self.board.picked;
        match (&self.board.hand, at) {
            (Hand::Move { from }, Some(at)) => {
                let free = ui.input(|i| i.modifiers.alt) || self.new_home(places, at).is_some();
                let (by, guides) = if free { (at - *from, Vec::new()) } else { lined_up(self.model, places, picked, at - *from, self.near()) };
                (Cow::Owned(moved(self.model, picked, by)), guides)
            }
            (Hand::Nudge { by }, _) => (Cow::Owned(moved(self.model, picked, *by)), Vec::new()),
            (Hand::Bend { path, at: n, new }, Some(at)) => {
                let bends = self.bend(path, *n, *new, at);
                let mut m = self.model.clone();
                m.paths.iter_mut().filter(|p| p.from == path.0 && p.to == path.1).for_each(|p| p.bends.clone_from(&bends));
                (Cow::Owned(m), Vec::new())
            }
            _ => (Cow::Borrowed(self.model), Vec::new()),
        }
    }

    fn paint(&self, ui: &egui::Ui, m: &Model, places: &Places) {
        let (view, painter) = (&self.view, ui.painter());
        painter.rect_filled(view.room, 0.0, ui::diagram::canvas_bg(ui));
        dots(ui, view);
        let z = view.zoom;
        let shapes = m.picture_with(&|_, name| self.checked.wrong.contains(name), &m.laid_down()).shapes;
        // Selected lines are above the others, and below what is written on them.
        let lines = shapes.iter().take_while(|s| matches!(s, Shape::Line { .. } | Shape::Tip { .. } | Shape::Oval { line: Ink::Arm, .. })).count();
        paint(ui, view, &shapes[..lines]);
        self.paint_picked_lines(ui, m, places);
        paint(ui, view, &shapes[lines..]);
        // What is wrong with a construct is told by its name, and marked here.
        for (c, place) in m.constructs.iter().zip(&places.constructs) {
            if self.checked.problems.iter().any(|p| p.construct.as_ref() == Some(&c.name)) {
                let at = view.shown(place.centre + Point::new(place.radii.x * 0.74, -place.radii.y * 0.74));
                let size = (13.0 * z).max(9.0);
                painter.circle_filled(at, size * 0.72, ui::diagram::canvas_bg(ui));
                painter.text(at, Align2::CENTER_CENTER, ui::icons::icon("triangle-alert"), FontId::proportional(size), ui::warning(ui));
            }
        }
    }

    /// Everything that can be pressed gets a name, for AI and screen readers.
    /// The presses themselves go to the canvas below.
    fn nodes(&self, ui: &mut egui::Ui, m: &Model, places: &Places) {
        let room = self.view.room;
        let picked = &self.board.picked;
        let node = |ui: &mut egui::Ui, hit: Hit, place: Rect, name: String| {
            let rect = self.view.shown_rect(place).intersect(room);
            if !rect.is_positive() {
                return None;
            }
            let r = ui.interact(rect, ui.scope_id().with(&name), Sense::hover());
            ui::names::name_choice(&r, hit.is_in(picked), &name);
            Some(r)
        };
        let small = |at: Point| Rect::around(at, Point::new(10.0, 10.0));
        for (n, p) in m.paths.iter().enumerate().filter(|(n, _)| places.paths[*n].len() > 1) {
            let ends = mimamsa_model::Ends { from: p.from.clone(), to: p.to.clone() };
            node(ui, Hit::Path(ends.clone()), small(middle(m, places, n)), format!("Path from {} to {}", p.from, p.to));
            if picked.paths.contains(&ends) {
                for (i, bend) in p.bends.iter().enumerate() {
                    node(ui, Hit::Bend(ends.clone(), i), small(*bend), format!("Bend {} of the path from {} to {}", i + 1, p.from, p.to));
                }
            }
        }
        for (one, line) in m.covariances.iter().zip(&places.covariances) {
            node(ui, Hit::Covariance(one.clone()), small(mimamsa_model::along(line, 0.5)), format!("Covariance of {} and {}", one.a, one.b));
        }
        for (one, line) in m.error_covariances.iter().zip(&places.error_covariances).filter(|(_, l)| l.len() > 1) {
            node(ui, Hit::ErrorCovariance(one.clone()), small(mimamsa_model::along(line, 0.5)), format!("Covariance of the errors of {} and {}", one.a, one.b));
        }
        for (one, (at, _)) in m.moderations.iter().zip(&places.moderations) {
            node(ui, Hit::Moderation(one.clone()), small(*at), format!("{} on {}", one.name(), one.to));
        }
        for (c, place) in m.constructs.iter().zip(&places.constructs) {
            let r = node(ui, Hit::Construct(c.name.clone()), place.oval(), format!("Construct {}", c.name));
            let wrong: Vec<&str> = self.checked.problems.iter().filter(|p| p.construct.as_ref() == Some(&c.name)).map(|p| p.text.as_str()).collect();
            if let Some(r) = r.filter(|_| !wrong.is_empty()) {
                r.on_hover_text(wrong.join("\n"));
            }
            for (i, rect) in c.indicators.iter().zip(&place.boxes) {
                let one = mimamsa_model::One { construct: c.name.clone(), indicator: i.name.clone() };
                let Some(r) = node(ui, Hit::Indicator(one), *rect, format!("Indicator {} of {}", i.name, c.name)) else { continue };
                match (self.variables)(&i.name).map(|v| v.label.as_str()) {
                    Some(label) if !label.is_empty() => drop(r.on_hover_text(label)),
                    None if self.checked.wrong.contains(&i.name) => drop(r.on_hover_text(format!("{} isn't in the data any more.", i.name))),
                    _ => {}
                }
            }
        }
        for (n, (note, rect)) in m.notes.iter().zip(&places.notes).enumerate() {
            node(ui, Hit::Note(n + 1), *rect, format!("Note {}: {}", n + 1, note.text.replace('\n', " ")));
        }
    }

    /// An edge around what is selected.
    fn paint_picked(&self, ui: &egui::Ui, m: &Model, places: &Places) {
        let (view, painter, picked) = (&self.view, ui.painter(), &self.board.picked);
        let accent = Stroke::new(2.0, ui::color::accent_indicator(ui));
        for (c, place) in m.constructs.iter().zip(&places.constructs) {
            if picked.constructs.contains(&c.name) {
                self.around(ui, place, accent);
            }
            for (_, rect) in c.indicators.iter().zip(&place.boxes).filter(|(i, _)| picked.indicators.iter().any(|o| o.construct == c.name && o.indicator == i.name)) {
                painter.rect_stroke(view.shown_rect(*rect).expand(2.0), 4.0, accent, egui::StrokeKind::Middle);
            }
        }
        for bend in m.paths.iter().filter(|p| picked.paths.iter().any(|e| e.from == p.from && e.to == p.to)).flat_map(|p| &p.bends) {
            painter.rect(egui::Rect::from_center_size(view.shown(*bend), egui::Vec2::splat(8.0)), 1.0, ui::diagram::canvas_bg(ui), accent, egui::StrokeKind::Middle);
        }
        for (_, (at, _)) in m.moderations.iter().zip(&places.moderations).filter(|(a, _)| picked.moderations.contains(a)) {
            painter.circle_stroke(view.shown(*at), mimamsa_model::NODE * view.zoom + 3.0, accent);
        }
        for (_, rect) in places.notes.iter().enumerate().filter(|(n, _)| picked.notes.contains(&(n + 1))) {
            painter.rect_stroke(view.shown_rect(*rect).expand(2.0), 5.0, accent, egui::StrokeKind::Middle);
        }
    }

    fn paint_picked_lines(&self, ui: &egui::Ui, m: &Model, places: &Places) {
        let (view, picked, accent) = (&self.view, &self.board.picked, ui::color::accent_indicator(ui));
        let paths = m.paths.iter().zip(&places.paths).filter(|(p, _)| picked.paths.iter().any(|e| e.from == p.from && e.to == p.to)).map(|(_, l)| (l, false));
        let bows = m.covariances.iter().zip(&places.covariances).filter(|(c, _)| picked.covariances.contains(c)).map(|(_, l)| (l, true));
        let more = m.error_covariances.iter().zip(&places.error_covariances).filter(|(c, _)| picked.error_covariances.contains(c)).map(|(_, l)| (l, true));
        for (line, both) in paths.chain(bows).chain(more).filter(|(l, _)| l.len() > 1) {
            ui.painter().line(line.iter().map(|p| view.shown(*p)).collect(), Stroke::new(2.5, accent));
            arrow_tip(ui, view, line[line.len() - 1], line[line.len() - 2], accent);
            if both {
                arrow_tip(ui, view, line[0], line[1], accent);
            }
        }
    }

    fn around(&self, ui: &egui::Ui, place: &Place, stroke: Stroke) {
        let radius = vec2(place.radii.x, place.radii.y) * self.view.zoom + egui::Vec2::splat(4.0);
        ui.painter().add(egui::epaint::EllipseShape::stroke(self.view.shown(place.centre), radius, stroke));
    }

    /// What is being drawn, and where it would end.
    fn paint_hand(&self, ui: &egui::Ui, r: &egui::Response, places: &Places, at: Option<Point>, guides: &[[Point; 2]]) {
        let (view, painter) = (&self.view, ui.painter());
        let accent = ui::color::accent_indicator(ui);
        for [a, b] in guides {
            painter.extend(egui::Shape::dashed_line(&[view.shown(*a), view.shown(*b)], Stroke::new(1.0, accent), 4.0, 3.0));
        }
        let Some(at) = at else { return };
        let place = |name: &str| self.model.constructs.iter().position(|c| c.name == name).and_then(|n| places.constructs.get(n));
        let target = |name: &str| {
            if let Some(place) = place(name) {
                self.around(ui, place, Stroke::new(3.0, accent));
            }
        };
        match &self.board.hand {
            Hand::Frame { from, .. } => {
                let frame = view.shown_rect(Rect::NOTHING.with(*from).with(at));
                painter.rect(frame, 0.0, accent.gamma_multiply(0.12), Stroke::new(1.0, accent), egui::StrokeKind::Inside);
            }
            Hand::Line { from } => {
                let Some(start) = place(from) else { return };
                let mut end = at;
                match hit(self.model, places, &Parts::default(), at, self.near()) {
                    Some(hit) if hit.construct().is_some_and(|to| to != from) => {
                        let to = hit.construct().unwrap_or_default();
                        target(to);
                        end = place(to).map_or(at, |p| p.edge(start.centre));
                    }
                    Some(Hit::Path(_) | Hit::Moderation(_)) if self.board.tool == Tool::Connect => {
                        painter.circle(view.shown(at), mimamsa_model::NODE * view.zoom, accent.gamma_multiply(0.3), Stroke::new(2.0, accent));
                    }
                    _ => {}
                }
                let begin = start.edge(end);
                painter.extend(egui::Shape::dashed_line(&[view.shown(begin), view.shown(end)], Stroke::new(2.0, accent), 6.0, 4.0));
                arrow_tip(ui, view, end, begin, accent);
            }
            Hand::Bow { from } => {
                let beside = |one: &mimamsa_model::One| {
                    let (c, place) = self.model.constructs.iter().zip(&places.constructs).find(|(c, _)| c.name == one.construct)?;
                    let i = c.indicators.iter().position(|i| i.name == one.indicator)?;
                    Some((*place.boxes.get(i)?, place.errors.get(i).copied()))
                };
                let Some((rect, error)) = beside(from) else { return };
                let begin = error.unwrap_or(rect.centre());
                let mut end = at;
                if let Some(Hit::Indicator(to)) = hit(self.model, places, &Parts::default(), at, self.near())
                    && to.indicator != from.indicator
                    && let Some((rect, error)) = beside(&to)
                {
                    painter.rect_stroke(view.shown_rect(rect).expand(2.0), 4.0, Stroke::new(3.0, accent), egui::StrokeKind::Middle);
                    end = error.unwrap_or(rect.centre());
                }
                painter.extend(egui::Shape::dashed_line(&[view.shown(begin), view.shown(end)], Stroke::new(2.0, accent), 6.0, 4.0));
            }
            Hand::Move { .. } => {
                if let Some(to) = self.new_home(places, at) {
                    target(&to);
                }
            }
            _ => {}
        }
        if r.dnd_hover_payload::<Carried>().is_some() {
            match self.hit(places, Some(at)).as_ref().and_then(Hit::construct) {
                Some(name) => target(name),
                None => {
                    let radius = vec2(50.0, 28.0) * view.zoom;
                    painter.add(egui::epaint::EllipseShape { center: view.shown(at), radius, fill: accent.gamma_multiply(0.12), stroke: Stroke::new(1.5, accent), angle: 0.0 });
                }
            }
        }
    }

    // Menus and fields

    fn menu(&mut self, r: &egui::Response) {
        r.context_menu(|ui| {
            let picked = self.board.picked.clone();
            let item = |ui: &mut egui::Ui, icon: &str, text: &str| ui.button(ui::icons::with(icon, text)).clicked();
            let change = |what: Json| json!({ "changes": [what] });
            if picked.is_empty() {
                let at = self.board.menu;
                if item(ui, "circle-plus", "Add a construct here") {
                    self.ask("add_constructs", json!({ "constructs": [{ "x": at.x, "y": at.y }] }));
                    self.board.adding = Some(self.board.picked.clone());
                }
                if item(ui, "sticky-note", "Add a note here") {
                    self.ask("write_note", json!({ "text": "Note", "x": at.x, "y": at.y }));
                    self.board.adding = Some(self.board.picked.clone());
                }
                if self.model.constructs.is_empty() {
                    return;
                }
                ui.separator();
                if item(ui, "scan", "Select everything") {
                    self.pick_all();
                }
                if item(ui, ARRANGE.icon, ARRANGE.title) {
                    self.ask("arrange_model", json!({}));
                }
                if item(ui, "maximize", "Show the whole model") {
                    self.ask("zoom_model", json!({}));
                }
                if item(ui, EXPORT_MODEL.icon, EXPORT_MODEL.title) {
                    self.ask("open_dialog", json!({ "dialog": "export_model" }));
                }
                return;
            }
            let some: Vec<_> = self.model.constructs.iter().filter(|c| picked.constructs.contains(&c.name)).collect();
            if let [one] = some.as_slice() {
                if item(ui, "pencil", "Rename") {
                    self.board.type_in(Named::Construct(one.name.clone()), &one.name);
                }
                if item(ui, "move-up-right", "Draw a path from here") {
                    (self.board.tool, self.board.hand) = (Tool::Connect, Hand::Line { from: one.name.clone() });
                }
                if self.model.kind == Kind::CbSem && item(ui, "spline", "Draw a covariance from here") {
                    (self.board.tool, self.board.hand) = (Tool::Covary, Hand::Line { from: one.name.clone() });
                }
            }
            if !some.is_empty() {
                let reflective = some.iter().all(|c| c.measurement == Measurement::Reflective);
                let (to, text) = if reflective { (Measurement::Formative, "Make formative") } else { (Measurement::Reflective, "Make reflective") };
                if item(ui, "arrow-left-right", text) {
                    self.ask("change_constructs", change(json!({ "constructs": picked.constructs, "measurement": to })));
                }
                let folded = some.iter().all(|c| c.folded);
                if item(ui, if folded { "eye" } else { "eye-off" }, if folded { "Show indicators" } else { "Hide indicators" }) {
                    self.ask("change_constructs", change(json!({ "constructs": picked.constructs, "show_indicators": folded })));
                }
                if self.model.kind == Kind::PlsSem && some.len() > 1 && item(ui, HIGHER_ORDER.icon, HIGHER_ORDER.title) {
                    self.ask("open_dialog", json!({ "dialog": "add_higher_order" }));
                }
                ui.menu_button(ui::icons::with("move", "Indicators stand"), |ui| {
                    for side in mimamsa_model::Side::ALL {
                        if ui.button(side.name()).clicked() {
                            self.ask("change_constructs", change(json!({ "constructs": picked.constructs, "side": side })));
                        }
                    }
                });
            }
            if let ([path], 1) = (picked.paths.as_slice(), picked.len()) {
                let bent = self.model.path(&path.from, &path.to).is_some_and(|p| !p.bends.is_empty());
                if item(ui, "arrow-left-right", "Turn around") {
                    self.ask("reverse_paths", json!({ "paths": [path] }));
                }
                ui.menu_button(ui::icons::with("circle-dot", "Add a moderator"), |ui| {
                    ui::Scroll::vertical().max_height(300.0).show(ui, |ui| {
                        for c in self.model.constructs.iter().filter(|c| c.name != path.from && c.name != path.to) {
                            if ui.button(&c.name).clicked() {
                                self.ask("add_moderators", json!({ "moderations": [{ "from": path.from, "to": path.to, "moderators": [c.name] }] }));
                                ui.close();
                            }
                        }
                    });
                });
                if item(ui, "superscript", "Add a quadratic effect") {
                    self.ask("add_moderators", json!({ "moderations": [{ "from": path.from, "to": path.to, "moderators": [path.from] }] }));
                }
                if self.model.kind == Kind::PlsSem {
                    let on = self.model.path(&path.from, &path.to).is_some_and(|p| p.copula);
                    if item(ui, "chart-spline", if on { "Take the Gaussian copula away" } else { "Add a Gaussian copula" }) {
                        self.ask("set_copulas", json!({ "paths": [path], "on": !on }));
                    }
                }
                if bent && item(ui, "minus", "Make straight") {
                    self.ask("place_in_model", json!({ "paths": [{ "from": path.from, "to": path.to, "bends": [] }] }));
                }
            }
            if !picked.indicators.is_empty() && picked.constructs.is_empty() {
                let out = |o: &&mimamsa_model::One| self.model.construct(&o.construct).is_some_and(|c| c.indicators.iter().any(|i| i.name == o.indicator && i.at.is_some()));
                let out: Vec<Json> = picked.indicators.iter().filter(out).map(|o| json!({ "construct": o.construct, "indicator": o.indicator, "at": null })).collect();
                if !out.is_empty() && item(ui, "undo-2", "Put back in the row") {
                    self.ask("place_in_model", json!({ "indicators": out }));
                }
            }
            if let ([one], 1, Kind::CbSem) = (picked.indicators.as_slice(), picked.len(), self.model.kind)
                && item(ui, "spline", "Draw a covariance of its error")
            {
                (self.board.tool, self.board.hand) = (Tool::Covary, Hand::Bow { from: one.clone() });
            }
            let pairs = apart(self.model, &picked);
            if !pairs.is_empty() && item(ui, "spline", "Let their errors covary") {
                self.ask("add_covariances", json!({ "error_covariances": pairs }));
            }
            if let Some(constraints) = equal(self.model, &picked)
                && item(ui, "equal", "Estimate as equal")
            {
                self.ask("constrain_model", constraints);
            }
            if let ([n], 1) = (picked.notes.as_slice(), picked.len())
                && item(ui, "pencil", "Change the text")
            {
                self.board.type_in(Named::Note(*n), &self.model.notes[n - 1].text);
            }
            ui.separator();
            let text = if picked.len() == 1 { "Delete".to_string() } else { format!("Delete {}", picked.in_words()) };
            if item(ui, "trash-2", &text) {
                self.ask("delete_from_model", json!({ "parts": picked }));
            }
        });
    }

    /// The field for the name or text that is being typed.
    fn typing(&mut self, ui: &mut egui::Ui, places: &Places) {
        // The command that adds it has run by now.
        if let Some(before) = self.board.adding.take() {
            // If the command failed, the same is selected as before.
            if self.asked.is_empty() && self.board.picked != before {
                match (self.board.picked.constructs.as_slice(), self.board.picked.notes.as_slice()) {
                    ([name], []) => self.board.type_in(Named::Construct(name.clone()), &name.clone()),
                    ([], [n]) if *n <= self.model.notes.len() => self.board.type_in(Named::Note(*n), &self.model.notes[n - 1].text),
                    _ => {}
                }
            } else if !self.asked.is_empty() {
                self.board.adding = Some(before);
            }
        }
        let Some(Typing { what, mut text, begin }) = self.board.typing.take() else { return };
        let id = ui.scope_id().with("typing");
        let z = self.view.zoom;
        let (field, note) = match &what {
            Named::Construct(name) => {
                let Some(place) = self.model.constructs.iter().position(|c| c.name == *name).and_then(|n| places.constructs.get(n)) else { return };
                let size = vec2((place.radii.x * 2.0 * z).clamp(130.0, 260.0), ui::ROW);
                let at = egui::Rect::from_center_size(self.view.shown(place.centre), size);
                (ui.put(at, ui::TextEdit::singleline(&mut text).id(id).name("Name of the construct").desired_width(size.x)), false)
            }
            Named::Note(n) => {
                let Some(rect) = places.notes.get(n - 1).map(|r| self.view.shown_rect(*r)) else { return };
                let size = vec2(rect.width().max(200.0), rect.height().max(64.0));
                let at = egui::Rect::from_min_size(rect.min, size);
                (ui.put(at, ui::TextEdit::multiline(&mut text).id(id).name("Text of the note").desired_rows(3).desired_width(size.x)), true)
            }
        };
        if begin {
            take_keyboard(ui, &field, &text);
        }
        let (escape, enter) = ui.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter) && i.modifiers.command));
        let done = !begin && (field.lost_focus() || !field.has_focus() || (note && enter));
        if !done {
            self.board.typing = Some(Typing { what, text, begin: false });
            return;
        }
        field.surrender_focus();
        self.board.keys = true;
        let text = text.trim();
        match what {
            _ if escape || text.is_empty() => {}
            Named::Construct(name) if name != text => self.ask("change_constructs", json!({ "changes": [{ "constructs": [name], "name": text }] })),
            Named::Note(n) if self.model.notes[n - 1].text != text => self.ask("write_note", json!({ "note": n, "text": text })),
            _ => {}
        }
    }
}

/// Paints what a model or a chart is drawn with.
pub(super) fn paint(ui: &egui::Ui, view: &View, shapes: &[Shape]) {
    let (painter, z) = (ui.painter(), view.zoom);
    let line = |width: f32, ink: Color32| Stroke::new((width * z).max(0.75), ink);
    for shape in shapes {
        match shape {
            Shape::Line { points, width, dashed, ink: of } => {
                let points: Vec<Pos2> = points.iter().map(|p| view.shown(*p)).collect();
                let stroke = line(*width, ink(ui, *of));
                if *dashed {
                    painter.extend(egui::Shape::dashed_line(&points, stroke, 5.0 * z, 4.0 * z));
                } else {
                    painter.line(points, stroke);
                }
            }
            Shape::Tip { at, from, ink: of } => arrow_tip(ui, view, *at, *from, ink(ui, *of)),
            Shape::Oval { centre, radii, fill, line: edge, width } => {
                let radius = vec2(radii.x, radii.y) * z;
                painter.add(egui::epaint::EllipseShape { center: view.shown(*centre), radius, fill: ink(ui, *fill), stroke: line(*width, ink(ui, *edge)), angle: 0.0 });
            }
            Shape::Box { rect, corner, fill, line: edge } => {
                painter.rect(view.shown_rect(*rect), corner * z, ink(ui, *fill), line(1.0, ink(ui, *edge)), egui::StrokeKind::Middle);
            }
            Shape::Text { at, size, strong, left, ink: of, text } => {
                // In half steps, so that zooming doesn't need every size of every letter.
                let size = (size * z * 2.0).round() / 2.0;
                let at = view.shown(*at);
                if size >= 3.0 && view.room.expand(200.0).contains(at) {
                    let family = if *strong { FontFamily::Name(ui::SEMIBOLD.into()) } else { FontFamily::Proportional };
                    painter.text(at, if *left { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER }, text, FontId::new(size, family), ink(ui, *of));
                }
            }
        }
    }
}

/// The dots on paper that is pressed and dragged on.
pub(super) fn dots(ui: &egui::Ui, view: &View) {
    let mut step = DOTS * view.zoom;
    while step < 14.0 {
        step *= 2.0;
    }
    let zero = view.shown(Point::default());
    let room = view.room;
    let first = |low: f32, zero: f32| zero + ((low - zero) / step).ceil() * step;
    let (mut mesh, ink) = (egui::Mesh::default(), ui::diagram::grid_major(ui));
    let mut y = first(room.top(), zero.y);
    while y < room.bottom() {
        let mut x = first(room.left(), zero.x);
        while x < room.right() {
            mesh.add_colored_rect(egui::Rect::from_center_size(Pos2::new(x, y), egui::Vec2::splat(1.5)), ink);
            x += step;
        }
        y += step;
    }
    ui.painter().add(mesh);
}

fn arrow_tip(ui: &egui::Ui, view: &View, at: Point, from: Point, ink: Color32) {
    ui.painter().add(egui::Shape::convex_polygon(tip(at, from).iter().map(|p| view.shown(*p)).collect(), ink, Stroke::NONE));
}

/// The colour in the window's theme.
fn ink(ui: &egui::Ui, of: Ink) -> Color32 {
    if of == Ink::Paper {
        return ui::diagram::canvas_bg(ui);
    }
    if !ui.visuals().dark_mode {
        return ui::rgb(light(of));
    }
    ui::rgb(match of {
        Ink::Paper => [24, 24, 24],
        Ink::ConstructFill => [0x1d, 0x2e, 0x52],
        Ink::ConstructLine => [0x5b, 0x8d, 0xf5],
        Ink::ConstructText => [0xee, 0xf2, 0xfb],
        Ink::IndicatorFill => [0x2a, 0x2b, 0x2e],
        Ink::IndicatorLine => [0x74, 0x78, 0x80],
        Ink::IndicatorText => [0xdc, 0xde, 0xe2],
        Ink::Arm => [0x84, 0x88, 0x92],
        Ink::Path => [0xcb, 0xcf, 0xd8],
        Ink::Beside => [0xbd, 0x93, 0xf2],
        Ink::NoteFill => [0x45, 0x3c, 0x20],
        Ink::NoteText => [0xf0, 0xe4, 0xbc],
        Ink::Wrong => [0xf0, 0x77, 0x77],
        Ink::Number => [0xe8, 0xea, 0xee],
        Ink::Label => [0xa4, 0xa9, 0xb4],
        Ink::Grid => [0x3a, 0x3c, 0x42],
        Ink::Bar => [0x33, 0x8c, 0xed],
        Ink::Second => [0xea, 0x7a, 0x3c],
        Ink::Third => [0xde, 0xba, 0xd2],
        Ink::Mark => [0xdc, 0xde, 0xe2],
        Ink::Low => [0x45, 0x70, 0xad],
        Ink::Middle => [0x5a, 0x98, 0xe6],
        Ink::High => [0xbf, 0xdb, 0xfb],
    })
}
