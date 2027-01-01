//! A table that shows any number of rows.
//!
//! Only what is visible is drawn, so ten million rows cost no more than fifty.
//! It keeps its own place in the table: egui's scroll areas count in 32-bit
//! numbers, which are too coarse to move by single pixels from about a million
//! rows on.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use egui::{Align2, Color32, FontId, Id, Key, Modifiers, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::tokens::{SEMIBOLD, color, size, space};

/// The height of a row.
pub const GRID_ROW: f32 = 22.0;
const HEAD: f32 = 24.0;
/// The same where titles have two lines.
const TALL: f32 = 40.0;
const BAR: f32 = 11.0;
const PAD: f32 = space::M - 2.0;
const NARROWEST: f32 = 32.0;

/// A column of a [`Grid`].
#[derive(Clone, Debug, Default)]
pub struct GridColumn {
    pub title: String,
    /// How wide it is at first. As wide as its title if that needs more.
    pub width: f32,
    /// Its contents stand on the right, as numbers do.
    pub right: bool,
    /// Whether the rows are sorted by it, and if so, whether the highest come first.
    pub sorted: Option<bool>,
    /// What a press on its title does, in words. Without this, the title can't be pressed.
    pub press: String,
    /// Shown when pointing at the title.
    pub about: String,
}

/// How the text of a cell looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Plain,
    /// Digits that stand exactly below each other.
    Number,
    Strong,
    Weak,
}

/// What one cell shows. It is empty and plain to begin with.
#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub text: String,
    pub look: Look,
    pub ink: Option<Color32>,
    pub fill: Option<Color32>,
}

impl Cell {
    pub fn set(&mut self, text: &str, look: Look) {
        self.text.clear();
        self.text.push_str(text);
        self.look = look;
    }
}

/// A cell, by its row and column.
pub type Place = (usize, usize);

/// Where a person is in a table, and what they have selected there.
#[derive(Clone, Debug, Default)]
pub struct GridState {
    /// How far it is scrolled, in points. 64 bits are exact for any table.
    y: f64,
    x: f32,
    widths: Vec<f32>,
    /// The columns those widths are for, and how wide they were meant to be.
    titles: Vec<String>,
    meant: Vec<f32>,
    /// Where each column starts.
    starts: Vec<f32>,
    /// The cell the keyboard moves, and the opposite corner of the selected cells.
    pub cursor: Option<Place>,
    anchor: Place,
    /// Brought into view in the next frame.
    reveal: Option<(Option<usize>, Option<usize>)>,
    /// Where in the bar's handle a person holds it.
    held: Option<f64>,
}

/// The selected cells: rows, then columns.
pub type Cells = (RangeInclusive<usize>, RangeInclusive<usize>);

impl GridState {
    pub fn selected(&self) -> Option<Cells> {
        let ((row, column), (r, c)) = (self.cursor?, self.anchor);
        Some((row.min(r)..=row.max(r), column.min(c)..=column.max(c)))
    }

    pub fn select(&mut self, at: Place) {
        (self.cursor, self.anchor) = (Some(at), at);
    }

    /// Selects from the anchor to this cell.
    pub fn extend(&mut self, to: Place) {
        if self.cursor.is_none() {
            self.anchor = to;
        }
        self.cursor = Some(to);
    }

    pub fn select_none(&mut self) {
        self.cursor = None;
    }

    /// Brings a row or a column into view.
    pub fn reveal(&mut self, row: Option<usize>, column: Option<usize>) {
        self.reveal = Some((row, column));
    }

    pub fn to_top(&mut self) {
        self.y = 0.0;
    }

    /// The first row in view.
    pub fn first_row(&self) -> usize {
        (self.y / f64::from(GRID_ROW)) as usize
    }

    fn fit(&mut self, ui: &Ui, columns: &[GridColumn], two_lines: bool) {
        let same = self.titles.len() == columns.len() && self.titles.iter().zip(&self.meant).zip(columns).all(|((title, meant), c)| *title == c.title && *meant == c.width);
        if !same {
            let title = |c: &GridColumn| if two_lines { halved_width(ui, &c.title) } else { title_width(ui, &c.title) };
            let usual = |c: &GridColumn, meant: f32| meant.max(title(c) + 2.0 * PAD + if c.press.is_empty() { 0.0 } else { size::ICON });
            // Columns that are still there keep the width a person gave them.
            let old: std::collections::HashMap<&str, (f32, f32)> = self.titles.iter().map(String::as_str).zip(self.meant.iter().copied().zip(self.widths.iter().copied())).collect();
            let width = |c: &GridColumn| match old.get(c.title.as_str()) {
                Some((meant, width)) if *width != usual(c, *meant) => *width,
                _ => usual(c, c.width),
            };
            self.widths = columns.iter().map(width).collect();
            self.titles = columns.iter().map(|c| c.title.clone()).collect();
            self.meant = columns.iter().map(|c| c.width).collect();
            self.starts.clear();
        }
        if self.starts.len() != columns.len() + 1 {
            self.starts = std::iter::once(0.0)
                .chain(self.widths.iter().scan(0.0, |end, w| {
                    *end += w;
                    Some(*end)
                }))
                .collect();
        }
    }

    fn widen(&mut self, column: usize, width: f32) {
        self.widths[column] = width.clamp(NARROWEST, 1200.0);
        self.starts.clear();
    }

    /// The column at this distance from the left end of all columns.
    fn column_at(&self, x: f32) -> usize {
        self.starts.partition_point(|start| *start <= x).saturating_sub(1).min(self.widths.len().saturating_sub(1))
    }
}

fn title_width(ui: &Ui, title: &str) -> f32 {
    ui.fonts_mut(|f| f.layout_no_wrap(title.into(), FontId::new(size::LABEL, egui::FontFamily::Name(SEMIBOLD.into())), Color32::WHITE).size().x)
}

/// How much room a title needs in two lines, or in one if it is a single word.
fn halved_width(ui: &Ui, title: &str) -> f32 {
    halved(ui, title).map_or_else(|| title_width(ui, title), |(_, width)| width)
}

/// The space at which two lines need the least room, and how much that is.
fn halved(ui: &Ui, title: &str) -> Option<(usize, f32)> {
    let halves = title.match_indices(' ').map(|(at, _)| (at, title_width(ui, &title[..at]).max(title_width(ui, &title[at + 1..])) + 1.0));
    halves.min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Rows picked from a list: one, several, or none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    set: BTreeSet<usize>,
    /// The row picked last, from which Shift reaches to the next.
    from: usize,
    at: usize,
}

impl Picked {
    pub fn one(row: usize) -> Self {
        Self { set: BTreeSet::from([row]), from: row, at: row }
    }

    pub fn these(rows: impl IntoIterator<Item = usize>) -> Self {
        let set: BTreeSet<usize> = rows.into_iter().collect();
        let first = set.first().copied().unwrap_or(0);
        Self { set, from: first, at: first }
    }

    pub fn has(&self, row: usize) -> bool {
        self.set.contains(&row)
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.set.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.set.len()
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    /// As a press on a row does it: alone, one more or less with Cmd or Ctrl,
    /// and all in between with Shift.
    pub fn press(&mut self, row: usize, keys: Modifiers) {
        if keys.shift && !self.set.is_empty() {
            self.set = (self.from.min(row)..=self.from.max(row)).collect();
        } else if keys.command {
            if !self.set.remove(&row) {
                self.set.insert(row);
            }
            self.from = row;
        } else {
            self.set = BTreeSet::from([row]);
            self.from = row;
        }
        self.at = row;
    }
}

/// What a person did in a table.
#[derive(Debug, Default)]
pub struct GridResponse {
    /// The title of this column was pressed, with these keys held.
    pub title: Option<(usize, Modifiers)>,
    /// A cell was pressed, or reached with the keyboard.
    pub moved: Option<Place>,
    pub double_clicked: Option<Place>,
    /// The selected cells are to be copied.
    pub copy: Option<Cells>,
    /// The rows in view.
    pub shown: std::ops::Range<usize>,
}

type Menu<'a, T> = Box<dyn FnMut(&mut Ui, T) + 'a>;

/// A table with a title above each column.
pub struct Grid<'a> {
    name: &'a str,
    rows: usize,
    columns: &'a [GridColumn],
    /// This many columns on the left stay in place.
    frozen: usize,
    /// The first column only numbers the rows.
    numbered: bool,
    /// Titles may have two lines.
    two_lines: bool,
    picked: Option<&'a mut Picked>,
    title_menu: Option<Menu<'a, usize>>,
    cell_menu: Option<Menu<'a, Place>>,
}

impl<'a> Grid<'a> {
    /// The name says what is in the table, such as "Answers".
    pub fn new(name: &'a str, rows: usize, columns: &'a [GridColumn]) -> Self {
        Self { name, rows, columns, frozen: 0, numbered: false, two_lines: false, picked: None, title_menu: None, cell_menu: None }
    }

    /// Keeps the first columns in place.
    pub fn frozen(mut self, columns: usize) -> Self {
        self.frozen = columns;
        self
    }

    /// The first column numbers the rows. It stays in place, and a press on it selects the whole row.
    pub fn numbered(mut self) -> Self {
        (self.numbered, self.frozen) = (true, 1);
        self
    }

    /// Puts long titles into two lines, so that columns aren't much wider than their contents.
    pub fn two_lines(mut self) -> Self {
        self.two_lines = true;
        self
    }

    /// Whole rows are picked instead of cells.
    pub fn picks(mut self, picked: &'a mut Picked) -> Self {
        self.picked = Some(picked);
        self
    }

    /// What a right-click on a title offers.
    pub fn title_menu(mut self, menu: impl FnMut(&mut Ui, usize) + 'a) -> Self {
        self.title_menu = Some(Box::new(menu));
        self
    }

    /// What a right-click on a cell offers.
    pub fn cell_menu(mut self, menu: impl FnMut(&mut Ui, Place) + 'a) -> Self {
        self.cell_menu = Some(Box::new(menu));
        self
    }

    /// Draws the table into the room there is. `cell` fills in the cell of a row and a column.
    pub fn show(mut self, ui: &mut Ui, state: &mut GridState, mut cell: impl FnMut(usize, usize, &mut Cell)) -> GridResponse {
        let mut done = GridResponse::default();
        let room = ui.available_rect_before_wrap();
        ui.allocate_rect(room, Sense::hover());
        if self.columns.is_empty() || !room.is_positive() {
            return done;
        }
        state.fit(ui, self.columns, self.two_lines);
        let tall = self.two_lines && self.columns.iter().zip(&state.widths).any(|(c, width)| title_width(ui, &c.title) + 2.0 * PAD > *width + 0.5);
        let top = if tall { TALL } else { HEAD };
        let frozen = self.frozen.min(self.columns.len());
        let (still, all) = (state.starts[frozen], state.starts[self.columns.len()]);
        let height = self.rows as f64 * f64::from(GRID_ROW);

        // A bar takes room from the table, which can make the other one necessary.
        let mut inner = room.size() - vec2(0.0, top);
        let mut bars = [false, false];
        for _ in 0..2 {
            bars = [all > inner.x, height > f64::from(inner.y)];
            inner = room.size() - vec2(if bars[1] { BAR } else { 0.0 }, top + if bars[0] { BAR } else { 0.0 });
        }
        let body = Rect::from_min_size(room.min + vec2(0.0, top), inner.max(Vec2::ZERO));
        let head = Rect::from_min_size(room.min, vec2(body.width(), top));
        let most = (f64::from((all - body.width()).max(0.0)), (height - f64::from(body.height())).max(0.0));

        let id = ui.scope_id().with(("grid", self.name));
        let response = ui.interact(body, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Table, true, format!("{}: {} × {}", self.name, self.rows, self.columns.len())));
        if ui.rect_contains_pointer(Rect::from_min_max(head.min, body.max)) {
            let turned = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
            state.y -= f64::from(turned.y);
            state.x -= turned.x;
        }

        let frame = Frame { body, head, frozen, still };
        self.keyboard(ui, state, &frame, &response, &mut done);
        self.pointer(ui, state, &frame, &response, &mut done);
        frame.reveal(state, self.rows);
        state.y = state.y.clamp(0.0, most.1);
        state.x = state.x.clamp(0.0, most.0 as f32);

        done.shown = self.rows_in_view(state, body);
        self.cells(ui, state, &frame, done.shown.clone(), &response, &mut cell);
        self.titles(ui, state, &frame, &done.shown, &mut cell, &mut done.title);
        if bars[1] {
            let track = Rect::from_min_max(pos2(body.right(), body.top()), pos2(room.right(), body.bottom()));
            let rows = self.rows;
            bar(ui, id.with("down"), track, true, &format!("{}: scroll up and down", self.name), &mut state.y, f64::from(body.height()), height, &mut state.held, |y| {
                format!("Row {} of {}", (y / f64::from(GRID_ROW)) as usize + 1, rows)
            });
        }
        if bars[0] {
            let track = Rect::from_min_max(pos2(body.left() + still, body.bottom()), pos2(body.right(), room.bottom()));
            let mut x = f64::from(state.x);
            bar(ui, id.with("across"), track, false, &format!("{}: scroll left and right", self.name), &mut x, f64::from(body.width() - still), f64::from(all - still), &mut state.held, |_| {
                String::new()
            });
            state.x = x as f32;
        }
        if let Some(menu) = &mut self.cell_menu {
            let at = response.interact_pointer_pos().and_then(|p| frame.at(state, p, self.rows));
            // Asked before egui's memory is open: both need the same lock, and
            // would wait for each other for ever.
            let clicked = response.secondary_clicked();
            let kept = ui.data_mut(|d| {
                let kept = d.get_temp_mut_or_default::<Option<Place>>(id.with("menu"));
                if clicked {
                    // A row's number has nothing to offer.
                    *kept = at.filter(|(_, column)| !self.numbered || *column > 0);
                }
                *kept
            });
            if let Some(at) = kept {
                response.context_menu(|ui| menu(ui, at));
            }
        }
        done
    }

    fn rows_in_view(&self, state: &GridState, body: Rect) -> std::ops::Range<usize> {
        let first = state.first_row().min(self.rows);
        let last = ((state.y + f64::from(body.height())) / f64::from(GRID_ROW)).ceil() as usize;
        first..last.min(self.rows)
    }

    fn keyboard(&mut self, ui: &Ui, state: &mut GridState, frame: &Frame, response: &egui::Response, done: &mut GridResponse) {
        if !response.has_focus() || self.rows == 0 {
            return;
        }
        let arrows = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        let (last_row, last_column) = (self.rows - 1, self.columns.len() - 1);
        let first_column = usize::from(self.numbered);
        let page = ((frame.body.height() / GRID_ROW) as usize).saturating_sub(1).max(1);
        let events = ui.input(|i| i.events.clone());
        for event in events {
            if matches!(event, egui::Event::Copy) {
                done.copy = state.selected();
            }
            let egui::Event::Key { key, pressed: true, modifiers: keys, .. } = event else { continue };
            if key == Key::A && keys.command {
                if let Some(picked) = &mut self.picked {
                    **picked = Picked::these(0..self.rows);
                } else {
                    (state.anchor, state.cursor) = ((0, first_column), Some((last_row, last_column)));
                }
                continue;
            }
            let (row, column) = match &self.picked {
                Some(picked) => (picked.at.min(last_row), 0),
                None => state.cursor.map_or((0, first_column), |(r, c)| (r.min(last_row), c.min(last_column))),
            };
            let far = keys.command;
            let to = match key {
                Key::ArrowUp => (if far { 0 } else { row.saturating_sub(1) }, column),
                Key::ArrowDown => (if far { last_row } else { (row + 1).min(last_row) }, column),
                Key::ArrowLeft => (row, if far { first_column } else { column.saturating_sub(1).max(first_column) }),
                Key::ArrowRight => (row, if far { last_column } else { (column + 1).min(last_column) }),
                Key::PageUp => (row.saturating_sub(page), column),
                Key::PageDown => ((row + page).min(last_row), column),
                Key::Home => (if far { 0 } else { row }, first_column),
                Key::End => (if far { last_row } else { row }, last_column),
                _ => continue,
            };
            if let Some(picked) = &mut self.picked {
                if to.0 == row && !picked.is_empty() {
                    continue;
                }
                picked.press(to.0, Modifiers { command: false, ..keys });
                state.reveal(Some(to.0), None);
            } else {
                if keys.shift {
                    state.extend(to)
                } else {
                    state.select(to)
                }
                state.reveal(Some(to.0), Some(to.1));
            }
            done.moved = Some(to);
        }
    }

    fn pointer(&mut self, ui: &Ui, state: &mut GridState, frame: &Frame, response: &egui::Response, done: &mut GridResponse) {
        let pressed = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed());
        let Some(pointer) = response.interact_pointer_pos() else { return };
        // Asked for again, it would forget which keys the table keeps.
        if (pressed || response.clicked()) && !response.has_focus() {
            response.request_focus();
        }
        let Some(at) = frame.at(state, pointer, self.rows) else {
            if pressed && self.picked.is_none() {
                state.select_none();
            }
            return;
        };
        let keys = ui.input(|i| i.modifiers);
        let right = ui.input(|i| i.pointer.secondary_pressed() || i.pointer.secondary_down());
        if let Some(picked) = &mut self.picked {
            // A right-click on something picked is meant for all that is picked.
            if response.clicked() || (pressed && right && !picked.has(at.0)) {
                picked.press(at.0, keys);
                done.moved = Some(at);
            }
        } else {
            let inside = state.selected().is_some_and(|(r, c)| r.contains(&at.0) && c.contains(&at.1));
            let whole_row = self.numbered && at.1 == 0;
            let last = self.columns.len() - 1;
            if pressed && !(right && inside) {
                match (keys.shift, whole_row) {
                    (true, true) => {
                        state.anchor.1 = last;
                        state.extend((at.0, 1));
                    }
                    (true, false) => state.extend(at),
                    (false, true) => {
                        state.select((at.0, 1));
                        state.anchor.1 = last;
                    }
                    (false, false) => state.select(at),
                }
                done.moved = Some(at);
            } else if response.dragged() && !right {
                let rows = state.anchor.1 == last && state.cursor.is_some_and(|c| c.1 == 1) && self.numbered && frame.is_still(pointer);
                state.extend(if rows { (at.0, 1) } else { (at.0, at.1.max(usize::from(self.numbered))) });
                // Beyond the edge, it moves along.
                if !frame.body.contains(pointer) {
                    let by = pointer - frame.body.clamp(pointer);
                    state.y += f64::from(by.y * 0.5);
                    state.x += by.x * 0.5;
                    ui.ctx().request_repaint();
                }
                done.moved = state.cursor;
            }
        }
        if response.double_clicked() {
            done.double_clicked = Some(at);
        }
    }

    fn cells(&self, ui: &Ui, state: &GridState, frame: &Frame, shown: std::ops::Range<usize>, response: &egui::Response, cell: &mut impl FnMut(usize, usize, &mut Cell)) {
        let body = frame.body;
        let line = Stroke::new(1.0, color::border_subtle(ui).gamma_multiply(0.7));
        let (all, moving, still) = (ui.painter_at(body), ui.painter_at(frame.moving()), ui.painter_at(frame.staying()));
        let top = |row: usize| body.top() + (row as f64 * f64::from(GRID_ROW) - state.y) as f32;
        let selected = if self.picked.is_none() { state.selected() } else { None };
        let hovered = response.hover_pos().filter(|_| self.picked.is_some()).and_then(|p| frame.at(state, p, self.rows));
        let first = state.column_at(state.x + frame.still).max(frame.frozen);
        let columns = || (0..frame.frozen).chain((first..self.columns.len()).take_while(|c| state.starts[*c] - state.x < body.width()));
        let readable = ui.ctx().accesskit_node_builder(response.id, |_| ()).is_some();
        let end = (body.left() + state.starts[self.columns.len()] - state.x).min(body.right());
        let focus = response.has_focus();
        let mut now = Cell::default();
        for row in shown.clone() {
            let across = Rect::from_min_size(pos2(body.left(), top(row)), vec2(end - body.left(), GRID_ROW));
            let picked = self.picked.as_ref().is_some_and(|p| p.has(row));
            if picked {
                all.rect_filled(across, 0.0, color::accent_soft(ui));
            } else if hovered.is_some_and(|at| at.0 == row) {
                all.rect_filled(across, 0.0, color::row_hover(ui));
            }
            all.hline(across.x_range(), across.bottom(), line);
            let mut said = String::new();
            for column in columns() {
                let painter = if column < frame.frozen { &still } else { &moving };
                let rect = Rect::from_min_size(pos2(body.left() + state.starts[column] - if column < frame.frozen { 0.0 } else { state.x }, across.top()), vec2(state.widths[column], GRID_ROW));
                now.text.clear();
                (now.look, now.ink, now.fill) = (Look::Plain, None, None);
                cell(row, column, &mut now);
                if let Some(fill) = now.fill {
                    painter.rect_filled(rect, 0.0, fill);
                }
                if selected.as_ref().is_some_and(|(r, c)| r.contains(&row) && c.contains(&column)) {
                    painter.rect_filled(rect, 0.0, color::accent_soft(ui));
                }
                let number = self.numbered && column == 0;
                if number {
                    now.look = Look::Weak;
                }
                write(ui, painter, rect, &now, self.columns[column].right || number);
                if readable && !now.text.is_empty() {
                    if !said.is_empty() {
                        said.push_str(" · ");
                    }
                    if !self.columns[column].title.is_empty() {
                        said.push_str(&self.columns[column].title);
                        said.push_str(": ");
                    }
                    said.push_str(&now.text);
                }
            }
            if readable {
                let label = if self.numbered { said.replacen(" · ", ": ", 1) } else { said };
                let seen = ui.interact(across.intersect(body), response.id.with(("row", row)), Sense::hover());
                seen.widget_info(|| match &self.picked {
                    Some(_) => WidgetInfo::selected(Role::Row, true, picked, &label),
                    None => WidgetInfo::labeled(Role::Row, true, &label),
                });
            }
        }
        for column in columns() {
            let (painter, x) = if column < frame.frozen { (&still, 0.0) } else { (&moving, state.x) };
            painter.vline(body.left() + state.starts[column + 1] - x - 0.5, egui::Rangef::new(body.top(), top(shown.end).min(body.bottom())), line);
        }
        if frame.frozen > 0 && state.x > 0.0 {
            all.vline(body.left() + frame.still, body.y_range(), Stroke::new(1.0, color::border_default(ui)));
        }
        if let Some((row, column)) = state.cursor.filter(|(r, c)| self.picked.is_none() && shown.contains(r) && *c < self.columns.len()) {
            let painter = if column < frame.frozen { &still } else { &moving };
            let left = body.left() + state.starts[column] - if column < frame.frozen { 0.0 } else { state.x };
            let rect = Rect::from_min_size(pos2(left, top(row)), vec2(state.widths[column], GRID_ROW));
            let edge = if focus { color::accent_indicator(ui) } else { color::border_strong(ui) };
            painter.rect_stroke(rect, 0.0, Stroke::new(1.5, edge), egui::StrokeKind::Inside);
        }
    }

    fn titles(&mut self, ui: &mut Ui, state: &mut GridState, frame: &Frame, shown: &std::ops::Range<usize>, cell: &mut impl FnMut(usize, usize, &mut Cell), pressed: &mut Option<(usize, Modifiers)>) {
        let head = frame.head;
        ui.painter().rect_filled(head, 0.0, color::surface_subtle(ui));
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, color::border_default(ui)));
        let first = state.column_at(state.x + frame.still).max(frame.frozen);
        let shown_columns: Vec<usize> = (first..self.columns.len()).take_while(|c| state.starts[*c] - state.x < head.width()).chain(0..frame.frozen).collect();
        for column in shown_columns {
            let stays = column < frame.frozen;
            let clip = if stays { head.with_max_x(head.left() + frame.still) } else { head.with_min_x(head.left() + frame.still) };
            let left = head.left() + state.starts[column] - if stays { 0.0 } else { state.x };
            let rect = Rect::from_min_size(pos2(left, head.top()), vec2(state.widths[column], head.height()));
            let painter = ui.painter_at(clip);
            let c = &self.columns[column];
            let id = ui.scope_id().with((self.name, "title", column));
            let name = if c.title.is_empty() { format!("Column {}", column + 1) } else { c.title.clone() };
            let can = !c.press.is_empty();
            let r = ui.interact(rect.intersect(clip), id, if can { Sense::click() } else { Sense::hover() });
            if can {
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &c.press));
                if r.hovered() {
                    painter.rect_filled(rect, 0.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                if r.clicked() {
                    *pressed = Some((column, ui.input(|i| i.modifiers)));
                }
            } else if !c.title.is_empty() {
                crate::names::name_text(&r, &c.title);
            }
            let ink = if can && r.hovered() { color::ink_strong(ui) } else { color::ink_primary(ui) };
            let arrow = if c.sorted.is_some() { size::ICON } else { 0.0 };
            if let Some(descending) = c.sorted {
                let icon = crate::icons::icon(if descending { "arrow-down" } else { "arrow-up" });
                painter.text(rect.right_center() - vec2(PAD - 2.0, 0.0), Align2::RIGHT_CENTER, icon, FontId::proportional(size::SMALL), color::accent_indicator(ui));
            }
            let font = FontId::new(size::LABEL, egui::FontFamily::Name(SEMIBOLD.into()));
            let most = (rect.width() - 2.0 * PAD - arrow).max(1.0);
            let mut text = c.title.clone();
            if head.height() > HEAD
                && title_width(ui, &text) > most
                && let Some((at, _)) = halved(ui, &text)
            {
                text.replace_range(at..=at, "\n");
            }
            let two = text.contains('\n');
            let mut job = egui::text::LayoutJob::simple_singleline(text, font, ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(most);
            if two {
                job.break_on_newline = true;
                job.wrap.max_rows = 2;
                job.wrap.break_anywhere = false;
            }
            job.halign = if c.right { egui::Align::RIGHT } else { egui::Align::LEFT };
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let x = if c.right { rect.right() - PAD - arrow } else { rect.left() + PAD };
            painter.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
            painter.vline(rect.right() - 0.5, rect.y_range().shrink(space::S + 1.0), Stroke::new(1.0, color::border_default(ui)));
            let r = if c.about.is_empty() { r } else { r.on_hover_text(&c.about) };
            if let Some(menu) = &mut self.title_menu {
                r.context_menu(|ui| menu(ui, column));
            }

            // The edge on its right makes it wider.
            let edge = Rect::from_x_y_ranges(rect.right() - 3.0..=rect.right() + 3.0, rect.y_range()).intersect(clip);
            if !edge.is_positive() {
                continue;
            }
            let handle = ui.interact(edge, id.with("width"), Sense::click_and_drag());
            handle.widget_info(|| WidgetInfo::labeled(Role::Splitter, true, format!("Width of {name}")));
            if handle.hovered() || handle.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                painter.vline(rect.right() - 0.5, rect.y_range(), Stroke::new(2.0, color::accent_indicator(ui)));
            }
            if let Some(pointer) = handle.interact_pointer_pos().filter(|_| handle.dragged()) {
                state.widen(column, pointer.x - rect.left());
            } else if handle.double_clicked() {
                // As wide as what is in view needs.
                let title = &self.columns[column].title;
                let mut widest = if self.two_lines { halved_width(ui, title) } else { title_width(ui, title) } + arrow;
                let mut now = Cell::default();
                for row in shown.clone() {
                    now.text.clear();
                    cell(row, column, &mut now);
                    widest = widest.max(ui.fonts_mut(|f| f.layout_no_wrap(now.text.clone(), font_of(now.look), Color32::WHITE).size().x));
                }
                state.widen(column, widest + 2.0 * PAD + 1.0);
            }
            if state.starts.is_empty() {
                state.fit(ui, self.columns, self.two_lines);
                ui.ctx().request_repaint();
            }
        }
    }
}

/// Where the parts of the table are in this frame.
struct Frame {
    body: Rect,
    head: Rect,
    frozen: usize,
    /// How wide the columns are that stay in place.
    still: f32,
}

impl Frame {
    fn moving(&self) -> Rect {
        self.body.with_min_x((self.body.left() + self.still).min(self.body.right()))
    }

    fn staying(&self) -> Rect {
        self.body.with_max_x((self.body.left() + self.still).min(self.body.right()))
    }

    fn is_still(&self, p: Pos2) -> bool {
        p.x < self.body.left() + self.still
    }

    /// The cell at this point, or the nearest one. None below the last row.
    fn at(&self, state: &GridState, p: Pos2, rows: usize) -> Option<Place> {
        let inside = self.body.clamp(p);
        let row = ((state.y + f64::from(inside.y - self.body.top())) / f64::from(GRID_ROW)) as usize;
        if rows == 0 || (row >= rows && self.body.contains(p)) {
            return None;
        }
        let x = inside.x - self.body.left() + if self.is_still(inside) { 0.0 } else { state.x };
        if self.body.contains(p) && x > state.starts[state.widths.len()] {
            return None;
        }
        Some((row.min(rows - 1), state.column_at(x)))
    }

    fn reveal(&self, state: &mut GridState, rows: usize) {
        let Some((row, column)) = state.reveal.take() else { return };
        if let Some(row) = row.filter(|r| *r < rows) {
            let top = row as f64 * f64::from(GRID_ROW);
            state.y = state.y.min(top).max(top + f64::from(GRID_ROW) - f64::from(self.body.height()));
        }
        if let Some(column) = column.filter(|c| *c >= self.frozen && *c < state.widths.len()) {
            let (left, right) = (state.starts[column], state.starts[column + 1]);
            state.x = state.x.max(right - self.body.width()).min(left - self.still);
        }
    }
}

fn font_of(look: Look) -> FontId {
    match look {
        Look::Number => FontId::monospace(size::MONO),
        Look::Strong => FontId::new(size::LABEL, egui::FontFamily::Name(SEMIBOLD.into())),
        Look::Plain | Look::Weak => FontId::proportional(size::LABEL),
    }
}

fn write(ui: &Ui, painter: &egui::Painter, rect: Rect, cell: &Cell, right: bool) {
    if cell.text.is_empty() {
        return;
    }
    let ink = cell.ink.unwrap_or_else(|| if cell.look == Look::Weak { color::ink_tertiary(ui) } else { color::ink_primary(ui) });
    let room = rect.width() - 2.0 * PAD;
    let font = font_of(cell.look);
    // Line breaks in an answer would make its row higher.
    let text = if cell.text.contains(['\n', '\r', '\t']) { cell.text.replace(['\n', '\r', '\t'], " ") } else { cell.text.clone() };
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, ink);
    // Cutting text off takes longer than writing it, and is seldom needed.
    if cell.text.len() as f32 * size::BODY > room {
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(1.0));
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let x = if right { rect.right() - PAD - galley.size().x } else { rect.left() + PAD };
    painter.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
}

/// A scroll bar. `at` is how far it is scrolled, of `all` points of which `seen` are in view.
#[allow(clippy::too_many_arguments)]
fn bar(ui: &Ui, id: Id, track: Rect, down: bool, name: &str, at: &mut f64, seen: f64, all: f64, held: &mut Option<f64>, says: impl Fn(f64) -> String) {
    if !track.is_positive() || all <= seen {
        return;
    }
    let length = f64::from(if down { track.height() } else { track.width() });
    let handle = (length * seen / all).clamp(28.0f64.min(length), length);
    let (most, room) = (all - seen, length - handle);
    let r = ui.interact(track, id, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(Role::ScrollBar, true, name));
    if let Some(pointer) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() && room > 0.0) {
        let along = f64::from(if down { pointer.y - track.top() } else { pointer.x - track.left() });
        let start = *at / most * room;
        // Pressed beside the handle, it comes to the pointer.
        let hold = *held.get_or_insert(if (start..start + handle).contains(&along) { along - start } else { handle / 2.0 });
        *at = ((along - hold) / room * most).clamp(0.0, most);
        let said = says(*at);
        if !said.is_empty() {
            r.show_tooltip_ui(|ui| {
                ui.label(said);
            });
        }
    } else if r.drag_stopped() || r.clicked() {
        *held = None;
    }
    let start = if most > 0.0 { *at / most * room } else { 0.0 } as f32;
    let rect = if down {
        Rect::from_min_size(track.min + vec2(0.0, start), vec2(track.width(), handle as f32))
    } else {
        Rect::from_min_size(track.min + vec2(start, 0.0), vec2(handle as f32, track.height()))
    };
    let busy = r.hovered() || r.is_pointer_button_down_on();
    let ink = if busy { color::border_strong(ui) } else { color::border_default(ui) };
    ui.painter().rect_filled(rect.shrink(if busy { 2.0 } else { 3.0 }), 99.0, ink);
}

#[cfg(test)]
mod tests {
    use egui::{Event, PointerButton, RawInput};

    use super::*;

    struct Table {
        ctx: egui::Context,
        state: GridState,
        picked: Option<Picked>,
        rows: usize,
        columns: Vec<GridColumn>,
        time: f64,
        /// How many cells were asked for in the last frame.
        asked: usize,
    }

    const SCREEN: Vec2 = vec2(600.0, 400.0);

    impl Table {
        fn new(rows: usize, columns: usize) -> Self {
            let ctx = egui::Context::default();
            crate::apply(&ctx);
            let mut columns: Vec<GridColumn> = (0..columns).map(|c| GridColumn { title: format!("c{c}"), width: 80.0, right: true, press: format!("Sort by c{c}"), ..Default::default() }).collect();
            columns[0] = GridColumn { width: 60.0, ..Default::default() };
            let mut me = Self { ctx, state: GridState::default(), picked: None, rows, columns, time: 0.0, asked: 0 };
            me.frame(vec![]);
            me
        }

        fn frame(&mut self, events: Vec<Event>) -> GridResponse {
            self.time += 1.0 / 60.0;
            let held = events.iter().rev().find_map(|e| match e {
                Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } => Some(*modifiers),
                _ => None,
            });
            let events = std::iter::once(Event::ModifiersChanged(held.unwrap_or_default())).chain(events).collect();
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)), time: Some(self.time), events, focused: true, ..Default::default() };
            let mut done = None;
            let (state, picked, rows, columns, asked) = (&mut self.state, &mut self.picked, self.rows, &self.columns, &mut self.asked);
            *asked = 0;
            let mut out = self.ctx.run_ui(input, |ui| {
                let grid = Grid::new("Answers", rows, columns);
                let grid = match picked {
                    Some(picked) => grid.picks(picked),
                    None => grid.numbered(),
                };
                done = Some(grid.show(ui, state, |r, c, cell| {
                    *asked += 1;
                    cell.set(&if c == 0 { (r + 1).to_string() } else { format!("{r}.{c}") }, Look::Number);
                }));
            });
            out.textures_delta.clear();
            done.unwrap()
        }

        fn press(&mut self, x: f32, y: f32, modifiers: Modifiers) -> GridResponse {
            let pos = pos2(x, y);
            let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
            self.time += 1.0;
            self.frame(vec![Event::PointerMoved(pos)]);
            let down = self.frame(vec![button(true)]);
            let up = self.frame(vec![button(false)]);
            GridResponse { title: down.title.or(up.title), moved: down.moved.or(up.moved), ..up }
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) -> GridResponse {
            self.frame(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }])
        }

        fn wheel(&mut self, delta: Vec2) {
            let turned = Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE };
            self.frame(vec![Event::PointerMoved(pos2(300.0, 200.0)), turned]);
            for _ in 0..30 {
                self.frame(vec![]);
            }
        }
    }

    const PLAIN: Modifiers = Modifiers::NONE;

    #[test]
    fn ten_million_rows_cost_no_more_than_fifty() {
        let mut small = Table::new(50, 30);
        let mut large = Table::new(10_000_000, 30);
        small.frame(vec![]);
        large.frame(vec![]);
        assert!(large.asked <= small.asked + 30 && large.asked < 200, "{} and {}", small.asked, large.asked);
    }

    #[test]
    fn it_moves_by_single_points_however_far_down() {
        let mut t = Table::new(10_000_000, 5);
        t.state.y = 9_000_000.0 * f64::from(GRID_ROW);
        let before = t.state.y;
        for _ in 0..10 {
            t.wheel(vec2(0.0, -1.0));
        }
        assert!((t.state.y - before - 10.0).abs() < 0.01, "moved {}", t.state.y - before);
        t.wheel(vec2(0.0, -1e9));
        let shown = t.frame(vec![]).shown;
        assert_eq!(shown.end, 10_000_000, "the last row can be reached");
        assert!(t.state.y > before);
        t.wheel(vec2(0.0, 2e9));
        assert_eq!((t.state.y, t.frame(vec![]).shown.start), (0.0, 0));
    }

    #[test]
    fn cells_are_selected_with_the_pointer_and_the_keyboard() {
        let mut t = Table::new(1000, 20);
        // Below the titles, in the third row of the second column after the numbers.
        let at = t.press(60.0 + 80.0 + 10.0, HEAD + 2.5 * GRID_ROW, PLAIN).moved;
        assert_eq!((at, t.state.cursor), (Some((2, 2)), Some((2, 2))));
        t.key(Key::ArrowDown, PLAIN);
        t.key(Key::ArrowRight, PLAIN);
        assert_eq!(t.state.selected(), Some((3..=3, 3..=3)));
        t.key(Key::ArrowDown, Modifiers::SHIFT);
        t.key(Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(t.state.selected(), Some((3..=4, 2..=3)));
        assert_eq!(t.frame(vec![Event::Copy]).copy, Some((3..=4, 2..=3)));
        t.key(Key::End, Modifiers::COMMAND);
        let shown = t.frame(vec![]).shown;
        assert_eq!((t.state.cursor, shown.end), (Some((999, 19)), 1000), "it is brought into view");
        assert!(t.state.x > 0.0);
        t.key(Key::Home, Modifiers::COMMAND);
        assert_eq!((t.state.cursor, t.state.x, t.state.y), (Some((0, 1)), 0.0, 0.0));
        t.key(Key::PageDown, PLAIN);
        assert!(t.state.cursor.unwrap().0 > 10);
        t.key(Key::A, Modifiers::COMMAND);
        assert_eq!(t.state.selected(), Some((0..=999, 1..=19)));
        t.press(20.0, HEAD + 0.5 * GRID_ROW, PLAIN);
        assert_eq!(t.state.selected().unwrap().1, 1..=19, "a press on its number selects the row");
        t.press(20.0, HEAD + 3.5 * GRID_ROW, Modifiers::SHIFT);
        let (rows, columns) = t.state.selected().unwrap();
        assert_eq!((rows.count(), columns), (4, 1..=19));
    }

    #[test]
    fn titles_can_be_pressed_and_made_wider() {
        let mut t = Table::new(10, 4);
        assert_eq!(t.press(100.0, 10.0, PLAIN).title.map(|t| t.0), Some(1));
        assert_eq!(t.press(20.0, 10.0, PLAIN).title, None, "the numbers have no title");
        let edge = pos2(60.0 + 80.0, 10.0);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: PLAIN };
        t.frame(vec![Event::PointerMoved(edge)]);
        t.frame(vec![button(edge, true)]);
        for x in 1..=30 {
            t.frame(vec![Event::PointerMoved(edge + vec2(x as f32, 0.0))]);
        }
        t.frame(vec![button(edge + vec2(30.0, 0.0), false)]);
        assert!((t.state.widths[1] - 110.0).abs() < 1.0, "{:?}", t.state.widths);
        // It stays that wide when the columns change.
        t.columns.remove(2);
        t.frame(vec![]);
        assert!((t.state.widths[1] - 110.0).abs() < 1.0 && t.state.widths.len() == 3);
        // Others follow when they are meant to be wider.
        t.columns.iter_mut().for_each(|c| c.width = 140.0);
        t.frame(vec![]);
        assert!((t.state.widths[1] - 110.0).abs() < 1.0 && t.state.widths[2] == 140.0, "{:?}", t.state.widths);
    }

    #[test]
    fn rows_are_picked() {
        let mut t = Table::new(100, 4);
        t.picked = Some(Picked::default());
        let row = |n: f32| HEAD + (n + 0.5) * GRID_ROW;
        t.press(100.0, row(2.0), PLAIN);
        t.press(100.0, row(5.0), Modifiers::COMMAND);
        assert_eq!(t.picked.as_ref().unwrap().rows().collect::<Vec<_>>(), [2, 5]);
        t.press(100.0, row(7.0), Modifiers::SHIFT);
        assert_eq!(t.picked.as_ref().unwrap().rows().collect::<Vec<_>>(), [5, 6, 7]);
        t.press(100.0, row(6.0), Modifiers::COMMAND);
        assert_eq!(t.picked.as_ref().unwrap().rows().collect::<Vec<_>>(), [5, 7]);
        t.key(Key::ArrowDown, PLAIN);
        assert_eq!(t.picked.as_ref().unwrap().rows().collect::<Vec<_>>(), [7]);
        t.key(Key::A, Modifiers::COMMAND);
        assert_eq!(t.picked.as_ref().unwrap().len(), 100);
    }

    #[test]
    fn the_bar_reaches_every_part() {
        let mut t = Table::new(5_000_000, 4);
        let x = SCREEN.x - BAR / 2.0;
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: PLAIN };
        t.frame(vec![Event::PointerMoved(pos2(x, 60.0))]);
        t.frame(vec![button(pos2(x, HEAD + 5.0), true)]);
        for y in [100.0, 200.0, 400.0, 500.0] {
            t.frame(vec![Event::PointerMoved(pos2(x, y))]);
        }
        t.frame(vec![button(pos2(x, 500.0), false)]);
        assert_eq!(t.frame(vec![]).shown.end, 5_000_000);
    }

    #[test]
    fn every_row_in_view_can_be_read() {
        let mut t = Table::new(1000, 4);
        t.ctx.enable_accesskit();
        let mut read = Vec::new();
        for _ in 0..3 {
            t.time += 1.0;
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)), ..Default::default() };
            let (state, columns) = (&mut t.state, &t.columns);
            let mut out = t.ctx.run_ui(input, |ui| {
                Grid::new("Answers", 1000, columns).numbered().show(ui, state, |r, c, cell| cell.set(&if c == 0 { (r + 1).to_string() } else { format!("{r}.{c}") }, Look::Plain));
            });
            out.textures_delta.clear();
            let tree = out.platform_output.accesskit_update.unwrap();
            assert_eq!(crate::names::unnamed(&tree), Vec::<String>::new());
            read = tree.nodes.iter().filter(|(_, n)| n.role() == Role::Row).filter_map(|(_, n)| n.label().map(String::from)).collect();
        }
        assert!(read.contains(&"3: c1: 2.1 · c2: 2.2 · c3: 2.3".to_string()), "{read:?}");
        assert!(read.len() > 10 && read.len() < 30);
    }
}
