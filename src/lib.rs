//! clickloop - repeat a sequence of key presses and mouse clicks.
//!
//! A cross-platform port of the macOS `auto-click.swift` script. The sequence
//! expression language is unchanged; the only platform specific part lives in
//! [`platform`], which drives the `rdev` crate.

pub mod cli;
pub mod control;
pub mod keys;
pub mod platform;
pub mod sequence;

// The window. Compiled out when the `window` feature is off, so a headless
// build is still possible without the whole GUI stack.
#[cfg(feature = "window")]
pub mod hotkey;
#[cfg(feature = "window")]
pub mod state;
#[cfg(feature = "window")]
pub mod store;
#[cfg(feature = "window")]
pub mod theme;
#[cfg(feature = "window")]
pub mod view;
#[cfg(feature = "window")]
pub mod window;

pub use control::{Control, TriggerState};
pub use keys::{key_names, parse_stroke, Stroke};
pub use sequence::{describe, parse, Action};

/// Runs the command line tool and returns the process exit code.
pub fn run() -> i32 {
    cli::run()
}
