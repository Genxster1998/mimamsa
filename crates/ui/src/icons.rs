use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE: &str = include_str!("../assets/fonts/lucide-codepoints.txt");

fn table() -> &'static HashMap<&'static str, char> {
    static T: OnceLock<HashMap<&'static str, char>> = OnceLock::new();
    T.get_or_init(|| {
        TABLE
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let (name, hex) = l.split_once(' ')?;
                Some((name, char::from_u32(u32::from_str_radix(hex.trim(), 16).ok()?)?))
            })
            .collect()
    })
}

pub fn icon(name: &str) -> String {
    table().get(name).map(|c| c.to_string()).unwrap_or_default()
}

pub fn with(name: &str, label: &str) -> String {
    let i = icon(name);
    if i.is_empty() { label.to_string() } else { format!("{i}  {label}") }
}

pub fn shortcut(s: &str) -> String {
    if cfg!(target_os = "macos") { mac_shortcut(s) } else { s.split('+').map(|p| if p == "Cmd" || p == "Control" { "Ctrl" } else { key_symbol(p) }).collect::<Vec<_>>().join("+") }
}

fn mac_shortcut(s: &str) -> String {
    let rank = |p: &str| match p {
        "Control" => Some(0),
        "Alt" => Some(1),
        "Shift" => Some(2),
        "Cmd" | "Ctrl" => Some(3),
        _ => None,
    };
    let mut mods: Vec<&str> = s.split('+').filter(|p| rank(p).is_some()).collect();
    mods.sort_by_key(|p| rank(p));
    mods.dedup_by_key(|p| rank(p));
    let keys = s.split('+').filter(|p| rank(p).is_none()).map(|p| match p {
        "Delete" | "Backspace" => "⌫",
        "Escape" => "Esc",
        "Home" => "↖",
        other => key_symbol(other),
    });
    mods.iter()
        .map(|p| match *p {
            "Control" => "⌃",
            "Alt" => "⌥",
            "Shift" => "⇧",
            _ => "⌘",
        })
        .chain(keys)
        .collect()
}

fn key_symbol(name: &str) -> &str {
    egui::Key::from_name(name).map(|k| k.symbol_or_name()).unwrap_or(name)
}

/// Is this character one of the icon font's pictures, rather than text?
/// `scripts/icon-font` put them there.
pub fn is_picture(c: char) -> bool {
    ('\u{f0000}'..='\u{ffffd}').contains(&c)
}

#[cfg(test)]
mod tests {
    #[test]
    fn mac_shortcuts_in_apples_order() {
        use super::mac_shortcut;
        assert_eq!(mac_shortcut("Cmd+Shift+U"), "⇧⌘U");
        assert_eq!(mac_shortcut("Cmd+Alt+V"), "⌥⌘V");
        assert_eq!(mac_shortcut("Cmd+Shift+Alt+B"), "⌥⇧⌘B");
        assert_eq!(mac_shortcut("Shift+Y"), "⇧Y");
        assert_eq!(mac_shortcut("Cmd+K"), "⌘K");
        assert_eq!(mac_shortcut("Backspace"), "⌫");
        assert_eq!(mac_shortcut("Ctrl+Z"), "⌘Z");
    }

    #[test]
    fn all_referenced_icons_exist_in_font() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        let mut files = Vec::new();
        collect_rs(&root.join("crates"), &mut files);
        files.sort();
        let mut checked = 0usize;
        let mut missing = Vec::new();
        for path in &files {
            let src = std::fs::read_to_string(path).unwrap();
            let rel = path.strip_prefix(&root).unwrap().display().to_string();
            for (line, name) in extract_icon_names(&src) {
                checked += 1;
                if !super::table().contains_key(name.as_str()) {
                    missing.push(format!("{rel}:{line}: unknown icon \"{name}\""));
                }
            }
        }
        assert!(checked > 10, "found only {checked} icons in the code: is it still looking in the right place?");
        assert!(missing.is_empty(), "unknown Lucide icons ({}):\n{}", missing.len(), missing.join("\n"));
    }

    fn collect_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_rs(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    fn extract_icon_names(src: &str) -> Vec<(usize, String)> {
        let code = src.split("#[cfg(test)]").next().unwrap_or(src);
        let bytes = code.as_bytes();
        let len = bytes.len();
        let mut out = Vec::new();
        let mut i = 0;
        let mut line = 1usize;

        let calls: &[(&str, usize)] = &[
            ("icons::icon(", 0),
            ("icons::with(", 0),
            ("icon_button(", 1),
            ("icon_button_if(", 2),
            ("row_icon(", 1),
            ("row_icon_if(", 2),
            ("row_icon_button_if(", 2),
            ("square_icon(", 1),
            ("square_icon_button(", 1),
            ("toolbar_button(", 1),
            ("toolbar_toggle(", 1),
            ("dialog_title(", 1),
            ("confirm(", 2),
            ("window(", 1),
        ];

        while i < len {
            if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                i += 2;
                let mut depth = 1usize;
                while i + 1 < len && depth > 0 {
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            if bytes[i] == b'"' {
                i = skip_string(bytes, i, &mut line);
                continue;
            }
            if bytes[i] == b'\n' {
                line += 1;
                i += 1;
                continue;
            }
            if bytes[i..].starts_with(b"icon:") && (i == 0 || !is_ident(bytes[i - 1])) {
                let mut j = i + 5;
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < len
                    && bytes[j] == b'"'
                    && let Some((name, _)) = read_string(bytes, j)
                    && !name.is_empty()
                {
                    out.push((line, name));
                }
                i += 5;
                continue;
            }
            let mut matched = false;
            for &(pat, arg_idx) in calls {
                if bytes[i..].starts_with(pat.as_bytes()) && (i == 0 || !is_ident(bytes[i - 1])) {
                    if let Some(name) = read_arg_string(bytes, i + pat.len(), arg_idx)
                        && !name.is_empty()
                    {
                        out.push((line, name));
                    }
                    i += pat.len();
                    matched = true;
                    break;
                }
            }
            if !matched {
                i += 1;
            }
        }
        out
    }

    fn is_ident(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    fn skip_string(bytes: &[u8], start: usize, line: &mut usize) -> usize {
        let mut i = start + 1;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'\n' {
                *line += 1;
            }
            if bytes[i] == b'"' {
                return i + 1;
            }
            i += 1;
        }
        bytes.len()
    }

    fn read_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
        if bytes.get(start) != Some(&b'"') {
            return None;
        }
        let mut s = String::new();
        let mut i = start + 1;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                return None;
            }
            if bytes[i] == b'"' {
                return Some((s, i + 1));
            }
            s.push(bytes[i] as char);
            i += 1;
        }
        None
    }

    fn read_arg_string(bytes: &[u8], mut i: usize, arg_idx: usize) -> Option<String> {
        let mut depth = 0usize;
        let mut cur = 0usize;
        while i < bytes.len() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if cur == arg_idx && depth == 0 {
                return read_string(bytes, i).map(|(s, _)| s);
            }
            let b = bytes[i];
            if b == b'"' {
                let mut dummy = 0;
                i = skip_string(bytes, i, &mut dummy);
                continue;
            }
            match b {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    if depth == 0 {
                        return None;
                    }
                    depth -= 1;
                }
                b',' if depth == 0 => cur += 1,
                _ => {}
            }
            i += 1;
        }
        None
    }
}
