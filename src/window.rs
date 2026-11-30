//! The window: a small GPUI surface over the same engine.

use gpui::prelude::*;
use gpui::{App, Bounds, WindowBounds, WindowOptions, div, px, size};
use crate::hotkey::Router;
use crate::theme;
use crate::view::ClickloopWindow;

/// Binds the sequence field's keys. Called once at startup, and by the typing
/// proof, so the two cannot drift.
pub fn install_bindings(cx: &mut App) {
    cx.bind_keys(
        gpui_elements::editable_text::actions::default_bindings().as_keybindings(Some(
            gpui_elements::editable_text::actions::DEFAULT_INPUT_CONTEXT,
        )),
    );
}

/// Opens the window and runs until it closes.
pub fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        // The field's key bindings are not global: backspace, arrows and the
        // word deletes only work once they are bound for the input's key
        // context. Without this a typo cannot be corrected.
        install_bindings(cx);
        cx.activate(true);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(
            None,
            size(px(theme::WINDOW_WIDTH), px(theme::WINDOW_HEIGHT)),
            cx,
        );
        cx.open_window(
            WindowOptions::new()
                .window_bounds(Some(WindowBounds::Windowed(bounds)))
                .titlebar(Some(gpui::TitlebarOptions {
                    title: Some("clickloop".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                })),
            |window, cx| {
                window.set_background_appearance(gpui::WindowBackgroundAppearance::Opaque);
                // One global listener for the life of the app, so the hotkeys
                // work whether or not this window has focus.
                // Bindings come from disk, so a rebind survives a restart.
                let router = Router::start(&crate::store::load_bindings());
                cx.new(|cx| ClickloopWindow::new(router, cx))
            },
        )
        .expect("failed to open the clickloop window");
    });
}

/// Kept so the binary always links the panel body type.
#[allow(dead_code)]
fn _filler() -> impl IntoElement {
    div().size_full()
}
