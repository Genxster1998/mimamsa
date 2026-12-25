// A window, not a console, when opened on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use mimamsa::control::{link::Way, mcp};
use mimamsa::{command, window};

/// Faster than the usual one, and it hands memory back after big jobs, where
/// macOS would keep about a gigabyte after importing 5 million rows.
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

const HELP: &str = "Mimamsa: statistics for social science

  mimamsa                    open the app
  mimamsa mcp                let an AI app use Mimamsa, over MCP
  mimamsa mcp --new-window   the same, never in a window that is already open
  mimamsa mcp --no-window    the same, without any window
  mimamsa commands           list everything AI can have it do, as JSON
  mimamsa --version";

fn main() -> ExitCode {
    // Notes go to the error output: the usual one belongs to MCP.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let done: Result<(), Box<dyn std::error::Error>> = match arguments.as_slice() {
        [] => window::open(None).map_err(Into::into),
        ["--control", door] => window::open(Some(PathBuf::from(door))).map_err(Into::into),
        ["mcp"] => mcp::serve(Way::Window),
        ["mcp", "--new-window"] => mcp::serve(Way::NewWindow),
        ["mcp", "--no-window"] => mcp::serve(Way::NoWindow),
        ["commands"] => serde_json::to_string_pretty(command::all()).map(|list| println!("{list}")).map_err(Into::into),
        ["--version"] => {
            println!("Mimamsa {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => {
            eprintln!("Mimamsa doesn't know `{}`.\n\n{HELP}", arguments.join(" "));
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Mimamsa stopped: {e}");
            ExitCode::FAILURE
        }
    }
}
