//! Commands for models.

use std::collections::HashSet;

use mimamsa_data::{Scale, count, listed, tidy};
use mimamsa_model::{Align, Constraint, Construct, Covariance, Ends, ErrorCovariance, Kind, Measurement, Model, Moderation, Note, One, Param, Parts, Point, Problem, Side, Weighting, by_name};
use mimamsa_stats::Pls;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::projects::project_status;
use super::{file, given, short};
use crate::app::{App, Front};
use crate::board::{Named, Tool, ZOOM};
use crate::command::{Command, Effect};
use crate::image::{self, Image};
use crate::jobs::Later;

pub(super) fn list() -> Vec<Command> {
    vec![
        Command::new(
            "create_model",
            "New model",
            Effect::Changes,
            "Makes a path model and opens it. It can be complete at once: give its constructs with their indicators, the paths between them, and moderators. Constructs without a place are arranged automatically. With `from_names`, each group of variables named alike, such as SAT1 to SAT3, becomes a construct.",
            create,
        ),
        Command::new(
            "read_model",
            "Read a model",
            Effect::Reads,
            "Gives everything in a model: its constructs with their indicators, its paths, moderators and notes, what is selected, and which problems keep it from being calculated.",
            |app, a: OneModel| {
                let id = app.chosen_model(&a.model)?;
                model_status(app, id)
            },
        ),
        Command::new("open_model", "Open a model", Effect::Changes, "Brings a model to the front of the window.", |app, a: ThisModel| {
            let id = app.chosen_model(&Some(a.model))?;
            app.show_model(id)?;
            model_status(app, id)
        }),
        Command::new("close_model", "Close a model", Effect::Changes, "Closes the tab of a model. The model stays in the project.", |app, a: OneModel| {
            let id = app.chosen_model(&a.model)?;
            app.close_tab(Front::Model(id));
            project_status(app)
        }),
        Command::new("rename_model", "Rename a model", Effect::Changes, "Gives a model another name.", |app, a: RenameModel| {
            let id = app.chosen_model(&a.model)?;
            let old = app.model(id)?.name.clone();
            app.project_mut()?.change(format!("Rename {old}"), |d| {
                if tidy(&a.new_name) != old {
                    if tidy(&a.new_name).is_empty() {
                        return Err("Give the model a name.".into());
                    }
                    d.model_mut(id)?.name = d.new_model_name(Some(&a.new_name), "")?;
                }
                Ok(())
            })?;
            model_status(app, id)
        }),
        Command::new(
            "copy_model",
            "Copy a model",
            Effect::Changes,
            "Makes a copy of a model and opens it, to try a variant without losing the first one, or to calculate the same model with the other method.",
            |app, a: CopyModel| {
                let id = app.chosen_model(&a.model)?;
                let mut set = app.model(id)?.clone();
                if let Some(kind) = a.kind {
                    set.model.set_kind(kind);
                }
                let new = app.project_mut()?.change(format!("Copy {}", set.name), |d| {
                    let name = d.new_model_name(a.name.as_deref(), &format!("{} (copy)", set.name))?;
                    Ok(d.add_model(name, set.data, set.model))
                })?;
                app.show_model(new)?;
                model_status(app, new)
            },
        ),
        Command::new("delete_model", "Delete a model", Effect::Loses, "Removes a model from the project. `undo` brings it back as long as the project stays open.", |app, a: ThisModel| {
            let id = app.chosen_model(&Some(a.model.clone()))?;
            app.project_mut()?.change(format!("Delete {}", a.model), |d| {
                d.models.retain(|m| m.id != id);
                Ok(())
            })?;
            app.close_tab(Front::Model(id));
            project_status(app)
        }),
        Command::new("change_model", "Change a model", Effect::Changes, "Makes a model one for PLS-SEM or for CB-SEM, or has it use other data.", |app, a: ChangeModel| {
            let id = app.chosen_model(&a.model)?;
            let data = a.data.map(|name| app.chosen(&Some(name))).transpose()?;
            let name = app.model(id)?.name.clone();
            let lost = app.project_mut()?.change(format!("Change {name}"), |d| {
                let set = d.model_mut(id)?;
                set.data = data.or(set.data);
                Ok(a.kind.and_then(|kind| set.model.set_kind(kind)))
            })?;
            app.keep_picked();
            if let Some(text) = lost {
                app.message = Some(crate::app::Message { status: mimamsa_ui::Status::Info, text });
            }
            model_status(app, id)
        }),
        Command::new(
            "add_constructs",
            "Add constructs",
            Effect::Changes,
            "Adds constructs to a model, with their indicators. Without a place, a construct goes below the others; call `arrange_model` when all is there.",
            |app, a: AddConstructs| {
                let id = app.chosen_model(&a.model)?;
                let set = app.model(id)?;
                let (data, first) = (set.data, set.model.constructs.is_empty());
                let mut a = a;
                if a.from_names {
                    let known = set.model.constructs.iter().flat_map(|c| &c.indicators).map(|i| i.name.clone());
                    let taken: Vec<String> = known.chain(a.constructs.iter().flat_map(|c| c.indicators.clone())).collect();
                    a.constructs.extend(app.named_alike(data, &taken)?);
                }
                if a.constructs.is_empty() {
                    return Err("Say which constructs to add.".into());
                }
                let all: Vec<String> = a.constructs.iter().flat_map(|c| c.indicators.clone()).collect();
                app.usable(data, &all)?;
                let what = match a.constructs.as_slice() {
                    [NewConstruct { name: Some(name), .. }] => format!("Add {name}"),
                    some => format!("Add {}", count(some.len(), "construct", "constructs")),
                };
                // Nothing is there yet that a new arrangement could disturb.
                let arrange = first && a.constructs.len() > 1 && a.constructs.iter().all(|c| c.at().is_none());
                let names = app.change_model(id, what, |m| {
                    let names = a.constructs.iter().map(|c| c.add(m)).collect::<Result<Vec<_>, _>>()?;
                    if arrange {
                        m.arrange();
                    }
                    Ok(names)
                })?;
                let board = app.board_for(id)?;
                board.picked = Parts { constructs: names, ..Parts::default() };
                board.fit |= arrange;
                model_status(app, id)
            },
        ),
        Command::new(
            "change_constructs",
            "Change constructs",
            Effect::Changes,
            "Changes constructs: their names, whether they are reflective or formative, how PLS-SEM weights their indicators, which indicators they have and in what order, on which side these stand, and whether they are shown. One call can change many constructs, each in its own way.",
            change_constructs,
        ),
        Command::new("add_indicators", "Add indicators", Effect::Changes, "Gives a construct more indicators. They are variables of the model's data.", |app, a: AddIndicators| {
            let id = app.chosen_model(&a.model)?;
            app.usable(app.model(id)?.data, &a.indicators)?;
            if a.indicators.is_empty() {
                return Err("Say which variables to add.".into());
            }
            app.change_model(id, format!("Add {} to {}", listed(&a.indicators), a.construct), |m| m.add_indicators(&a.construct, &a.indicators))?;
            model_status(app, id)
        }),
        Command::new("move_indicators", "Move indicators", Effect::Changes, "Takes indicators from their constructs and gives them to another one.", |app, a: MoveIndicators| {
            let id = app.chosen_model(&a.model)?;
            let names: Vec<&str> = a.indicators.iter().map(|o| o.indicator.as_str()).collect();
            app.change_model(id, format!("Move {} to {}", listed(&names), a.to), |m| m.move_indicators(&a.indicators, &a.to))?;
            model_status(app, id)
        }),
        Command::new("add_paths", "Add paths", Effect::Changes, "Connects constructs: each path says that one construct has an effect on another.", |app, a: SomePaths| {
            let id = app.chosen_model(&a.model)?;
            let what = paths_in_words("Connect", &a.paths)?;
            app.change_model(id, what, |m| a.paths.iter().try_for_each(|p| m.connect(&p.from, &p.to)))?;
            model_status(app, id)
        }),
        Command::new("reverse_paths", "Reverse paths", Effect::Changes, "Lets paths lead the other way.", |app, a: SomePaths| {
            let id = app.chosen_model(&a.model)?;
            let what = paths_in_words("Reverse", &a.paths)?;
            app.change_model(id, what, |m| a.paths.iter().try_for_each(|p| m.reverse(&p.from, &p.to)))?;
            let new = a.paths.into_iter().map(|p| Ends { from: p.to, to: p.from }).collect();
            app.board_for(id)?.picked = Parts { paths: new, ..Parts::default() };
            model_status(app, id)
        }),
        Command::new(
            "add_moderators",
            "Add moderators",
            Effect::Changes,
            "Lets a construct change how strong a path is, which adds the effect of their product (an interaction). The moderator's own path to the target is added if it isn't there. Several moderators give an interaction of three or more constructs, with all smaller ones it needs. A path's own starting construct as its moderator gives a quadratic effect. For a yes/no moderator, make a construct with a variable of 0 and 1 as its only indicator.",
            |app, a: AddModerators| {
                let id = app.chosen_model(&a.model)?;
                let what = match a.moderations.as_slice() {
                    [] => return Err("Say which path is moderated, and by which construct.".into()),
                    [one] => format!("Add {}", one.name()),
                    many => format!("Add {}", count(many.len(), "moderator", "moderators")),
                };
                app.change_model(id, what, |m| a.moderations.iter().try_for_each(|w| m.moderate(&w.from, &w.to, &w.moderators).map(|_| ())))?;
                model_status(app, id)
            },
        ),
        Command::new(
            "set_copulas",
            "Correct paths with Gaussian copulas",
            Effect::Changes,
            "Adds a Gaussian copula to paths of a PLS-SEM model, or takes it away. It stands for causes that both constructs share and that the model lacks (endogeneity). Only works if the scores of the construct that the path starts from aren't normally distributed: the section Endogeneity of the results of `estimate_pls` says so. Then `bootstrap_pls` tells whether the copula, called GC, is significant. If it isn't, take it away again.",
            |app, a: SetCopulas| {
                let id = app.chosen_model(&a.model)?;
                let what = paths_in_words(if a.on { "Add a Gaussian copula to" } else { "Take the Gaussian copula from" }, &a.paths)?;
                app.change_model(id, what, |m| a.paths.iter().try_for_each(|p| m.set_copula(&p.from, &p.to, a.on)))?;
                model_status(app, id)
            },
        ),
        Command::new(
            "add_higher_order",
            "Add a higher-order construct",
            Effect::Changes,
            "Adds a more general construct that two or more others are parts of. It repeats their indicators and is connected with them: paths lead to its parts if it is reflective, or from them if they form it. Then connect it with the rest of the model by `add_paths`. If paths lead to a formative one, its parts explain it completely, so use `make_two_stages` before you look at those paths.",
            |app, a: AddHigherOrder| {
                let id = app.chosen_model(&a.model)?;
                let at = a.x.zip(a.y).map(|(x, y)| Point::new(x, y));
                let name = app.change_model(id, format!("Add a construct above {}", listed(&a.parts)), |m| {
                    if m.kind != Kind::PlsSem {
                        return Err("In CB-SEM, draw a construct without indicators of its own and add paths from it to its parts. Repeated indicators are for PLS-SEM.".into());
                    }
                    m.add_higher(a.name.as_deref(), &a.parts, a.measurement, at)
                })?;
                app.board_for(id)?.picked = Parts { constructs: vec![name], ..Parts::default() };
                model_status(app, id)
            },
        ),
        Command::long(
            "make_model_of_regression",
            "Make a model of a regression",
            Effect::Changes,
            "Makes a path model of a linear regression, or of its bootstrap, and opens it, to go on with a method for models: each variable becomes a construct with one indicator, and paths lead to the one that is explained. Categories become dummy variables in the data, one for each value except the first. Gaussian copulas stay with their paths, unless the model is for CB-SEM. Then add mediators, moderators or more indicators. PLS-SEM gives the same coefficients, but standardized ones, if rows with missing answers are left out (`missing`: `casewise`).",
            |app, a: ModelOfRegression| {
                let id = app.chosen_result(&a.results)?;
                app.make_regression_model(id, a.name, a.kind, |app, made| {
                    if let Some(text) = made.lost.clone() {
                        app.message = Some(crate::app::Message { status: mimamsa_ui::Status::Info, text });
                    }
                    Ok(RegressionModel { model: model_status(app, made.model)?, variables: made.variables, lost: made.lost })
                })
            },
        ),
        Command::long(
            "make_two_stages",
            "Make two stages",
            Effect::Changes,
            "Makes the models of the two-stage approach from a PLS-SEM model with higher-order constructs. The scores of their parts are worked out from the first stage and added to the data. In the second stage, they are the indicators of the higher-order constructs. Calculate both: the first shows how well the parts are measured, the second has the paths.",
            |app, a: MakeTwoStages| {
                let id = app.chosen_model(&a.model)?;
                app.make_stages(id, a.name, a.embedded, a.pls, |app, id, left_out| Ok(Stages { second: model_status(app, id)?, left_out }))
            },
        ),
        Command::new(
            "add_covariances",
            "Add covariances",
            Effect::Changes,
            "Lets constructs of a CB-SEM model vary together without saying which causes which, or the errors of indicators, such as for two questions with nearly the same wording. Constructs that no path leads to covary anyway.",
            |app, a: AddCovariances| {
                let id = app.chosen_model(&a.model)?;
                let what = match (a.covariances.as_slice(), a.error_covariances.as_slice()) {
                    ([], []) => return Err("Say which constructs or which errors vary together.".into()),
                    ([one], []) => format!("Add the covariance of {} and {}", one.a, one.b),
                    ([], [one]) => format!("Let the errors of {} and {} covary", one.a, one.b),
                    (some, more) => format!("Add {}", count(some.len() + more.len(), "covariance", "covariances")),
                };
                app.change_model(id, what, |m| {
                    a.covariances.iter().try_for_each(|c| m.covary(&c.a, &c.b))?;
                    a.error_covariances.iter().try_for_each(|c| m.covary_errors(&c.a, &c.b))
                })?;
                model_status(app, id)
            },
        ),
        Command::new(
            "constrain_model",
            "Constrain a model",
            Effect::Changes,
            "Lays down numbers of a CB-SEM model before it is estimated: fixes them to a value, makes several equal by giving them the same label, or says where their estimation begins. With nothing but what it is of, a number is estimated freely, such as the first loading of a construct, which is 1 otherwise. What was laid down about the same number before is replaced. `release` goes back to the usual.",
            |app, a: ConstrainModel| {
                let id = app.chosen_model(&a.model)?;
                let m = &app.model(id)?.model;
                let what = match (a.constraints.as_slice(), a.release.as_slice()) {
                    ([], []) => return Err("Say which numbers to constrain or to release.".into()),
                    ([one], []) => format!("Constrain {}", m.name_of(&one.of)),
                    ([], [one]) => format!("Release {}", m.name_of(one)),
                    (some, more) => format!("Change {}", count(some.len() + more.len(), "constraint", "constraints")),
                };
                app.change_model(id, what, |m| {
                    for of in &a.release {
                        if !m.release(of) {
                            return Err(format!("Nothing is laid down about {}.", m.name_of(of)));
                        }
                    }
                    a.constraints.into_iter().try_for_each(|c| m.constrain(c))
                })?;
                model_status(app, id)
            },
        ),
        Command::new("write_note", "Write a note", Effect::Changes, "Puts a note on a model's canvas, or changes the text of one. Notes don't count in calculations.", |app, a: WriteNote| {
            let id = app.chosen_model(&a.model)?;
            let text = a.text.trim().to_string();
            if text.is_empty() {
                return Err("Say what the note says. To take one away, use `delete_from_model`.".into());
            }
            let number = app.change_model(id, if a.note.is_some() { "Change a note" } else { "Add a note" }, |m| {
                if let Some(number) = a.note {
                    let note = number.checked_sub(1).and_then(|n| m.notes.get_mut(n)).ok_or_else(|| format!("There is no note {number}."))?;
                    note.text = text;
                    return Ok(number);
                }
                let all = m.bounds();
                let below = if all.is_empty() { Point::default() } else { Point::new(all.min.x, all.max.y + 24.0) };
                m.notes.push(Note { text, at: Point::new(a.x.unwrap_or(below.x), a.y.unwrap_or(below.y)).rounded() });
                Ok(m.notes.len())
            })?;
            app.board_for(id)?.picked = Parts { notes: vec![number], ..Parts::default() };
            model_status(app, id)
        }),
        Command::new(
            "delete_from_model",
            "Delete from a model",
            Effect::Loses,
            "Takes constructs, indicators, paths, moderators, covariances, covariances of errors or notes out of a model. What hangs on them goes too, such as the paths of a construct. The data stays as it is. `undo` brings them back.",
            |app, a: PartsOfModel| {
                let id = app.chosen_model(&a.model)?;
                if a.parts.is_empty() {
                    return Err("Say what to delete.".into());
                }
                app.change_model(id, format!("Delete {}", a.parts.in_words()), |m| m.remove(&a.parts))?;
                model_status(app, id)
            },
        ),
        Command::new(
            "place_in_model",
            "Move things in a model",
            Effect::Changes,
            "Puts constructs, indicators and notes at exact places on a model's canvas, and lets paths go through certain points. A construct takes its indicators along. For a tidy model, `arrange_model` is easier.",
            place,
        ),
        Command::new(
            "arrange_model",
            "Arrange a model",
            Effect::Changes,
            "Finds a good place for everything in a model: causes on the left, what they lead to on the right. With `how`, it puts constructs in line or spreads them evenly instead.",
            |app, a: Arrange| {
                let id = app.chosen_model(&a.model)?;
                let what = if a.how.is_some() { "Align constructs" } else { "Arrange the model" };
                app.change_model(id, what, |m| match a.how {
                    Some(how) => m.align(&a.constructs, how),
                    None if !a.constructs.is_empty() => Err("Only the whole model is arranged automatically. Leave out `constructs`, or say `how`.".into()),
                    None => {
                        m.arrange();
                        Ok(())
                    }
                })?;
                if a.how.is_none() {
                    app.board_for(id)?.fit = true;
                }
                model_status(app, id)
            },
        ),
        Command::new(
            "select_in_model",
            "Select in a model",
            Effect::Changes,
            "Selects parts of a model in the window, so that the right sidebar shows their details. An empty choice selects nothing.",
            |app, a: PartsOfModel| {
                let id = app.chosen_model(&a.model)?;
                let set = app.model(id)?;
                if let Some(problem) = a.parts.unknown(&set.model) {
                    return Err(problem);
                }
                app.board_for(id)?.picked = a.parts;
                model_status(app, id)
            },
        ),
        Command::new("zoom_model", "Zoom", Effect::Changes, "Shows a model larger or smaller in the window. Without a size, all of it is brought into view.", |app, a: Zoom| {
            let id = app.chosen_model(&a.model)?;
            let board = app.board_for(id)?;
            match a.percent {
                Some(percent) => board.zoom = (percent / 100.0).clamp(*ZOOM.start(), *ZOOM.end()),
                None => board.fit = true,
            }
            model_status(app, id)
        }),
        Command::new(
            "use_tool",
            "Choose a tool",
            Effect::Changes,
            "Chooses what pressing the canvas of the model in front does, as the buttons in the toolbar do. To change a model yourself, use its commands instead, such as `add_paths`.",
            |app, a: UseTool| {
                let id = app.chosen_model(&None)?;
                if a.tool == Tool::Covary && app.model(id)?.model.kind != Kind::CbSem {
                    return Err("Only CB-SEM models have covariances.".into());
                }
                app.board_for(id)?.tool = a.tool;
                model_status(app, id)
            },
        ),
        Command::long(
            "export_model",
            "Export a model as an image",
            Effect::Changes,
            "Writes a picture of a model to a file: SVG or PDF, which stay sharp at any size, or PNG. The file's ending says which.",
            export,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct CreateModel {
    /// What to call it. The name of its method, if left out.
    #[serde(default)]
    name: Option<String>,
    /// The method it is for: `pls_sem` for partial least squares, or `cb_sem` for covariance-based models.
    #[serde(default)]
    kind: Kind,
    /// The data it is for. The open data, if left out.
    #[serde(default)]
    data: Option<String>,
    /// Its constructs, with their indicators.
    #[serde(default)]
    constructs: Vec<NewConstruct>,
    /// The paths between them.
    #[serde(default)]
    paths: Vec<Ends>,
    /// Which constructs change how strong a path is.
    #[serde(default)]
    moderations: Vec<Moderation>,
    /// Constructs that vary together. Only for CB-SEM.
    #[serde(default)]
    covariances: Vec<Covariance>,
    /// Indicators whose errors vary together. Only for CB-SEM.
    #[serde(default)]
    error_covariances: Vec<ErrorCovariance>,
    /// Numbers that are fixed, equal or freed. Only for CB-SEM.
    #[serde(default)]
    constraints: Vec<Constraint>,
    /// Also makes a construct for each group of variables that are named alike and numbered.
    #[serde(default)]
    from_names: bool,
}

/// A construct to add.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
struct NewConstruct {
    /// Its name. What its indicators' names have in common, if left out.
    #[serde(default)]
    name: Option<String>,
    /// The variables that measure it, by their names.
    #[serde(default)]
    indicators: Vec<String>,
    /// Reflective if left out.
    #[serde(default)]
    measurement: Measurement,
    /// How PLS-SEM weights its indicators.
    #[serde(default)]
    weighting: Weighting,
    /// The place of its middle on the canvas, from left to right. Found automatically if left out.
    #[serde(default)]
    x: Option<f32>,
    /// The same from top to bottom.
    #[serde(default)]
    y: Option<f32>,
}

impl NewConstruct {
    fn at(&self) -> Option<Point> {
        Some(Point::new(self.x?, self.y?))
    }

    fn add(&self, m: &mut Model) -> Result<String, String> {
        let name = m.add_construct(self.name.as_deref(), &self.indicators, self.at())?;
        if let Some(new) = m.constructs.last_mut() {
            (new.measurement, new.weighting) = (self.measurement, self.weighting);
        }
        Ok(name)
    }
}

#[derive(Deserialize, JsonSchema)]
struct OneModel {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ThisModel {
    /// The model's name.
    model: String,
}

#[derive(Deserialize, JsonSchema)]
struct RenameModel {
    /// The model's name now. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The name it gets.
    new_name: String,
}

#[derive(Deserialize, JsonSchema)]
struct CopyModel {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// What to call the copy.
    #[serde(default)]
    name: Option<String>,
    /// The method the copy is for. The same, if left out.
    #[serde(default)]
    kind: Option<Kind>,
}

#[derive(Deserialize, JsonSchema)]
struct ChangeModel {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The method it is for. It stays as it is if left out. PLS-SEM models lose their covariances and constraints.
    #[serde(default)]
    kind: Option<Kind>,
    /// The data it uses. It stays as it is if left out.
    #[serde(default)]
    data: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct AddConstructs {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The constructs to add.
    #[serde(default)]
    constructs: Vec<NewConstruct>,
    /// Also makes a construct for each group of variables that are named alike and numbered, such as SAT1 to SAT3, unless the model has them already.
    #[serde(default)]
    from_names: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ChangeConstructs {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// What to change.
    changes: Vec<Change>,
}

/// What is to change about one or more constructs. Whatever is left out stays as it is.
#[derive(Deserialize, JsonSchema)]
struct Change {
    /// The names of the constructs.
    constructs: Vec<String>,
    /// A new name. Only for a single construct.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    measurement: Option<Measurement>,
    #[serde(default)]
    weighting: Option<Weighting>,
    /// The side on which its indicators stand in a row. Those that were moved out of it go back.
    #[serde(default)]
    side: Option<Side>,
    /// Whether its indicators are drawn. They count either way.
    #[serde(default)]
    show_indicators: Option<bool>,
    /// All of its indicators, in this order. Only for a single construct.
    #[serde(default)]
    indicators: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct AddIndicators {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The construct that gets them.
    construct: String,
    /// The variables, by their names.
    indicators: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct MoveIndicators {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The indicators to move.
    indicators: Vec<One>,
    /// The construct that gets them.
    to: String,
}

#[derive(Deserialize, JsonSchema)]
struct SomePaths {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The paths, each by the constructs at its ends.
    paths: Vec<Ends>,
}

#[derive(Deserialize, JsonSchema)]
struct AddModerators {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// Each names a path that is there, and what moderates it.
    moderations: Vec<Moderation>,
}

#[derive(Deserialize, JsonSchema)]
struct SetCopulas {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The paths, each by the constructs at its ends.
    paths: Vec<Ends>,
    /// Whether they have a copula.
    on: bool,
}

#[derive(Deserialize, JsonSchema)]
struct AddHigherOrder {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// What to call it.
    #[serde(default)]
    name: Option<String>,
    /// The constructs that are its parts.
    parts: Vec<String>,
    /// Reflective if it shows in its parts, or formative if they make it up. Reflective if left out.
    #[serde(default)]
    measurement: Measurement,
    /// The place of its middle on the canvas, from left to right. Below the others, if left out.
    #[serde(default)]
    x: Option<f32>,
    /// The same from top to bottom.
    #[serde(default)]
    y: Option<f32>,
}

#[derive(Deserialize, JsonSchema)]
struct ModelOfRegression {
    /// The name of the regression's results. The ones in front, if left out.
    #[serde(default)]
    results: Option<String>,
    /// What to call the model.
    #[serde(default)]
    name: Option<String>,
    /// The method the model is for: `pls_sem` or `cb_sem`.
    #[serde(default)]
    kind: Kind,
}

#[derive(Serialize, JsonSchema)]
struct RegressionModel {
    /// The model, which is in front now.
    model: ModelStatus,
    /// The dummy variables that were added to the data. Those that were there already are used again.
    variables: Vec<String>,
    /// What the model lacks compared with the regression.
    #[serde(skip_serializing_if = "Option::is_none")]
    lost: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct MakeTwoStages {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// What to call the model of the second stage.
    #[serde(default)]
    name: Option<String>,
    /// Uses the embedded approach, where the first stage is the whole model and all constructs are measured by their scores in the second one. Left out, it is the disjoint approach: the first stage has only the parts, and the others keep their indicators.
    #[serde(default)]
    embedded: bool,
    #[serde(flatten)]
    pls: Pls,
}

#[derive(Serialize, JsonSchema)]
struct Stages {
    /// The model of the second stage, which is in front now.
    second: ModelStatus,
    /// Paths to or from the parts that the second stage doesn't have any more. If they matter, move them to the higher-order construct and make the stages again.
    left_out: Vec<Ends>,
}

#[derive(Deserialize, JsonSchema)]
struct AddCovariances {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// Pairs of constructs.
    #[serde(default)]
    covariances: Vec<Covariance>,
    /// Pairs of indicators whose errors vary together.
    #[serde(default)]
    error_covariances: Vec<ErrorCovariance>,
}

#[derive(Deserialize, JsonSchema)]
struct ConstrainModel {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// What is laid down, number by number.
    #[serde(default)]
    constraints: Vec<Constraint>,
    /// Numbers about which nothing is laid down any more.
    #[serde(default)]
    release: Vec<Param>,
}

#[derive(Deserialize, JsonSchema)]
struct WriteNote {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// What it says.
    text: String,
    /// The number of a note that gets this text, counted from 1. A new one is added if left out.
    #[serde(default)]
    note: Option<usize>,
    /// The left edge of a new note. Below everything else, if left out.
    #[serde(default)]
    x: Option<f32>,
    /// The upper edge of a new note.
    #[serde(default)]
    y: Option<f32>,
}

#[derive(Deserialize, JsonSchema)]
struct PartsOfModel {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// Which parts.
    parts: Parts,
}

#[derive(Deserialize, JsonSchema)]
struct PlaceInModel {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// Constructs, by the place of their middle.
    #[serde(default)]
    constructs: Vec<PlaceConstruct>,
    /// Indicators, by the place of their middle.
    #[serde(default)]
    indicators: Vec<PlaceIndicator>,
    /// Paths that go through certain points.
    #[serde(default)]
    paths: Vec<PlacePath>,
    /// Notes, by the place of their upper left corner.
    #[serde(default)]
    notes: Vec<PlaceNote>,
}

#[derive(Deserialize, JsonSchema)]
struct PlaceConstruct {
    /// Its name.
    construct: String,
    #[serde(flatten)]
    at: Point,
}

#[derive(Deserialize, JsonSchema)]
struct PlaceIndicator {
    /// The construct it belongs to.
    construct: String,
    /// The variable's name.
    indicator: String,
    /// The place on the canvas. `null` puts it back in the row with the others.
    #[serde(default, deserialize_with = "given")]
    #[schemars(with = "Option<Point>")]
    at: Option<Option<Point>>,
}

#[derive(Deserialize, JsonSchema)]
struct PlacePath {
    #[serde(flatten)]
    ends: Ends,
    /// The points it goes through. An empty list makes it straight.
    bends: Vec<Point>,
}

#[derive(Deserialize, JsonSchema)]
struct PlaceNote {
    /// Its number, counted from 1.
    note: usize,
    #[serde(flatten)]
    at: Point,
}

#[derive(Deserialize, JsonSchema)]
struct Arrange {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// Puts constructs in line instead of arranging everything.
    #[serde(default)]
    how: Option<Align>,
    /// The constructs to put in line. All of them, if left out.
    #[serde(default)]
    constructs: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Zoom {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// How large things are, in percent of their usual size, from 10 to 400.
    #[serde(default)]
    percent: Option<f32>,
}

#[derive(Deserialize, JsonSchema)]
struct UseTool {
    /// The tool.
    tool: Tool,
}

#[derive(Deserialize, JsonSchema)]
struct ExportModel {
    /// The model's name. The one in front, if left out.
    #[serde(default)]
    model: Option<String>,
    /// The file's whole path. It ends in .svg, .pdf or .png.
    path: String,
    /// Writes over a file that is there already.
    #[serde(default)]
    replace: bool,
    /// Leaves out the white background.
    #[serde(default)]
    transparent: bool,
    /// How many pixels a PNG has for each point on the screen, from 1 to 8. 3 if left out, which is sharp enough for print.
    #[serde(default)]
    scale: Option<f32>,
}

#[derive(Serialize, JsonSchema)]
struct Exported {
    /// The file that was written.
    path: String,
    width: u32,
    height: u32,
}

/// A model as it is now.
#[derive(Serialize, JsonSchema)]
pub(super) struct ModelStatus {
    name: String,
    /// The method it is for.
    kind: Kind,
    /// The data it uses. `null` if there is none, or if it was deleted.
    data: Option<String>,
    constructs: Vec<ConstructStatus>,
    paths: Vec<PathStatus>,
    moderations: Vec<ModerationStatus>,
    covariances: Vec<Covariance>,
    /// Indicators whose errors vary together.
    error_covariances: Vec<ErrorCovariance>,
    /// What is laid down about the numbers that CB-SEM estimates.
    constraints: Vec<Constraint>,
    notes: Vec<NoteStatus>,
    /// What keeps it from being calculated. None if it is ready.
    problems: Vec<Problem>,
    /// What is selected in the window.
    selected: Parts,
}

#[derive(Serialize, JsonSchema)]
struct ConstructStatus {
    name: String,
    /// The variables that measure it, in their order.
    indicators: Vec<String>,
    measurement: Measurement,
    weighting: Weighting,
    /// The side on which its indicators stand.
    side: Side,
    /// Whether its indicators are drawn.
    show_indicators: bool,
    /// The place of its middle on the canvas, from left to right.
    x: f64,
    /// The same from top to bottom.
    y: f64,
}

#[derive(Serialize, JsonSchema)]
struct PathStatus {
    from: String,
    to: String,
    /// The points it goes through on its way.
    bends: Vec<Point>,
    /// Whether it is corrected for causes that the model lacks, with a Gaussian copula.
    copula: bool,
}

#[derive(Serialize, JsonSchema)]
struct ModerationStatus {
    /// What the product is called.
    name: String,
    from: String,
    to: String,
    moderators: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct NoteStatus {
    /// Its number, counted from 1.
    note: usize,
    text: String,
    x: f64,
    y: f64,
}

pub(super) fn model_status(app: &mut App, id: u64) -> Result<ModelStatus, String> {
    let set = app.model(id)?.clone();
    let problems = app.project_mut()?.check(&set).problems;
    let data = set.data.and_then(|id| app.set(id).ok()).map(|d| d.name.clone());
    let selected = app.boards.iter().find(|b| b.model == id).map(|b| b.picked.clone()).unwrap_or_default();
    let m = set.model;
    let n = |v: f32| short(f64::from(v));
    let construct = |c: Construct| ConstructStatus {
        indicators: c.indicators.into_iter().map(|i| i.name).collect(),
        measurement: c.measurement,
        weighting: c.weighting,
        side: c.side,
        show_indicators: !c.folded,
        x: n(c.at.x),
        y: n(c.at.y),
        name: c.name,
    };
    Ok(ModelStatus {
        name: set.name,
        kind: m.kind,
        data,
        moderations: m.moderations.iter().map(|a| ModerationStatus { name: a.name(), from: a.from.clone(), to: a.to.clone(), moderators: a.moderators.clone() }).collect(),
        constructs: m.constructs.into_iter().map(construct).collect(),
        paths: m.paths.into_iter().map(|p| PathStatus { from: p.from, to: p.to, bends: p.bends, copula: p.copula }).collect(),
        covariances: m.covariances,
        error_covariances: m.error_covariances,
        constraints: m.constraints,
        notes: m.notes.into_iter().enumerate().map(|(i, note)| NoteStatus { note: i + 1, text: note.text, x: n(note.at.x), y: n(note.at.y) }).collect(),
        problems,
        selected,
    })
}

fn paths_in_words(verb: &str, paths: &[Ends]) -> Result<String, String> {
    match paths {
        [] => Err("Say which paths, each with the constructs `from` and `to`.".into()),
        [p] => Ok(format!("{verb} {} and {}", p.from, p.to)),
        some => Ok(format!("{verb} {}", count(some.len(), "pair of constructs", "pairs of constructs"))),
    }
}

fn create(app: &mut App, a: CreateModel) -> Result<ModelStatus, String> {
    app.project_mut()?;
    // An empty model can do without data. It is chosen later then.
    let data = match (&a.data, app.chosen(&a.data)) {
        (_, Ok(id)) => Some(id),
        (None, Err(_)) => app.project.as_ref().and_then(|p| p.document.data.first()).map(|d| d.id),
        (Some(_), Err(problem)) => return Err(problem),
    };
    let mut constructs = a.constructs;
    if a.from_names {
        let taken: Vec<String> = constructs.iter().flat_map(|c| c.indicators.clone()).collect();
        constructs.extend(app.named_alike(data, &taken)?);
    }
    let all: Vec<String> = constructs.iter().flat_map(|c| c.indicators.clone()).collect();
    if !all.is_empty() {
        app.usable(data, &all)?;
    }
    let mut model = Model::new(a.kind);
    for c in &constructs {
        c.add(&mut model)?;
    }
    for p in &a.paths {
        model.connect(&p.from, &p.to)?;
    }
    for w in &a.moderations {
        model.moderate(&w.from, &w.to, &w.moderators)?;
    }
    for c in &a.covariances {
        model.covary(&c.a, &c.b)?;
    }
    for c in &a.error_covariances {
        model.covary_errors(&c.a, &c.b)?;
    }
    for c in a.constraints {
        model.constrain(c)?;
    }
    if constructs.iter().any(|c| c.at().is_none()) {
        model.arrange();
    }
    let id = app.project_mut()?.change("New model", |d| {
        let name = d.new_model_name(a.name.as_deref(), a.kind.name())?;
        Ok(d.add_model(name, data, model))
    })?;
    app.show_model(id)?;
    model_status(app, id)
}

fn change_constructs(app: &mut App, a: ChangeConstructs) -> Result<ModelStatus, String> {
    let id = app.chosen_model(&a.model)?;
    let names: Vec<&String> = a.changes.iter().flat_map(|c| &c.constructs).collect();
    let what = match names.as_slice() {
        [] => return Err("Say which constructs to change.".into()),
        [one] => format!("Change {one}"),
        many => format!("Change {}", count(many.len(), "construct", "constructs")),
    };
    for new in a.changes.iter().filter_map(|c| c.indicators.as_ref()) {
        // What it has already may be gone from the data. That is no reason to keep it from being ordered.
        let set = app.model(id)?;
        let more: Vec<String> = new.iter().filter(|name| set.model.uses(name) == 0).cloned().collect();
        app.usable(set.data, &more)?;
    }
    let mut renamed = Vec::new();
    let changes = a.changes;
    app.project_mut()?.change(what, |d| {
        let m = &mut d.model_mut(id)?.model;
        for change in &changes {
            if change.constructs.is_empty() {
                return Err("Say which constructs to change.".into());
            }
            if change.constructs.len() > 1 && (change.name.is_some() || change.indicators.is_some()) {
                return Err("Constructs can't share a name or a list of indicators. Change them one by one.".into());
            }
            for name in &change.constructs {
                let at = m.find(name)?;
                if let Some(indicators) = &change.indicators {
                    m.set_indicators(name, indicators)?;
                }
                let c = &mut m.constructs[at];
                c.measurement = change.measurement.unwrap_or(c.measurement);
                c.weighting = change.weighting.unwrap_or(c.weighting);
                c.folded = change.show_indicators.map_or(c.folded, |show| !show);
                if let Some(side) = change.side {
                    c.side = side;
                    c.indicators.iter_mut().for_each(|i| i.at = None);
                }
                if let Some(new) = &change.name {
                    m.rename(name, new)?;
                    renamed.push((name.clone(), m.constructs[at].name.clone()));
                }
            }
        }
        Ok(())
    })?;
    // What was selected stays so under its new name.
    if let Some(board) = app.boards.iter_mut().find(|b| b.model == id) {
        for (old, new) in renamed {
            board.picked.constructs.iter_mut().filter(|c| **c == old).for_each(|c| c.clone_from(&new));
            board.picked.indicators.iter_mut().filter(|o| o.construct == old).for_each(|o| o.construct.clone_from(&new));
            if let Some(typing) = &mut board.typing
                && typing.what == Named::Construct(old)
            {
                typing.what = Named::Construct(new);
            }
        }
    }
    app.keep_picked();
    model_status(app, id)
}

fn place(app: &mut App, a: PlaceInModel) -> Result<ModelStatus, String> {
    let id = app.chosen_model(&a.model)?;
    let what = match (a.constructs.as_slice(), a.indicators.as_slice(), a.paths.as_slice(), a.notes.as_slice()) {
        ([one], [], [], []) => format!("Move {}", one.construct),
        ([], [one], [], []) => format!("Move {}", one.indicator),
        ([], [], [_], []) => "Bend a path".into(),
        ([], [], [], [_]) => "Move a note".into(),
        ([], [], [], []) => return Err("Say what to move, and where to.".into()),
        (c, i, p, n) => format!("Move {} things", c.len() + i.len() + p.len() + n.len()),
    };
    app.change_model(id, what, |m| {
        for one in &a.constructs {
            let at = m.find(&one.construct)?;
            m.constructs[at].at = one.at.rounded();
        }
        for one in &a.indicators {
            let at = m.find(&one.construct)?;
            let c = &mut m.constructs[at];
            let centre = c.at;
            let i = c.indicators.iter_mut().find(|i| i.name == one.indicator).ok_or_else(|| format!("{} has no indicator {}.", one.construct, one.indicator))?;
            i.at = one.at.flatten().map(|at| (at - centre).rounded());
        }
        for one in &a.paths {
            let path = m.paths.iter_mut().find(|p| p.from == one.ends.from && p.to == one.ends.to).ok_or_else(|| format!("There is no path from {} to {}.", one.ends.from, one.ends.to))?;
            path.bends = one.bends.iter().map(|b| b.rounded()).collect();
        }
        for one in &a.notes {
            let note = one.note.checked_sub(1).and_then(|n| m.notes.get_mut(n)).ok_or_else(|| format!("There is no note {}.", one.note))?;
            note.at = one.at.rounded();
        }
        Ok(())
    })?;
    model_status(app, id)
}

fn export(app: &mut App, a: ExportModel) -> Result<Later<Exported>, String> {
    let id = app.chosen_model(&a.model)?;
    let set = app.model(id)?;
    if set.model.constructs.is_empty() && set.model.notes.is_empty() {
        return Err("The model is empty. There is nothing to draw yet.".into());
    }
    let path = file(&a.path)?;
    let kind = Image::of(&path)?;
    if path.is_dir() {
        return Err(format!("{} is a folder. Add a name for the file.", path.display()));
    }
    if path.exists() && !a.replace {
        return Err(format!("There is already a file {}. Choose another name, or have it replaced.", path.display()));
    }
    let model = set.model.clone();
    let title = format!("Exporting {}", path.file_name().unwrap_or_default().to_string_lossy());
    let scale = a.scale.unwrap_or(image::PRINT).clamp(1.0, 8.0);
    let work = move |_: &mimamsa_data::Progress| {
        let (bytes, [width, height]) = image::draw(image::of_model(&model, !a.transparent), kind, scale)?;
        std::fs::write(&path, bytes).map_err(|e| format!("{} couldn't be written: {e}", path.display()))?;
        Ok(Exported { path: path.display().to_string(), width, height })
    };
    // Letters that the app has no font for are looked up among the computer's.
    app.start(title, usize::MAX, work, |_, e| Ok(e))
}

impl App {
    /// A construct for each group of variables that are named alike, without the ones that are taken.
    fn named_alike(&mut self, data: Option<u64>, taken: &[String]) -> Result<Vec<NewConstruct>, String> {
        let id = data.filter(|id| self.set(*id).is_ok()).ok_or("The model has no data. Choose the data it is for first.")?;
        let scales = self.project_mut()?.scales(id)?;
        let taken: HashSet<&String> = taken.iter().collect();
        let free = scales.iter().filter(|(name, scale)| !matches!(scale, Scale::Text | Scale::Categorical) && !taken.contains(name)).map(|(name, _)| name.as_str());
        let found: Vec<_> = by_name(free).into_iter().map(|(name, indicators)| NewConstruct { name: Some(name), indicators, ..NewConstruct::default() }).collect();
        if found.is_empty() {
            return Err("No variables that are left are named alike, such as SAT1, SAT2 and SAT3.".into());
        }
        Ok(found)
    }

    /// Whether models can use these variables as indicators.
    pub(crate) fn usable(&mut self, data: Option<u64>, names: &[String]) -> Result<(), String> {
        if names.is_empty() {
            return Ok(());
        }
        let id = data.filter(|id| self.set(*id).is_ok()).ok_or("The model has no data. Choose the data it is for first.")?;
        let scales = self.project_mut()?.scales(id)?;
        for name in names {
            match scales.iter().find(|(n, _)| n == name) {
                Some((_, Scale::Text)) => return Err(format!("{name} holds text, which can't be calculated with.")),
                Some(_) => {}
                None => {
                    let close = scales.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map_or_else(String::new, |(n, _)| format!(" Did you mean `{n}`?"));
                    return Err(format!("There is no variable `{name}` in the model's data.{close}"));
                }
            }
        }
        Ok(())
    }
}

/// A model in the list of a project's contents.
#[derive(Serialize, JsonSchema)]
pub(super) struct ModelListed {
    pub name: String,
    pub kind: Kind,
    /// The data it uses.
    pub data: Option<String>,
    pub constructs: usize,
    pub indicators: usize,
    pub paths: usize,
    /// How many things keep it from being calculated. `read_model` says which.
    pub problems: usize,
}

pub(super) fn models_listed(app: &mut App) -> Result<Vec<ModelListed>, String> {
    let project = app.project_mut()?;
    let document = project.document.clone();
    Ok(document
        .models
        .iter()
        .map(|m| ModelListed {
            name: m.name.clone(),
            kind: m.model.kind,
            data: m.data.and_then(|id| document.get(id)).map(|d| d.name.clone()),
            constructs: m.model.constructs.len(),
            indicators: m.model.variables(),
            paths: m.model.paths.len(),
            problems: project.check(m).problems.len(),
        })
        .collect())
}
