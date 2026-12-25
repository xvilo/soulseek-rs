//! Seek's desktop front-end.

// Nearly every function in a front-end is called for its result, so the
// attribute would sit on almost all of them and say nothing.
#![allow(clippy::must_use_candidate)]

pub mod actions;
pub mod app;
pub mod components;
pub mod connect;
pub mod emoji;
pub use slsk_demo as demo;
pub mod fonts;
pub mod inputs;
pub mod link_scheme;
pub mod menus;
pub mod model;
pub mod notifier;
pub mod platform;
pub mod screen;
pub mod theme;
pub mod views;

#[cfg(test)]
mod ui_tests;
