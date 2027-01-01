//! The models that are open: how each is looked at, what is selected in it,
//! and changing it.

use std::collections::HashSet;
use std::sync::Arc;

use mimamsa_model::{Model, One, Parts, Point, Problem};
use mimamsa_ui::Picked;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::app::{App, Front};
use crate::project::{Document, ModelSet, NO_MODEL};
use crate::settings::View;

/// What pressing the canvas does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Selects and moves things.
    #[default]
    Select,
    /// Puts a new construct where the canvas is pressed.
    Construct,
    /// Draws a path from one construct to another. Ending it on a path makes the construct a moderator of that path.
    Connect,
    /// Draws a covariance between two constructs, or between the errors of two indicators. Only for CB-SEM.
    Covary,
    /// Puts a note where the canvas is pressed.
    Note,
}

/// What the person is moving or drawing at this moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Hand {
    #[default]
    Empty,
    /// Moves what is selected, from where it was taken hold of.
    Move { from: Point },
    /// Moves it with the arrow keys, by this much so far.
    Nudge { by: Point },
    /// Selects everything inside. What was selected before stays with Shift.
    Frame { from: Point, before: Parts },
    /// Moves what the window shows of the canvas.
    Pan,
    /// Draws a line from this construct.
    Line { from: String },
    /// Draws one from the error of this indicator.
    Bow { from: One },
    /// Moves a bend of a path, by its number. A new one is put there first.
    Bend { path: (String, String), at: usize, new: bool },
}

/// A name or note that is being typed on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Typing {
    pub what: Named,
    pub text: String,
    /// Its field gets the keyboard in this frame.
    pub begin: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Named {
    Construct(String),
    /// By its number, from 1.
    Note(usize),
}

/// A model that is open.
pub struct Board {
    pub model: u64,
    /// How large things are drawn. 1 is their usual size.
    pub zoom: f32,
    /// What is in the middle of the canvas.
    pub centre: Point,
    /// All of it is brought into view when it is drawn next.
    pub fit: bool,
    pub picked: Parts,
    pub tool: Tool,
    pub(crate) hand: Hand,
    pub(crate) typing: Option<Typing>,
    /// Something is being added, which can be given its name or text at once.
    /// Holds what was selected before.
    pub(crate) adding: Option<Parts>,
    /// Where the menu was opened.
    pub(crate) menu: Point,
    /// The keyboard is for the canvas, as it was pressed last.
    pub(crate) keys: bool,
    /// The variables that are selected in the left sidebar.
    pub(crate) variables: Picked,
    /// What is wrong in the model, for the project as it was then.
    checked: Option<(Arc<Document>, Arc<Checked>)>,
}

/// What keeps a model from being calculated.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    pub problems: Vec<Problem>,
    /// The variables that can't be indicators.
    pub wrong: HashSet<String>,
}

pub const ZOOM: std::ops::RangeInclusive<f32> = 0.1..=4.0;

impl Board {
    fn new(model: u64) -> Self {
        Self {
            model,
            zoom: 1.0,
            centre: Point::default(),
            fit: true,
            picked: Parts::default(),
            tool: Tool::default(),
            hand: Hand::default(),
            typing: None,
            adding: None,
            menu: Point::default(),
            keys: true,
            variables: Picked::default(),
            checked: None,
        }
    }

    /// Lets a person type the name of a construct, or the text of a note.
    pub(crate) fn type_in(&mut self, what: Named, text: &str) {
        self.typing = Some(Typing { what, text: text.into(), begin: true });
    }
}

impl App {
    pub fn model(&self, id: u64) -> Result<&ModelSet, String> {
        self.project.as_ref().and_then(|p| p.document.model(id)).ok_or_else(|| NO_MODEL.into())
    }

    /// The model in front.
    pub fn board(&self) -> Option<&Board> {
        let Front::Model(id) = self.front? else { return None };
        self.boards.iter().find(|b| b.model == id)
    }

    pub(crate) fn board_mut(&mut self) -> Option<&mut Board> {
        let Front::Model(id) = self.front? else { return None };
        self.boards.iter_mut().find(|b| b.model == id)
    }

    /// The model of this name, or else the one in front.
    pub(crate) fn chosen_model(&self, name: &Option<String>) -> Result<u64, String> {
        let project = self.project.as_ref().ok_or("No project is open. Open or make one first.")?;
        match name {
            Some(name) => project.document.find_model(name).map(|m| m.id),
            None => self.board().map(|b| b.model).ok_or_else(|| "No model is open. Open one first, or say which one you mean.".into()),
        }
    }

    /// How this model is looked at. Opens it if it isn't open.
    pub(crate) fn board_for(&mut self, id: u64) -> Result<&mut Board, String> {
        self.model(id)?;
        let at = self.boards.iter().position(|b| b.model == id).unwrap_or_else(|| {
            self.boards.push(Board::new(id));
            self.boards.len() - 1
        });
        self.add_to_row(Front::Model(id));
        Ok(&mut self.boards[at])
    }

    /// Brings a model to the front.
    pub(crate) fn show_model(&mut self, id: u64) -> Result<(), String> {
        self.board_for(id)?.keys = true;
        self.front = Some(Front::Model(id));
        if matches!(self.settings.view, View::Data | View::Results) {
            self.settings.view = View::Models;
            self.write_settings();
        }
        Ok(())
    }

    /// Changes a model, as one step that can be undone.
    pub(crate) fn change_model<T>(&mut self, id: u64, what: impl Into<String>, edit: impl FnOnce(&mut Model) -> Result<T, String>) -> Result<T, String> {
        let result = self.project_mut()?.change(what, |d| edit(&mut d.model_mut(id)?.model))?;
        self.keep_picked();
        Ok(result)
    }

    /// What is wrong in an open model. Only looked for again after a change.
    pub(crate) fn checked(&mut self, id: u64) -> Arc<Checked> {
        let Some((project, board)) = self.project.as_mut().zip(self.boards.iter_mut().find(|b| b.model == id)) else { return Arc::default() };
        if let Some((of, found)) = &board.checked
            && Arc::ptr_eq(of, &project.document)
        {
            return found.clone();
        }
        let document = project.document.clone();
        let Some(set) = document.model(id) else { return Arc::default() };
        let found = Arc::new(project.check(set));
        board.checked = Some((document.clone(), found.clone()));
        found
    }

    /// Forgets what was selected and isn't there any more.
    pub(crate) fn keep_picked(&mut self) {
        let Some(project) = &self.project else { return };
        for board in &mut self.boards {
            let Some(set) = project.document.model(board.model) else { continue };
            board.picked.keep_known(&set.model);
            let here = board.typing.as_ref().is_none_or(|t| match &t.what {
                Named::Construct(name) => set.model.construct(name).is_some(),
                Named::Note(n) => *n <= set.model.notes.len(),
            });
            if !here {
                board.typing = None;
            }
        }
    }
}
