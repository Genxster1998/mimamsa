//! Mimamsa: statistics for social science, starting with PLS-SEM and CB-SEM.

pub mod analysis;
pub mod app;
pub mod board;
pub mod clipboard;
pub mod command;
mod commands;
pub mod control;
mod glance;
mod image;
pub mod jobs;
#[cfg(target_os = "macos")]
mod menu_bar;
mod procedures;
pub mod project;
pub mod results;
pub mod settings;
mod stages;
pub mod tabs;
mod together;
mod view;
mod when;
pub mod window;
