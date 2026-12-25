//! What is worked out for a quick look: what the answers to a variable are
//! like, and how many rows some conditions leave.

use std::sync::Arc;

use mimamsa_data::{Condition, Data, Scale, Spread, Tally, count, matching, spread, tally};

use crate::app::App;
use crate::jobs::Who;
use crate::project::Kept;
use crate::tabs::{Marks, Which, marks_of};

/// What the answers to a variable are like, as a small chart shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Each different answer.
    Values(Tally),
    /// How many numbers fall into each step.
    Steps(Spread),
}

/// A metric variable with more different answers than this is shown in steps.
const FEW: usize = 12;
/// The most answers that are shown one by one.
const MOST: usize = 200;
const STEPS: usize = 24;
/// How many results are kept.
const KEPT: usize = 16;

#[derive(Clone)]
struct Wanted {
    place: (u64, usize),
    marks: Marks,
    scale: Scale,
    conditions: Vec<Condition>,
    data: Arc<Data>,
}

impl PartialEq for Wanted {
    fn eq(&self, other: &Self) -> bool {
        // Without conditions, only the variable's own answers matter.
        let same = |a: &Self, b: &Self| (a.place, &a.marks, a.scale) == (b.place, &b.marks, b.scale) && a.conditions == b.conditions;
        same(self, other) && (self.conditions.is_empty() || Arc::ptr_eq(&self.data, &other.data))
    }
}

struct Shaped {
    wanted: Wanted,
    /// None while it is worked out, or if that was cancelled.
    shape: Option<Arc<Shape>>,
}

struct Counted {
    data: Arc<Data>,
    conditions: Vec<Condition>,
    rows: Option<usize>,
}

/// What is known already.
#[derive(Default)]
pub(crate) struct Glances {
    shapes: Vec<Shaped>,
    counts: Vec<Counted>,
}

impl App {
    /// What the answers to a variable are like. None while that is worked out.
    pub(crate) fn shape(&mut self, id: u64, variable: &str, which: &Which) -> Option<Arc<Shape>> {
        let data = self.answers(id).ok()?;
        let at = data.find(variable).ok()?;
        let conditions = self.conditions(id, which).ok()?;
        let kept: &Kept = self.set(id).ok()?.variables().get(at)?;
        let wanted = Wanted { place: (kept.file, kept.column), marks: marks_of(kept), scale: kept.variable.scale, conditions, data: data.clone() };
        if let Some(known) = self.glances.shapes.iter().find(|s| s.wanted == wanted) {
            return known.shape.clone();
        }
        let (asked, scale) = (wanted.clone(), wanted.scale);
        let work = move |progress: &mimamsa_data::Progress| {
            let rows = matching(&asked.data, &asked.conditions, progress)?;
            let values = tally(&asked.data, at, &rows, MOST);
            let few = values.different <= if scale == Scale::Metric { FEW } else { MOST };
            let steps = if few { None } else { spread(&asked.data, at, &rows, STEPS) };
            Ok(steps.map_or(Shape::Values(values), Shape::Steps))
        };
        self.remember(wanted.clone(), None);
        let known = wanted.clone();
        let started = self.start_for(Who::Window, format!("Counting the answers to {variable}"), data.rows, work, move |app, shape| {
            app.remember(known, Some(Arc::new(shape)));
            Ok(())
        });
        if let Err(problem) = started {
            log::warn!("{problem}");
        }
        self.glances.shapes.iter().find(|s| s.wanted == wanted).and_then(|s| s.shape.clone())
    }

    fn remember(&mut self, wanted: Wanted, shape: Option<Arc<Shape>>) {
        let shapes = &mut self.glances.shapes;
        shapes.retain(|s| s.wanted != wanted);
        shapes.push(Shaped { wanted, shape });
        if shapes.len() > KEPT {
            shapes.remove(0);
        }
    }

    /// How many rows these conditions leave. None while they are counted, and
    /// an error if they aren't complete.
    pub(crate) fn count_rows(&mut self, data: &Arc<Data>, conditions: &[Condition]) -> Result<Option<usize>, String> {
        if let Some(known) = self.glances.counts.iter().find(|c| Arc::ptr_eq(&c.data, data) && c.conditions == conditions) {
            return Ok(known.rows);
        }
        check(data, conditions)?;
        let remember = |app: &mut Self, data: Arc<Data>, conditions: Vec<Condition>, rows| {
            let counts = &mut app.glances.counts;
            counts.retain(|c| !(Arc::ptr_eq(&c.data, &data) && c.conditions == conditions));
            counts.push(Counted { data, conditions, rows });
            if counts.len() > KEPT {
                counts.remove(0);
            }
        };
        remember(self, data.clone(), conditions.to_vec(), None);
        let (of, by, known) = (data.clone(), conditions.to_vec(), (data.clone(), conditions.to_vec()));
        self.start_for(
            Who::Window,
            "Counting rows",
            data.rows * conditions.len(),
            move |progress| Ok(matching(&of, &by, progress)?.len()),
            move |app, rows| {
                remember(app, known.0, known.1, Some(rows));
                Ok(())
            },
        )?;
        Ok(self.glances.counts.last().and_then(|c| c.rows))
    }
}

/// Finds wrong names and missing values in conditions, without going through any rows.
pub(crate) fn check(data: &Data, conditions: &[Condition]) -> Result<(), String> {
    let empty = Data { rows: 0, variables: data.variables.clone(), columns: data.columns.clone() };
    matching(&empty, conditions, &Default::default()).map(|_| ())
}

/// "123 of 500 rows"
pub(crate) fn part_of(some: usize, all: usize) -> String {
    if some == all { count(all, "row", "rows") } else { format!("{} of {}", mimamsa_data::grouped(some), count(all, "row", "rows")) }
}
