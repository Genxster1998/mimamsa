//! The app is made of the kit's own controls (`crates/ui`), which look alike
//! and have names. egui's bare ones are kept out of `crates/app`.

use std::path::{Path, PathBuf};

const INSTEAD: &[(&str, &str)] = &[
    ("egui::Modal::new(", "ui::modal or ui::confirm"),
    ("egui::Window::new(", "ui::window, ui::plain_window or ui::maximizable_window"),
    ("egui::Panel::left(", "ui::left_panel"),
    ("egui::Panel::right(", "ui::right_panel"),
    ("egui::ScrollArea::", "ui::Scroll or ui::virtual_rows"),
    ("egui::DragValue::new(", "ui::Number"),
    ("egui::TextEdit::", "ui::TextEdit"),
    ("egui::ComboBox::", "ui::select"),
    ("egui::CollapsingHeader::new(", "ui::fold or ui::collapsible"),
    ("hyperlink_to(", "ui::web_link"),
    (".color(ui::WARNING)", "ui::warning(ui) or ui::notice"),
    (".color(ui::ERROR)", "ui::error(ui) or ui::notice"),
    (".color(ui::GOOD)", "ui::good(ui) or ui::notice"),
];

#[test]
fn the_app_uses_the_kits_controls() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect(&src, &mut files);
    assert!(files.len() > 5, "the sources were not found");
    let mut wrong = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let code = text.split("#[cfg(test)]").next().unwrap_or(&text);
        for (n, line) in code.lines().enumerate() {
            let line = line.split("//").next().unwrap_or("");
            let at = format!("{}:{}", file.strip_prefix(&src).unwrap().display(), n + 1);
            for (bare, kit) in INSTEAD {
                if line.contains(bare) {
                    wrong.push(format!("{at}: use {kit}, not `{bare}`"));
                }
            }
            if line.split("add_space(").nth(1).is_some_and(|a| a.starts_with(|c: char| c.is_ascii_digit())) {
                wrong.push(format!("{at}: use ui::space for gaps, not a number"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// What takes egui's one lock for as long as the function in it runs.
const LOCKS: [&str; 11] = ["data(|", "data_mut(|", "input(|", "input_mut(|", "memory(|", "memory_mut(|", "output(|", "output_mut(|", "fonts(|", "fonts_mut(|", "options(|"];

/// What needs that lock, too. Inside, it waits for itself for ever: the window freezes.
const NEEDS: [&str; 14] = [
    "clicked()",
    "clicked_by(",
    "dragged()",
    "hovered()",
    "has_focus()",
    "lost_focus()",
    "changed()",
    "ctx()",
    "ctx.",
    "ui.",
    "request_",
    "is_pointer_button_down_on()",
    "context_menu(",
    "rect_contains_pointer(",
];

#[test]
fn nothing_asks_egui_while_it_is_being_asked() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    collect(&crates.join("app/src"), &mut files);
    collect(&crates.join("ui/src"), &mut files);
    let (mut wrong, mut seen) = (Vec::new(), 0);
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (at, what) in LOCKS.iter().flat_map(|l| text.match_indices(&format!(".{l}")).map(|(at, _)| (at, *l)).collect::<Vec<_>>()) {
            seen += 1;
            let inside = within(&text[at + 1 + what.find('(').unwrap()..]);
            if let Some(needs) = NEEDS.iter().find(|n| inside.contains(**n)) {
                wrong.push(format!("{}:{}: `{needs}` inside `{what}`: ask before, and use the answer", file.display(), text[..at].lines().count()));
            }
        }
    }
    assert!(seen > 50, "only {seen} places were found");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// What is between the bracket that this begins with and the one that closes it.
fn within(text: &str) -> &str {
    let mut open = 0;
    let end = text.char_indices().find(|(_, c)| {
        open += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        open == 0
    });
    &text[..end.map_or(text.len(), |(at, _)| at)]
}

fn collect(dir: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, into);
        } else if path.extension().is_some_and(|x| x == "rs") {
            into.push(path);
        }
    }
}
