//! Mimamsa's buttons, fields, windows and lists.
//!
//! Adapted from the UI kit of Mapache (<https://github.com/oxcar/mapache>,
//! commit 8ebe7fa, GPL-3.0-or-later). Changed in December 2026: moved to
//! egui 0.38, map and translation parts removed, and every control given a
//! readable name so that AI and screen readers can use it.
//!
//! The app uses these instead of egui's own widgets, so that everything looks
//! and is named the same way; `crates/app/tests/conventions.rs` checks it.

pub mod buttons;
pub mod chrome;
pub mod feedback;
pub mod forms;
pub mod grid;
pub mod headers;
pub mod icons;
pub mod inputs;
pub mod layout;
pub mod lists;
pub mod names;
pub mod paint;
pub mod state;
pub mod style;
pub mod tokens;

pub use buttons::{
    chip_button, choice_group, destructive_button, destructive_button_if, either, icon_button, icon_button_if, menu_with, primary_button, primary_button_if, row_icon, row_icon_button_if, row_icon_if,
    segmented, segmented_pick, segments, segments_width, select, select_width, square_icon, square_icon_button, stepper, submit_button, toolbar_button, toolbar_item, toolbar_toggle, value_chip,
    wide_button,
};
pub use chrome::{
    Window, bar_frame, bar_line, block, block_frame, block_in, card_frame, confirm, dialog_buttons, dialog_title, escape_on_top, header_card, inline_confirm, link_chip, link_icon, maximizable_window,
    modal, panel_frame, pill, plain_window, status_pill, strip_line, toggle_card, top_bar_frame, warning_pill, web_link, web_link_small, window, window_bar, window_frame,
};
pub use feedback::{ResponseExt, alert_card, empty_state, legend, loading_row, notice, notice_small, notice_with};
pub use forms::{FormGrid, ValueCombo, form_grid, percent_slider, recent_menu, setting_check, setting_row, setting_toggle};
pub use grid::{Cell, Cells, GRID_ROW, Grid, GridColumn, GridResponse, GridState, Look, Picked, Place};
pub use headers::{
    collapsible, collapsible_with, fold, group_gap, group_title, indent_marked, info, more, more_text, panel_title, panel_title_with, section_after_rule, section_info_after_rule, section_rule,
    section_title, section_title_about, section_title_info, show_more,
};
pub use inputs::{Number, TextEdit, commit_field, copy_block, copy_button, ellipsize, flagged, search_field, text_viewer, unflagged};
pub use layout::{Col, Flow, Scroll, ScrollOutputExt, SidePanel, col_width, contained, flow, left_panel, right_panel, scroll, table, virtual_rows, virtual_rows_to};
pub use lists::{IconRow, RowOpts, drop_line, icon_row, list_row, list_row_actions, list_row_note, row, row_sized, row_with};
pub use names::ReadableNames;
pub use paint::{turned, turned_origin};
pub use state::{is_open, load_folds, load_prefs, pref, set_open, set_pref, take_folds, take_prefs};
pub use style::{apply, set_colors, set_theme, theme_preference};
pub use tokens::{
    ACCENT, CHIP, ERROR, GOOD, MARGIN, ROW, ROW_RADIUS, SEMIBOLD, Status, WARNING, color, control, default_link, diagram, emphasis, error, field_label, good, hint, indicator, ink_on, on_accent,
    parse_hex, radius, rgb, size, space, stroke, strong, text_selection, tint, to_hex, warning, width,
};
