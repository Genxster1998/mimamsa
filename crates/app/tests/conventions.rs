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
