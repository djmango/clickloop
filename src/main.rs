//! clickloop: repeat a sequence of key presses and mouse clicks.
//!
//! A cross-platform port of `auto-click.swift`. The sequence language is the
//! same, and one command runs unchanged on macOS, Windows and Linux.
//!
//! One binary serves both faces: started with no arguments it opens the window,
//! and any argument makes it a command line run. There is no second executable
//! to find.

fn main() {
    // A bare `clickloop` is the window. An empty argument list is the only
    // signal for it; every command line flag therefore still works as before.
    let bare = std::env::args_os().len() == 1;
    if bare {
        #[cfg(feature = "window")]
        {
            clickloop::window::run();
            std::process::exit(0);
        }
        // Without the window feature a bare invocation prints usage, which is
        // the only thing it can do.
    }
    std::process::exit(clickloop::run());
}
