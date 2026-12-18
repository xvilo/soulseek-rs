//! Downloads and uploads.

#![expect(dead_code, reason = "the transfer engine wires these up next")]

mod local_path;
mod persist;
mod queue;
mod throttle;
