//! Makes new variables from others, and new data from some of the rows.

use std::collections::HashMap;

use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::build::Builder;
use crate::column::{Column, NO_WORD};
use crate::condition::{Condition, Group, Test};
use crate::data::{Answers, Data, Rows};
use crate::number::short;
use crate::summary::{describe, tally};
use crate::variable::{Scale, Value, ValueLabel, Variable, all_listed, likely_scale, listed, tidy};

/// A new variable with its values.
#[derive(Clone, Debug)]
pub struct Made {
    pub variable: Variable,
    pub column: Column,
}

/// How several variables become one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Combine {
    /// Add them up.
    #[default]
    Sum,
    Average,
    /// The first less all others.
    Difference,
    Product,
    /// The first divided by all others. Dividing by 0 leaves no answer.
    Quotient,
}

impl Combine {
    pub const ALL: [Self; 5] = [Self::Sum, Self::Average, Self::Difference, Self::Product, Self::Quotient];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Average => "Average",
            Self::Difference => "Difference",
            Self::Product => "Product",
            Self::Quotient => "Quotient",
        }
    }

    /// What is put behind the name of a variable made this way.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Sum => "_sum",
            Self::Average => "_average",
            Self::Difference => "_difference",
            Self::Product => "_product",
            Self::Quotient => "_quotient",
        }
    }

    /// What the new variable is called unless it is given a name. Variables
    /// like q1, q2 and q3 are parts of one that is best called q.
    pub fn name_for<S: AsRef<str>>(self, names: &[S]) -> String {
        let Some(first) = names.first().map(AsRef::as_ref) else { return String::new() };
        let shared = |start: &str, name: &str| start.chars().zip(name.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
        let start = names.iter().skip(1).fold(first.to_string(), |start, name| shared(&start, name.as_ref()));
        let start = start.trim_end_matches(|c: char| c.is_ascii_digit() || "_-. ".contains(c));
        format!("{}{}", if start.is_empty() { first } else { start }, self.ending())
    }
}

/// Which answers become which new one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Recode {
    /// The answers that become the new one. A label can stand for its value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
    /// All numbers from the first to the second do so too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    /// The new answer. Left out for a missing answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Value>,
    /// What the new answer stands for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// What becomes of the answers that no rule names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Others {
    /// They stay as they are.
    #[default]
    Keep,
    /// They are missing.
    Missing,
}

/// The values of a new variable, worked out in parallel.
fn compute(rows: usize, work: impl Fn(usize, &mut [f64]) + Sync) -> Column {
    const PART: usize = 1 << 14;
    let mut values = vec![0.0; rows];
    values.par_chunks_mut(PART).enumerate().for_each(|(part, into)| work(part * PART, into));
    Column::from_numbers(&values)
}

impl Data {
    /// This name, or with a number behind it if it is taken.
    pub fn free_name(&self, wanted: &str) -> String {
        let taken = |name: &str| self.variables.iter().any(|v| v.name == name);
        if !taken(wanted) {
            return wanted.into();
        }
        (2..).map(|n| format!("{wanted}_{n}")).find(|name| !taken(name)).unwrap_or_default()
    }

    /// The name that was asked for, if it can be used.
    pub fn new_name(&self, asked: Option<&str>, otherwise: &str) -> Result<String, String> {
        let Some(name) = asked.map(tidy).filter(|n| !n.is_empty()) else { return Ok(self.free_name(otherwise)) };
        if self.variables.iter().any(|v| v.name == name) { Err(format!("There is already a variable called {name}. Choose another name.")) } else { Ok(name) }
    }

    /// The lowest and highest possible answer, as set or else as given.
    pub fn ends(&self, variable: usize) -> Option<[f64; 2]> {
        let v = &self.variables[variable];
        let found = if v.min.is_some() && v.max.is_some() { None } else { Some(describe(self, variable, &Rows::All(self.rows))) };
        let found = found.as_ref();
        Some([v.min.or_else(|| found?.min)?, v.max.or_else(|| found?.max)?])
    }

    /// Turns a scale around, so that the highest answer becomes the lowest.
    pub fn reversed(&self, variable: usize, ends: Option<[f64; 2]>, name: Option<&str>) -> Result<Made, String> {
        let old = &self.variables[variable];
        self.find_numbers(std::slice::from_ref(&old.name))?;
        let [low, high] = ends.or_else(|| self.ends(variable)).ok_or_else(|| format!("{} has no answers.", old.name))?;
        if low >= high {
            return Err(format!("The highest value has to be above the lowest, but {} isn't above {}.", short(high), short(low)));
        }
        let turn = low + high;
        let answers = self.answers(variable);
        let column = compute(self.rows, |from, into| {
            answers.copy(from, into);
            into.iter_mut().for_each(|v| *v = turn - *v);
        });
        let labels = old.labels.iter().filter_map(|l| if let Value::Number(n) = l.value { Some(ValueLabel { value: Value::Number(turn - n), label: l.label.clone() }) } else { None }).rev().collect();
        let variable = Variable {
            name: self.new_name(name, &format!("{}_reversed", old.name))?,
            label: old.label.clone(),
            scale: old.scale,
            min: old.min.map(|_| low),
            max: old.max.map(|_| high),
            labels,
            made: format!("{} turned around, {} to {}", old.name, short(low), short(high)),
            ..Variable::default()
        };
        Ok(Made { variable, column })
    }

    /// Gives answers new values.
    pub fn recoded(&self, variable: usize, rules: &[Recode], others: Others, name: Option<&str>) -> Result<Made, String> {
        let old = &self.variables[variable];
        if rules.is_empty() {
            return Err("Say which answers are to change.".into());
        }
        let rules: Vec<(Vec<Value>, &Recode)> = rules.iter().map(|r| (r.values.iter().map(|v| old.value_of(v)).collect(), r)).collect();
        for (values, rule) in &rules {
            if values.is_empty() && rule.range.is_none() {
                return Err("Each rule needs the answers that are to change.".into());
            }
            if let Some(Value::Text(t)) = values.iter().find(|v| matches!(v, Value::Text(_))).filter(|_| !self.columns[variable].is_text()) {
                return Err(format!("{} holds numbers and has no label “{t}”.", old.name));
            }
        }
        let new = |value: &Value| -> Option<Value> {
            let rule = rules.iter().find(|(values, rule)| {
                let within = matches!((value, rule.range), (Value::Number(n), Some([a, b])) if a.min(b) <= *n && *n <= a.max(b));
                within || values.iter().any(|v| v == value || v.exact() == value.exact())
            });
            match rule {
                Some((_, rule)) => rule.to.clone(),
                None if others == Others::Keep => Some(value.clone()),
                None => None,
            }
        };
        let answers = self.answers(variable);
        let numbers = !self.columns[variable].is_text() && rules.iter().all(|(_, r)| !matches!(r.to, Some(Value::Text(_))));
        let column = if numbers {
            compute(self.rows, |from, into| {
                answers.copy(from, into);
                for v in into.iter_mut().filter(|v| !v.is_nan()) {
                    *v = if let Some(Value::Number(n)) = new(&Value::Number(*v)) { n } else { f64::NAN };
                }
            })
        } else {
            // Text, or numbers that become text. Each different answer is looked up once.
            let mut known: HashMap<u64, Option<Value>> = HashMap::new();
            let mut built = Builder::default();
            for row in 0..self.rows {
                let key = if answers.column.is_text() { answers.word(row) as u64 } else { answers.number(row).to_bits() };
                let value = known.entry(key).or_insert_with(|| answers.value(row).as_ref().and_then(new));
                match value {
                    None => built.nothing(),
                    Some(Value::Number(n)) => built.number(*n),
                    Some(Value::Text(t)) => built.cell(t, b'.'),
                }
            }
            built.finish()?
        };
        let mut labels: Vec<ValueLabel> = Vec::new();
        for (_, rule) in &rules {
            if let (Some(to), false) = (&rule.to, rule.label.is_empty())
                && !labels.iter().any(|l| l.value == *to)
            {
                labels.push(ValueLabel { value: to.clone(), label: rule.label.clone() });
            }
        }
        if others == Others::Keep {
            // What an answer stood for stays right only if it wasn't changed.
            for l in &old.labels {
                if new(&l.value).as_ref() == Some(&l.value) && !labels.iter().any(|n| n.value == l.value) {
                    labels.push(l.clone());
                }
            }
        }
        let said = rules.iter().map(|(values, rule)| {
            let mut from: Vec<String> = values.iter().map(Value::to_string).collect();
            from.extend(rule.range.map(|[a, b]| format!("{} to {}", short(a), short(b))));
            format!("{} → {}", listed(&from), rule.to.as_ref().map_or_else(|| "missing".into(), Value::to_string))
        });
        let mut said: Vec<String> = said.collect();
        if others == Others::Missing {
            said.push("others → missing".into());
        }
        let scale = match (likely_scale(&column), old.scale) {
            (Scale::Metric, Scale::Ordinal | Scale::Categorical) => old.scale,
            (likely, _) => likely,
        };
        let variable = Variable {
            name: self.new_name(name, &format!("{}_recoded", old.name))?,
            label: old.label.clone(),
            scale,
            labels: crate::variable::in_order(labels),
            made: format!("{} recoded: {}", old.name, said.join(", ")),
            ..Variable::default()
        };
        Ok(Made { variable, column })
    }

    /// Makes one variable from several, or from one and a fixed number, which
    /// comes after the variables.
    pub fn combined(&self, variables: &[usize], number: Option<f64>, how: Combine, with_gaps: bool, name: Option<&str>) -> Result<Made, String> {
        let names: Vec<&str> = variables.iter().map(|&v| self.variables[v].name.as_str()).collect();
        self.find_numbers(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>())?;
        match number {
            None if variables.len() < 2 => return Err("Choose at least two variables to combine, or one and a fixed number.".into()),
            Some(_) if variables.is_empty() => return Err("Choose at least one variable.".into()),
            Some(_) if how == Combine::Average => return Err("An average is only made of variables. Leave the fixed number out.".into()),
            Some(n) if !n.is_finite() => return Err("The fixed number has to be a number.".into()),
            Some(0.0) if how == Combine::Quotient => return Err("Nothing can be divided by 0.".into()),
            _ => {}
        }
        if with_gaps && !matches!(how, Combine::Sum | Combine::Average) {
            return Err("Only a sum or an average can be made where some of the answers are missing.".into());
        }
        let answers: Vec<Answers> = variables.iter().map(|&v| self.answers(v)).collect();
        let column = compute(self.rows, |from, into| {
            let mut next = vec![0.0; into.len()];
            let mut found = vec![0u32; into.len()];
            answers[0].copy(from, into);
            for (v, found) in into.iter_mut().zip(&mut found) {
                *found = u32::from(!v.is_nan());
                if with_gaps && v.is_nan() {
                    *v = 0.0;
                }
            }
            for answers in &answers[1..] {
                answers.copy(from, &mut next);
                for ((v, next), found) in into.iter_mut().zip(&next).zip(&mut found) {
                    *found += u32::from(!next.is_nan());
                    match how {
                        Combine::Sum | Combine::Average if with_gaps => *v += if next.is_nan() { 0.0 } else { *next },
                        Combine::Sum | Combine::Average => *v += next,
                        Combine::Difference => *v -= next,
                        Combine::Product => *v *= next,
                        Combine::Quotient => *v = if *next == 0.0 { f64::NAN } else { *v / next },
                    }
                }
            }
            for (v, found) in into.iter_mut().zip(found) {
                if with_gaps && found == 0 {
                    *v = f64::NAN;
                } else if how == Combine::Average {
                    *v /= if with_gaps { f64::from(found) } else { answers.len() as f64 };
                } else if let Some(number) = number {
                    *v = match how {
                        Combine::Sum | Combine::Average => *v + number,
                        Combine::Difference => *v - number,
                        Combine::Product => *v * number,
                        Combine::Quotient => *v / number,
                    };
                }
            }
        });
        let fixed = number.map(|n| if n < 0.0 { format!("({})", short(n)) } else { short(n) });
        let all: Vec<&str> = names.iter().copied().chain(fixed.as_deref()).collect();
        let made = match how {
            Combine::Average => format!("Average of {}", all_listed(&names)),
            Combine::Sum => all.join(" + "),
            Combine::Difference => all.join(" − "),
            Combine::Product => all.join(" × "),
            Combine::Quotient => all.join(" ÷ "),
        };
        let made = if with_gaps { format!("{made}, of the answers there are") } else { made };
        let name = self.new_name(name, &how.name_for(&names))?;
        Ok(Made { variable: Variable { name, scale: likely_scale(&column), made, ..Variable::default() }, column })
    }

    /// Makes a variable of 0 and 1 for each different answer.
    pub fn dummies(&self, variable: usize, without: Option<&Value>) -> Result<Vec<Made>, String> {
        const MOST: usize = 100;
        let old = &self.variables[variable];
        let found = tally(self, variable, &Rows::All(self.rows), MOST);
        if found.different > MOST {
            return Err(format!("{} has {} different answers. Dummy variables can be made for up to {MOST}.", old.name, crate::grouped(found.different)));
        }
        let mut values: Vec<Value> = found.values.into_iter().map(|c| c.value).collect();
        if let Some(without) = without.map(|v| old.value_of(v)) {
            let before = values.len();
            values.retain(|v| *v != without && v.exact() != without.exact());
            if values.len() == before {
                return Err(format!("Nobody answered {without} in {}.", old.name));
            }
        }
        if values.is_empty() {
            return Err(format!("{} has no answers.", old.name));
        }
        let answers = self.answers(variable);
        let mut made: Vec<Made> = Vec::new();
        for value in values {
            let column = if let (Value::Text(text), Column::Text(_, words)) = (&value, answers.column) {
                let this = words.iter().position(|w| w == Some(text)).map_or(NO_WORD, |n| n as i32);
                compute(self.rows, |from, into| {
                    for (row, v) in (from..).zip(into) {
                        let word = answers.word(row);
                        *v = if word == NO_WORD { f64::NAN } else { f64::from(u8::from(word == this)) };
                    }
                })
            } else {
                let Value::Number(this) = value else { continue };
                compute(self.rows, |from, into| {
                    answers.copy(from, into);
                    into.iter_mut().filter(|v| !v.is_nan()).for_each(|v| *v = f64::from(u8::from(*v == this)));
                })
            };
            let meaning = old.label_of(&value).map_or_else(|| value.to_string(), String::from);
            let wanted = format!("{}_{}", old.name, tidy(&value.to_string()));
            let mut name = self.free_name(&wanted);
            while made.iter().any(|m| m.variable.name == name) {
                name.push('_');
            }
            let labels = vec![ValueLabel { value: Value::Number(0.0), label: "Other".into() }, ValueLabel { value: Value::Number(1.0), label: meaning.clone() }];
            made.push(Made { variable: Variable { name, scale: Scale::Binary, labels, made: format!("1 where {} is {meaning}, else 0", old.name), ..Variable::default() }, column });
        }
        Ok(made)
    }

    /// A group for each different answer, or each combination of the answers to
    /// several variables, with at least this many rows. Also says how many.
    pub fn groups_from(&self, variables: &[usize], at_least: usize) -> Result<Vec<(Group, usize)>, String> {
        const MOST: usize = 200;
        if variables.is_empty() {
            return Err("Choose the variables to make groups from.".into());
        }
        let mut places: Vec<(Vec<Value>, Vec<u64>)> = Vec::new();
        for &v in variables {
            let found = tally(self, v, &Rows::All(self.rows), MOST);
            if found.different > MOST {
                return Err(format!("{} has {} different answers, which would make too many groups. Recode it into fewer first.", self.variables[v].name, crate::grouped(found.different)));
            }
            let values: Vec<Value> = found.values.into_iter().map(|c| c.value).collect();
            let keys = match &self.columns[v] {
                Column::Text(_, words) => values.iter().map(|value| words.iter().position(|w| w == Some(value.exact().as_str())).unwrap_or_default() as u64).collect(),
                _ => values.iter().map(|value| if let Value::Number(n) = value { (n + 0.0).to_bits() } else { 0 }).collect(),
            };
            places.push((values, keys));
        }
        let of: Vec<(Answers, HashMap<u64, usize>)> = variables.iter().zip(&places).map(|(&v, (_, keys))| (self.answers(v), keys.iter().copied().zip(0..).collect())).collect();
        let mut counts: HashMap<Vec<usize>, usize> = HashMap::new();
        'rows: for row in 0..self.rows {
            let mut at = Vec::with_capacity(of.len());
            for (answers, places) in &of {
                let key = if answers.column.is_text() { answers.word(row) as u64 } else { (answers.number(row) + 0.0).to_bits() };
                let Some(place) = places.get(&key) else { continue 'rows };
                at.push(*place);
            }
            *counts.entry(at).or_default() += 1;
        }
        let mut found: Vec<(Vec<usize>, usize)> = counts.into_iter().filter(|(_, n)| *n >= at_least.max(1)).collect();
        found.sort();
        if found.len() > MOST {
            return Err(format!("That would make {} groups. Choose fewer variables, or ask for more rows in each group.", crate::grouped(found.len())));
        }
        if found.is_empty() {
            return Err(format!("No group would have {}.", crate::count(at_least.max(1), "row", "rows")));
        }
        let group = |at: &[usize]| {
            let conditions: Vec<Condition> = at
                .iter()
                .zip(variables)
                .zip(&places)
                .map(|((&at, &v), (values, _))| Condition { variable: self.variables[v].name.clone(), test: Test::Is, values: vec![values[at].clone()] })
                .collect();
            let name = conditions.iter().zip(variables).map(|(c, &v)| format!("{} = {}", c.variable, self.variables[v].label_of(&c.values[0]).map_or_else(|| c.values[0].to_string(), String::from)));
            Group { name: name.collect::<Vec<_>>().join(", "), conditions }
        };
        Ok(found.into_iter().map(|(at, n)| (group(&at), n)).collect())
    }

    /// Only these rows, in this order.
    pub fn taken(&self, rows: &Rows) -> Data {
        let Rows::These(places) = rows else { return self.clone() };
        let columns = self.columns.par_iter().map(|column| match column {
            Column::Text(codes, words) => {
                let texts = places.iter().map(|&row| usize::try_from(codes[row as usize]).ok().map(|word| words.value(word)));
                Column::from_texts(texts).unwrap_or_else(|_| Column::Text(places.iter().map(|&row| codes[row as usize]).collect(), words.clone()))
            }
            _ => {
                let mut values = vec![0.0; places.len()];
                values.par_chunks_mut(1 << 14).zip(places.par_chunks(1 << 14)).for_each(|(into, rows)| column.pick(rows, into));
                Column::from_numbers(&values)
            }
        });
        Data { rows: places.len(), variables: self.variables.clone(), columns: columns.collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{data, numbers, texts};

    const NO: f64 = f64::NAN;

    fn sample() -> Data {
        let mut d = data(vec![
            numbers("q1", &[1.0, 2.0, 5.0, NO, -99.0]),
            numbers("q2", &[4.0, NO, 0.0, NO, 2.0]),
            texts("town", &["Rome", "Bern", "Rome", "", "x"]),
            numbers("sex", &[1.0, 2.0, 1.0, 2.0, 1.0]),
        ]);
        d.variables[0].missing = vec![Value::Number(-99.0)];
        d.variables[0].labels = vec![ValueLabel { value: Value::Number(1.0), label: "Never".into() }, ValueLabel { value: Value::Number(5.0), label: "Always".into() }];
        d.variables[3].labels = vec![ValueLabel { value: Value::Number(1.0), label: "Woman".into() }];
        d
    }

    fn back(made: &Made) -> Vec<Option<f64>> {
        (0..made.column.len()).map(|r| Some(made.column.number(r)).filter(|v| !v.is_nan())).collect()
    }

    fn words(column: &Column) -> Vec<Option<&str>> {
        (0..column.len()).map(|r| column.text(r)).collect()
    }

    #[test]
    fn scales_are_turned_around() {
        let made = sample().reversed(0, None, None).unwrap();
        assert_eq!(back(&made), [Some(5.0), Some(4.0), Some(1.0), None, None]);
        assert_eq!((made.variable.name.as_str(), made.variable.made.as_str()), ("q1_reversed", "q1 turned around, 1 to 5"));
        assert_eq!(made.variable.label_of(&Value::Number(1.0)), Some("Always"));
        assert_eq!(back(&sample().reversed(0, Some([1.0, 7.0]), Some("r")).unwrap())[0], Some(7.0));
        assert!(sample().reversed(2, None, None).unwrap_err().contains("holds text"));
        assert!(sample().reversed(0, None, Some("q2")).unwrap_err().contains("already"));
    }

    #[test]
    fn answers_get_new_values() {
        let rule = |values: &[&str], range: Option<[f64; 2]>, to: &str| Recode {
            values: values.iter().map(|v| Value::typed(v)).collect(),
            range,
            to: Some(to).filter(|t| !t.is_empty()).map(Value::typed),
            label: String::new(),
        };
        let d = sample();
        let made = d.recoded(0, &[rule(&["Never"], None, "0"), rule(&[], Some([2.0, 4.0]), "")], Others::Keep, None).unwrap();
        assert_eq!(back(&made), [Some(0.0), None, Some(5.0), None, None]);
        assert_eq!((made.variable.name.as_str(), made.variable.made.as_str()), ("q1_recoded", "q1 recoded: 1 → 0, 2 to 4 → missing"));
        assert_eq!((made.variable.label_of(&Value::Number(1.0)), made.variable.label_of(&Value::Number(5.0))), (None, Some("Always")));
        let made = d.recoded(0, &[rule(&["1", "2"], None, "low")], Others::Missing, None).unwrap();
        assert_eq!(words(&made.column), [Some("low"), Some("low"), None, None, None]);
        let made = d.recoded(2, &[rule(&["Rome"], None, "1"), rule(&["Bern", "x"], None, "2")], Others::Missing, None).unwrap();
        assert_eq!(back(&made), [Some(1.0), Some(2.0), Some(1.0), None, Some(2.0)]);
        assert!(d.recoded(0, &[rule(&["Often"], None, "1")], Others::Keep, None).unwrap_err().contains("“Often”"));
        assert!(d.recoded(0, &[], Others::Keep, None).is_err());
    }

    #[test]
    fn variables_are_combined() {
        let d = sample();
        let make = |how, with_gaps| back(&d.combined(&[0, 1], None, how, with_gaps, None).unwrap());
        assert_eq!(make(Combine::Sum, false), [Some(5.0), None, Some(5.0), None, None]);
        assert_eq!(make(Combine::Sum, true), [Some(5.0), Some(2.0), Some(5.0), None, Some(2.0)]);
        assert_eq!(make(Combine::Average, false), [Some(2.5), None, Some(2.5), None, None]);
        assert_eq!(make(Combine::Average, true), [Some(2.5), Some(2.0), Some(2.5), None, Some(2.0)]);
        assert_eq!(make(Combine::Difference, false), [Some(-3.0), None, Some(5.0), None, None]);
        assert_eq!(make(Combine::Product, false), [Some(4.0), None, Some(0.0), None, None]);
        assert_eq!(make(Combine::Quotient, false), [Some(0.25), None, None, None, None]);
        let made = d.combined(&[0, 1], None, Combine::Average, false, None).unwrap().variable;
        assert_eq!((made.name.as_str(), made.made.as_str()), ("q_average", "Average of q1 and q2"));
        assert!(d.combined(&[0], None, Combine::Sum, false, None).is_err() && d.combined(&[0, 2], None, Combine::Sum, false, None).is_err());
        assert!(d.combined(&[0, 1], None, Combine::Product, true, None).is_err());
        // With a fixed number.
        let fixed = |variables: &[usize], number, how, with_gaps| d.combined(variables, Some(number), how, with_gaps, None);
        let first = back(&fixed(&[0], 10.0, Combine::Product, false).unwrap());
        assert_eq!(first, [Some(10.0), Some(20.0), Some(50.0), None, None]);
        assert_eq!(back(&fixed(&[0, 1], -1.0, Combine::Sum, true).unwrap()), [Some(4.0), Some(1.0), Some(4.0), None, Some(1.0)]);
        assert_eq!(back(&fixed(&[0, 1], 2.0, Combine::Quotient, false).unwrap())[0], Some(0.125));
        assert_eq!(fixed(&[0], -2.5, Combine::Difference, false).unwrap().variable.made, "q1 − (-2.5)");
        assert!(fixed(&[0], 0.0, Combine::Quotient, false).is_err() && fixed(&[0], 1.0, Combine::Average, false).is_err() && fixed(&[], 1.0, Combine::Sum, false).is_err());
    }

    #[test]
    fn categories_become_dummies() {
        let made = sample().dummies(2, None).unwrap();
        assert_eq!(made.iter().map(|m| m.variable.name.as_str()).collect::<Vec<_>>(), ["town_Bern", "town_Rome", "town_x"]);
        assert_eq!(back(&made[1]), [Some(1.0), Some(0.0), Some(1.0), None, Some(0.0)]);
        let made = sample().dummies(3, Some(&Value::Number(2.0))).unwrap();
        assert_eq!((made.len(), made[0].variable.made.as_str()), (1, "1 where sex is Woman, else 0"));
        assert_eq!(back(&made[0]), [Some(1.0), Some(0.0), Some(1.0), Some(0.0), Some(1.0)]);
        assert!(sample().dummies(3, Some(&Value::Number(7.0))).unwrap_err().contains("Nobody"));
    }

    #[test]
    fn groups_come_from_answers() {
        let names = |found: Vec<(Group, usize)>| found.into_iter().map(|(g, n)| (g.name, n)).collect::<Vec<_>>();
        assert_eq!(names(sample().groups_from(&[3], 1).unwrap()), [("sex = Woman".into(), 3), ("sex = 2".into(), 2)]);
        let both = sample().groups_from(&[3, 2], 1).unwrap();
        for (group, n) in &both {
            assert_eq!(crate::matching(&sample(), &group.conditions, &crate::Progress::default()).unwrap().len(), *n, "{}", group.name);
        }
        assert_eq!(names(both), [("sex = Woman, town = Rome".into(), 2), ("sex = Woman, town = x".into(), 1), ("sex = 2, town = Bern".into(), 1)]);
        assert_eq!(sample().groups_from(&[3, 2], 2).unwrap().len(), 1);
        assert!(sample().groups_from(&[3], 9).unwrap_err().contains("9 rows"));
    }

    #[test]
    fn some_rows_become_data_of_their_own() {
        let part = sample().taken(&Rows::These(std::sync::Arc::new(vec![4, 1])));
        assert_eq!((part.rows, words(&part.columns[2])), (2, vec![Some("x"), Some("Bern")]));
        assert_eq!((part.columns[0].number(0), part.columns[1].number(0), part.columns[1].number(1).is_nan()), (-99.0, 2.0, true));
        let Column::Text(_, words) = &part.columns[2] else { panic!("not text") };
        assert_eq!(arrow_array::Array::len(words), 2, "texts of other rows are gone");
    }
}
