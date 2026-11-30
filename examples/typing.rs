//! Proves the sequence field accepts typing and backspace, headlessly.
//!
//! It drives the real `ClickloopWindow` from the library, so a broken focus path
//! or a missing key binding fails here instead of in someone's hands.
//!
//!     cargo run --example typing --features visual-test

#[cfg(not(target_os = "macos"))]
use gpui::HeadlessAppContext as VisualContext;
#[cfg(target_os = "macos")]
use gpui::VisualTestAppContext as VisualContext;

use clickloop::hotkey::{Bindings, Router};
use clickloop::view::ClickloopWindow;
use gpui::prelude::*;
use gpui::{div, px, size, AppContext as _, IntoElement, Keystroke, Render, Window};

/// Wraps the view so it is the window's root and can be rendered.
struct Host {
    view: gpui::Entity<ClickloopWindow>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.view.clone())
    }
}

fn press(cx: &mut VisualContext, window: gpui::AnyWindowHandle, key: &str, ch: Option<&str>) {
    // dispatch_keystroke is the same path the platform takes for a real key:
    // bindings first, then text insertion. dispatch_event alone would skip the
    // insert and a passing test would prove nothing.
    let keystroke = Keystroke {
        modifiers: Default::default(),
        key: key.into(),
        key_char: ch.map(|c| c.to_string()),
    };
    cx.update_window(window, |_, window, cx| {
        window.dispatch_keystroke(keystroke, cx);
    });
    cx.run_until_parked();
}

fn main() {
    #[cfg(target_os = "macos")]
    let mut cx = VisualContext::new(gpui_platform::current_platform(false));

    #[cfg(not(target_os = "macos"))]
    let mut cx = {
        let platform = gpui_platform::current_platform(true);
        let text_system = platform.text_system();
        VisualContext::with_platform(text_system, std::sync::Arc::new(()), || {
            Some(Box::new(gpui_wgpu::WgpuHeadlessRenderer::new().ok()?)
                as Box<dyn gpui::PlatformHeadlessRenderer>)
        })
    };

    // The same binding install the app runs, so this proof cannot drift from it.
    cx.update(|cx| clickloop::window::install_bindings(cx));

    // Keep a handle on the view so its state can be read between key presses.
    let mut view: Option<gpui::Entity<ClickloopWindow>> = None;
    let handle = cx
        .open_offscreen_window(size(px(440.0), px(392.0)), |_, cx| {
            let router = Router::dormant(&Bindings::default());
            let entity = cx.new(|c| ClickloopWindow::new(router, c));
            view = Some(entity.clone());
            cx.new(|_| Host { view: entity })
        })
        .expect("failed to open the window");
    let window: gpui::AnyWindowHandle = handle.into();
    cx.run_until_parked();

    let view = view.expect("view was created");

    println!(
        "initial:            {:?}",
        cx.update(|app| view.read(app).actions_for_test())
    );

    // Is the field focused at all, and did the element install a handler?
    cx.update_window(window, |_, window, cx| {
        if let Some(input) = view.read(cx).input_for_test() {
            use gpui::Focusable as _;
            let fh = input.read(cx).focus_handle(cx);
            let focused = fh.is_focused(window);
            println!("field focused: {focused}");
        } else {
            println!("no input entity");
        }
    });

    for (key, ch) in [("a", "a"), ("b", "b"), ("c", "c")] {
        press(&mut cx, window, key, Some(ch));
    }
    let typed = cx.update(|app| {
        let form = view.read(app).actions_for_test();
        let storage = view
            .read(app)
            .input_for_test()
            .map(|e| e.read(app).as_str().to_string());
        println!("storage reads: {storage:?}");
        form
    });
    println!("after typing a,b,c: {typed:?}");

    press(&mut cx, window, "backspace", None);
    let one = cx.update(|app| view.read(app).actions_for_test());
    println!("after backspace:    {one:?}");

    press(&mut cx, window, "backspace", None);
    let two = cx.update(|app| view.read(app).actions_for_test());
    println!("after backspace:    {two:?}");

    let typed_landed = typed.chars().count() > 0;
    let backspace_landed = two.chars().count() < one.chars().count();
    println!("TYPING LANDED:    {typed_landed}");
    println!("BACKSPACE LANDED: {backspace_landed}");
    if !typed_landed || !backspace_landed {
        std::process::exit(1);
    }
}
