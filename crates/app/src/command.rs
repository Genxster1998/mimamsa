//! Everything Mimamsa can do, as named commands.
//!
//! Buttons, menus, shortcuts and AI all run these, so whatever a person can
//! do here, AI can do too. To add something to the app, add its command to
//! [`commands`](crate::commands) first and have the button run it.

use std::sync::LazyLock;

use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use crate::app::App;

/// A command's arguments by name, or a JSON Schema.
pub type Object = Map<String, Value>;

/// What running a command does to the person's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Only looks.
    Reads,
    /// Changes something, which can be changed back.
    Changes,
    /// Can lose work.
    Loses,
}

#[derive(Serialize)]
pub struct Command {
    /// What it is run by, such as `set_theme`.
    pub name: &'static str,
    /// A few words for menus and lists of commands.
    pub title: &'static str,
    /// What it does and when to use it, for people and AI.
    pub about: &'static str,
    pub effect: Effect,
    /// The JSON Schema of its arguments.
    pub input: Object,
    /// The JSON Schema of its result.
    pub output: Object,
    #[serde(skip)]
    run: Run,
}

type Run = Box<dyn Fn(&mut App, Object) -> Result<Value, String> + Send + Sync>;

impl Command {
    pub(crate) fn new<I, O>(name: &'static str, title: &'static str, effect: Effect, about: &'static str, run: fn(&mut App, I) -> Result<O, String>) -> Self
    where
        I: DeserializeOwned + JsonSchema + 'static,
        O: Serialize + JsonSchema + 'static,
    {
        let run = move |app: &mut App, arguments: Object| {
            let input = serde_json::from_value(Value::Object(arguments)).map_err(|e| format!("`{name}` can't use these arguments: {e}"))?;
            serde_json::to_value(run(app, input)?).map_err(|e| format!("`{name}` ran, but its result can't be written out: {e}"))
        };
        Self { name, title, about, effect, input: schema::<I>(SchemaSettings::draft2020_12()), output: schema::<O>(SchemaSettings::draft2020_12().for_serialize()), run: Box::new(run) }
    }
}

/// The schema without the name and notes of the Rust type behind it.
fn schema<T: JsonSchema>(settings: SchemaSettings) -> Object {
    let schema = settings.into_generator().into_root_schema_for::<T>();
    let mut object = match serde_json::to_value(schema) {
        Ok(Value::Object(object)) => object,
        _ => Object::new(),
    };
    object.remove("title");
    object.remove("description");
    object
}

/// Every command, always in the same order.
pub fn all() -> &'static [Command] {
    static ALL: LazyLock<Vec<Command>> = LazyLock::new(crate::commands::list);
    &ALL
}

pub fn find(name: &str) -> Option<&'static Command> {
    all().iter().find(|c| c.name == name)
}

/// Runs a command. The error is a sentence for whoever asked.
pub fn run(app: &mut App, name: &str, arguments: Object) -> Result<Value, String> {
    let command = find(name).ok_or_else(|| format!("There is no command `{name}`."))?;
    egui_inspection_tools::check_arguments(&command.input, &arguments)?;
    (command.run)(app, arguments)
}
