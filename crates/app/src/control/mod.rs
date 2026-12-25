//! How AI uses the app.
//!
//! ```text
//! AI app ── MCP over stdio ──> `mimamsa mcp` ── private socket ──> Mimamsa's window
//!                                        └──── in the same process ──> no window at all
//! ```
//!
//! Both ways take the same two kinds of request ([`Ask`]): run one of the
//! app's commands, or use the screen as a person would (read it, press
//! something, take a picture), which egui's own inspection plugin does.

pub mod headless;
pub mod link;
pub mod mcp;
pub mod picture;
#[cfg(unix)]
pub mod socket;

use egui_inspection::protocol::{Request, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::command::Object;

/// One thing asked of the app.
#[derive(Debug, Serialize, Deserialize)]
pub enum Ask {
    Command { name: String, arguments: Object },
    Screen(Request),
}

/// The one answer to it.
#[derive(Debug, Serialize, Deserialize)]
pub enum Answer {
    /// The command ran, with this result.
    Done(Value),
    Screen(Response),
    /// It couldn't be done, and why.
    Failed(String),
    /// The window is closing, or no longer lets AI in.
    Gone,
}

pub const GONE: &str = "Mimamsa's window was closed, or doesn't let AI in any more. The next request finds or opens another one.";

/// How many frames are drawn after AI did something, before its next request
/// is taken, so that it then sees what came of it. A new dialog takes two to
/// find its size and place. Animations are off while AI is connected.
const AFTER: usize = 3;

/// Whether a request changes what the window shows.
fn acts(request: &Request) -> bool {
    matches!(request, Request::ApplyEvents { .. } | Request::Resize { .. })
}

/// Leaves out what only repeats the text around it: egui also describes each
/// run of characters inside a label or a field, which AI has no use for.
fn without_repeats(response: Response) -> Response {
    let Response::Tree { step, pixels_per_point, accesskit: Some(mut tree) } = response else { return response };
    let runs: std::collections::HashSet<_> = tree.nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::TextRun).map(|(id, _)| *id).collect();
    if !runs.is_empty() {
        tree.nodes.retain(|(id, _)| !runs.contains(id));
        for (_, node) in &mut tree.nodes {
            if node.children().iter().any(|id| runs.contains(id)) {
                let kept: Vec<_> = node.children().iter().copied().filter(|id| !runs.contains(id)).collect();
                node.set_children(kept);
                node.clear_text_selection();
            }
        }
    }
    Response::Tree { step, pixels_per_point, accesskit: Some(tree) }
}
