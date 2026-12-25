//! The list of commands.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::app::{App, Dialog};
use crate::command::{Command, Effect};
use crate::settings::Theme;

pub(crate) fn list() -> Vec<Command> {
    vec![
        Command::new("app_status", "Status", Effect::Reads, "Says which version this is, what is open and how the app is set. Start here to find out where things stand.", |app, _: Nothing| {
            Ok(status(app))
        }),
        Command::new("set_theme", "Set theme", Effect::Changes, "Makes the app light or dark, or follows the computer's own setting. It stays that way the next time the app opens.", set_theme),
        Command::new("open_dialog", "Open a dialog", Effect::Changes, "Opens one of the app's dialogs in front of the window, in place of any that is open.", |app, a: OpenDialog| {
            app.dialog = Some(a.dialog);
            Ok(status(app))
        }),
        Command::new("close_dialog", "Close the dialog", Effect::Changes, "Closes the dialog that is open. Does nothing if none is.", |app, _: Nothing| {
            app.dialog = None;
            Ok(status(app))
        }),
        Command::new("dismiss_message", "Dismiss the message", Effect::Changes, "Takes away the message at the top of the window that says what went wrong.", |app, _: Nothing| {
            app.problem = None;
            Ok(status(app))
        }),
        Command::new("quit", "Quit", Effect::Loses, "Closes the app. Only use it when the person asks, or to close a window you opened yourself.", |app, _: Nothing| {
            app.quit();
            Ok(status(app))
        }),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct Nothing {}

#[derive(Deserialize, JsonSchema)]
struct SetTheme {
    /// `system` follows the computer's own setting.
    theme: Theme,
}

#[derive(Deserialize, JsonSchema)]
struct OpenDialog {
    /// Which one to open.
    dialog: Dialog,
}

/// How the app stands.
#[derive(Serialize, JsonSchema)]
struct Status {
    version: &'static str,
    /// The dialog in front of the window, if one is open.
    dialog: Option<Dialog>,
    theme: Theme,
    /// Whether AI may join windows that a person opened. Only a person can change it, in Settings.
    ai_may_join: bool,
    /// How many AI apps are connected to this window.
    ai_connected: usize,
    /// What the app is telling the person at the top of the window, such as what went wrong.
    message: Option<String>,
    /// The app is about to close.
    quitting: bool,
}

fn status(app: &App) -> Status {
    Status {
        version: env!("CARGO_PKG_VERSION"),
        dialog: app.dialog,
        theme: app.settings.theme,
        ai_may_join: app.settings.ai_may_join,
        ai_connected: app.ai.connected,
        message: app.problem.clone(),
        quitting: app.quitting,
    }
}

fn set_theme(app: &mut App, a: SetTheme) -> Result<Status, String> {
    app.settings.theme = a.theme;
    app.apply_theme();
    app.save_settings()?;
    Ok(status(app))
}
