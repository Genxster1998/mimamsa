//! What a person folded up or open, for the app to keep.
//!
//! Each thread has its own. An app draws its window in one, and tests have
//! several apps side by side.

use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Default)]
struct Folds {
    open: BTreeMap<String, bool>,
    changed: bool,
}

thread_local! {
    static FOLDS: RefCell<Folds> = RefCell::default();
}

pub fn load_folds(open: BTreeMap<String, bool>) {
    FOLDS.set(Folds { open, changed: false });
}

pub fn take_folds() -> Option<BTreeMap<String, bool>> {
    FOLDS.with_borrow_mut(|f| std::mem::take(&mut f.changed).then(|| f.open.clone()))
}

pub fn is_open(id: &str, default: bool) -> bool {
    FOLDS.with_borrow(|f| f.open.get(id).copied().unwrap_or(default))
}

pub fn set_open(id: &str, open: bool) {
    FOLDS.with_borrow_mut(|f| {
        if f.open.get(id) != Some(&open) {
            f.open.insert(id.to_string(), open);
            f.changed = true;
        }
    });
}
