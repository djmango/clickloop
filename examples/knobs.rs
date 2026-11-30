//! Proves the timing knobs and syntax chips do what they look like they do.
//!
//!     cargo run --example knobs --features visual-test

use clickloop::state::Form;
use clickloop::view::{ClickloopWindow, Numeric};

fn main() {
    let mut window = ClickloopWindow::previewed(
        Form::default(),
        clickloop::state::Phase::Idle,
        0,
        std::time::Duration::ZERO,
        None,
        None,
        None,
        clickloop::hotkey::Bindings::default(),
        Vec::new(),
        clickloop::view::Panel::None,
    );

    let mut failures = Vec::new();

    // The whole-sequence delay: one press of + must move it by its step.
    let before = window.numeric_for_test(Numeric::Delay);
    window.nudge_for_test(Numeric::Delay, true);
    let after = window.numeric_for_test(Numeric::Delay);
    println!("delay +  : {before} -> {after}");
    if (after - (before + 0.1)).abs() > 1e-9 {
        failures.push("delay + did not add one step");
    }

    // Typing an exact number must replace it, not add to it.
    window.type_numeric_for_test(Numeric::Delay, "2.5");
    let typed = window.numeric_for_test(Numeric::Delay);
    println!("delay type 2.5: -> {typed}");
    if (typed - 2.5).abs() > 1e-9 {
        failures.push("typing 2.5 did not set the delay to 2.5");
    }

    // Whole seconds on the duration.
    window.nudge_for_test(Numeric::Duration, true);
    let dur = window.numeric_for_test(Numeric::Duration);
    println!("duration +: 5 -> {dur}");
    if (dur - 10.0).abs() > 1e-9 {
        failures.push("duration + did not add 5s");
    }

    // It cannot go negative.
    for _ in 0..40 {
        window.nudge_for_test(Numeric::Delay, false);
    }
    let floor = window.numeric_for_test(Numeric::Delay);
    println!("delay after 40 downs: {floor}");
    if floor < 0.0 {
        failures.push("delay went negative");
    }

    // A snippet appends with a separator, so the sequence still parses.
    window.snippet_for_test("wait:0.5");
    let text = window.actions_for_test();
    println!("after wait chip: {text:?}");
    if !text.contains("wait:0.5") {
        failures.push("the wait chip did not insert wait:0.5");
    }
    if !text.starts_with("1,1,click,wait:0.5") {
        failures.push("the snippet was not comma separated");
    }

    if failures.is_empty() {
        println!("KNOBS OK");
    } else {
        for f in &failures {
            println!("FAIL: {f}");
        }
        std::process::exit(1);
    }
}
