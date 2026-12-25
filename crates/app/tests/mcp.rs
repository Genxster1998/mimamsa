//! `mimamsa mcp` as an AI app sees it, in both versions of MCP in use.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use base64::Engine as _;
use serde_json::{Value, json};

struct Client {
    server: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    ids: u64,
    /// The current protocol says these on every request.
    meta: Option<Value>,
    home: std::path::PathBuf,
}

impl Client {
    fn start(test: &str, meta: Option<Value>) -> Self {
        let home = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("home-{test}"));
        let _ = std::fs::remove_dir_all(&home);
        let mut server =
            Command::new(env!("CARGO_BIN_EXE_mimamsa")).args(["mcp", "--no-window"]).env("MIMAMSA_HOME", &home).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
        let (to, from) = (server.stdin.take(), BufReader::new(server.stdout.take().unwrap()));
        Self { server, to, from, ids: 0, meta, home }
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.to.as_mut().unwrap(), "{message}").unwrap();
    }

    fn ask(&mut self, method: &str, mut params: Value) -> Value {
        self.ids += 1;
        if let Some(meta) = &self.meta {
            params["_meta"] = meta.clone();
        }
        self.send(&json!({ "jsonrpc": "2.0", "id": self.ids, "method": method, "params": params }));
        loop {
            let mut line = String::new();
            assert!(self.from.read_line(&mut line).unwrap() > 0, "{method}: the server left");
            let answer: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{method}: {e} in {line}"));
            if answer["id"] == self.ids {
                return answer;
            }
        }
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let answer = self.ask("tools/call", json!({ "name": name, "arguments": arguments }));
        assert!(answer.get("error").is_none(), "{name}: {answer}");
        answer["result"].clone()
    }

    /// Everything the app offers, whichever way it was greeted.
    fn use_it(&mut self) {
        let list = self.ask("tools/list", json!({}))["result"].clone();
        let names: Vec<&str> = list["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        for tool in ["app_status", "set_theme", "quit", "ui_widget_tree", "ui_click", "ui_screenshot"] {
            assert!(names.contains(&tool), "no {tool} in {names:?}");
        }
        for tool in list["tools"].as_array().unwrap() {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
            assert!(tool["annotations"]["readOnlyHint"].is_boolean(), "{tool}");
        }

        let done = self.call("set_theme", json!({ "theme": "dark" }));
        assert_eq!(done["structuredContent"]["theme"], "dark", "{done}");
        let text: Value = serde_json::from_str(done["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, done["structuredContent"], "the same for apps that only read text");
        let kept = std::fs::read_to_string(self.home.join("settings.json")).unwrap();
        assert!(kept.contains("\"dark\""), "{kept}");

        let wrong = self.call("set_theme", json!({ "theme": "pink" }));
        assert_eq!(wrong["isError"], true, "{wrong}");
        assert_ne!(self.call("app_status", json!({}))["isError"], true);
        let pressed = self.call("ui_click", json!({ "label_contains": "About Mimamsa" }));
        assert_ne!(pressed["isError"], true, "{pressed}");
        assert_eq!(self.call("app_status", json!({}))["structuredContent"]["dialogs"], json!(["about"]));
        let none = self.ask("tools/call", json!({ "name": "fly", "arguments": {} }));
        assert!(none["error"]["message"].as_str().unwrap().contains("fly"), "{none}");
    }

    fn leave(mut self) {
        drop(self.to.take());
        assert!(self.server.wait().unwrap().success(), "it stops when the AI app leaves");
    }
}

#[test]
fn an_ai_app_with_the_current_protocol() {
    let mut c = Client::start(
        "current",
        Some(json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {},
        })),
    );
    let found = c.ask("server/discover", json!({}))["result"].clone();
    assert!(found["supportedVersions"].as_array().unwrap().contains(&json!("2026-07-28")), "{found}");
    assert!(found["instructions"].as_str().unwrap().contains("app_status"), "{found}");
    let list = c.ask("tools/list", json!({}))["result"].clone();
    assert_eq!((&list["resultType"], &list["cacheScope"]), (&json!("complete"), &json!("public")), "{list}");
    assert!(list["ttlMs"].as_u64().unwrap() > 0);
    c.use_it();
    c.leave();
}

#[test]
fn an_ai_app_with_the_earlier_protocol() {
    let mut c = Client::start("earlier", None);
    let hello = c.ask("initialize", json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }))["result"].clone();
    assert_eq!((&hello["protocolVersion"], &hello["serverInfo"]["name"]), (&json!("2025-11-25"), &json!("mimamsa")), "{hello}");
    assert!(hello["instructions"].as_str().unwrap().contains("app_status"));
    c.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    c.use_it();
    c.leave();
}

/// Needs graphics, so it runs only where pictures are wanted.
#[test]
fn an_ai_app_gets_pictures() {
    if std::env::var_os("MIMAMSA_SHOTS").is_none() {
        return;
    }
    let mut c = Client::start("pictures", None);
    c.ask("initialize", json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }));
    c.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    let result = c.call("ui_screenshot", json!({}));
    let image = result["content"].as_array().unwrap().iter().find(|c| c["type"] == "image").unwrap_or_else(|| panic!("{result}"));
    let png = base64::engine::general_purpose::STANDARD.decode(image["data"].as_str().unwrap()).unwrap();
    assert!(png.starts_with(b"\x89PNG"), "{}", image["mimeType"]);
    c.leave();
}
