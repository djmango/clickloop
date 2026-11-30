//! The window: one column, one status, and a panel for history and reference.
//!
//! Two screens live here: the run screen, and a side panel that shows either
//! the past sequences or a reference for the sequence language. Both are the
//! same view, so the progress bar and the button never disagree.

use crate::hotkey::{Bindings, Router, Signal, Slot};
use crate::state::{
    self, describe_actions as desc, format_duration, format_secs, parse_seconds, start, valid_key,
    Form, Phase, RunHandle,
};
use crate::store;
use crate::theme::*;
use gpui::prelude::*;
use gpui::Focusable as _;
use gpui::{
    div, px, Context, ElementId, Entity, IntoElement, MouseButton, Render, SharedString, Task,
    Window,
};
use gpui_elements::editable_text::{text_input, EditableTextState, StringStorage};
use std::time::Duration;

/// Which panel is open over the run screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    None,
    History,
    Reference,
}

/// The reference, as rows of (token, meaning). One source for the whole table.
const REFERENCE: &[(&str, &str)] = &[
    ("click", "left click where the pointer is"),
    ("right-click", "the other mouse button, for context menus"),
    ("a  f5  space", "any key name, from --list-keys"),
    ("cmd+s", "a key with modifiers held"),
    ("wait:0.5", "pause here for half a second, mid-sequence"),
    ("1*3", "repeat one action three times"),
    ("(a,b)*4", "repeat a group as a unit"),
    ("((a,b)*2,c)*3", "groups nest and multiply"),
    ("cmd/meta/super/win", "the same modifier on every OS"),
];

pub struct ClickloopWindow {
    form: Form,
    run: Option<RunHandle>,
    router: Router,
    bindings: Bindings,
    /// Set when the last attempt to start failed.
    error: Option<String>,
    panel: Panel,
    history: Vec<String>,
    /// Where the elapsed clock reads from between worker updates.
    since: Option<std::time::Instant>,
    _ticker: Option<Task<()>>,
    input: Option<Entity<EditableTextState>>,
    /// Which number is open for typing, if any: a stepper is a shortcut, and
    /// typing is the exact answer.
    editing: Option<Numeric>,
    /// The digits typed so far, kept as text so an empty box stays possible.
    edit_buffer: String,
    /// The entity behind whichever numeric box is open.
    numeric_input: Option<Entity<EditableTextState>>,
}

/// The numbers a run is built from. Each one is a knob in the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Numeric {
    /// Gap between cycles.
    Delay,
    /// Gap before the first cycle, so there is time to focus the target.
    StartDelay,
    /// How long the run lasts; zero means no limit.
    Duration,
}

impl Numeric {
    fn label(self) -> &'static str {
        match self {
            Numeric::Delay => "Between cycles",
            Numeric::StartDelay => "Start delay",
            Numeric::Duration => "Run for",
        }
    }

    fn step(self) -> f64 {
        match self {
            Numeric::Duration => 5.0,
            _ => 0.1,
        }
    }

    fn read(self, form: &Form) -> f64 {
        match self {
            Numeric::Delay => form.delay,
            Numeric::StartDelay => form.start_delay,
            Numeric::Duration => form.duration,
        }
    }

    fn write(self, form: &mut Form, value: f64) {
        match self {
            Numeric::Delay => form.delay = value,
            Numeric::StartDelay => form.start_delay = value,
            Numeric::Duration => form.duration = value,
        }
    }
}

impl ClickloopWindow {
    pub fn new(router: Router, _cx: &mut Context<Self>) -> Self {
        Self {
            form: Form::default(),
            run: None,
            bindings: store::load_bindings(),
            router,
            error: None,
            panel: Panel::None,
            history: store::load_history(),
            since: None,
            _ticker: None,
            input: None,
            editing: None,
            edit_buffer: String::new(),
            numeric_input: None,
        }
    }

    /// A knob's value, for the controls proof.
    pub fn numeric_for_test(&self, field: Numeric) -> f64 {
        field.read(&self.form)
    }

    /// Nudges a knob the way its `+` pad does.
    pub fn nudge_for_test(&mut self, field: Numeric, up: bool) {
        let step = field.step();
        let value = field.read(&self.form);
        let next = if up {
            value + step
        } else {
            (value - step).max(0.0)
        };
        field.write(&mut self.form, round_to_step(next, step));
    }

    /// Types a value into a knob and commits it, the way the box does.
    pub fn type_numeric_for_test(&mut self, field: Numeric, text: &str) {
        self.editing = Some(field);
        self.edit_buffer = text.to_string();
        self.commit_edit_for(field);
    }

    /// Inserts a snippet the way its chip does.
    pub fn snippet_for_test(&mut self, snippet: &str) {
        let mut text = self.form.actions.trim_end().to_string();
        let modifier = snippet.starts_with('*') || snippet.starts_with(')');
        if !text.is_empty() && !modifier && !text.ends_with(',') {
            text.push(',');
        }
        text.push_str(snippet);
        self.form.actions = text;
    }

    /// The sequence text the field currently holds. For the typing proof.
    pub fn actions_for_test(&self) -> String {
        self.form.actions.clone()
    }

    /// The entity behind the sequence field, once it has rendered.
    pub fn input_for_test(&self) -> Option<Entity<EditableTextState>> {
        self.input.clone()
    }

    /// A window pinned to a state, for screenshot rendering.
    pub fn previewed(
        form: Form,
        phase: Phase,
        cycles: u64,
        elapsed: Duration,
        target: Option<(u64, Duration)>,
        reason: Option<String>,
        error: Option<String>,
        bindings: Bindings,
        history: Vec<String>,
        panel: Panel,
    ) -> Self {
        let progress = state::Progress::default();
        progress.set_phase(phase);
        progress
            .cycles
            .store(cycles, std::sync::atomic::Ordering::SeqCst);
        progress.elapsed_millis.store(
            elapsed.as_millis() as u64,
            std::sync::atomic::Ordering::SeqCst,
        );
        if let Some((cycles, total)) = target {
            progress
                .target_cycles
                .store(cycles, std::sync::atomic::Ordering::SeqCst);
            progress.target_total_millis.store(
                total.as_millis() as u64,
                std::sync::atomic::Ordering::SeqCst,
            );
        }
        progress.set_reason(reason);
        let control = std::sync::Arc::new(crate::control::Control::new());
        let since = if matches!(phase, Phase::Running | Phase::Counting) {
            Some(std::time::Instant::now() - elapsed)
        } else {
            None
        };
        Self {
            form,
            run: Some(RunHandle {
                control,
                progress: std::sync::Arc::new(progress),
            }),
            router: Router::dormant(&bindings),
            bindings,
            error,
            panel,
            history,
            since,
            _ticker: None,
            input: None,
            editing: None,
            edit_buffer: String::new(),
            numeric_input: None,
        }
    }

    fn phase(&self) -> Phase {
        self.run
            .as_ref()
            .map(|run| run.progress.phase())
            .unwrap_or(Phase::Idle)
    }

    fn live(&self) -> bool {
        matches!(self.phase(), Phase::Running | Phase::Counting)
    }

    fn cycles(&self) -> u64 {
        self.run
            .as_ref()
            .map(|run| run.progress.cycles())
            .unwrap_or(0)
    }

    /// Elapsed time, taken from the clock while a run is live.
    fn elapsed(&self) -> Duration {
        match &self.since {
            Some(since) if self.live() => since.elapsed(),
            _ => self
                .run
                .as_ref()
                .map(|run| run.progress.elapsed())
                .unwrap_or_default(),
        }
    }

    fn prediction(&self) -> Option<state::Prediction> {
        self.form
            .preview()
            .ok()
            .map(|actions| state::Prediction::of(&self.form, &actions))
    }

    fn start_run(&mut self, cx: &mut Context<Self>) {
        if self.live() {
            return;
        }
        self.error = None;
        self.sync_form(cx);
        match start(&self.form) {
            Ok(handle) => {
                eprintln!("clickloop: run started: {}", self.form.actions);
                self.history = store::remember(&self.form.actions);
                self.since = Some(std::time::Instant::now());
                self.run = Some(handle);
                self.tick(cx);
            }
            Err(message) => {
                self.error = Some(message);
                cx.notify();
            }
        }
    }

    fn stop_run(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &self.run {
            run.stop();
            eprintln!(
                "clickloop: run stopped after {} cycles",
                run.progress.cycles()
            );
        }
        cx.notify();
    }

    fn sync_form(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = &self.input {
            self.form.actions = input.read(cx).as_str().to_string();
        }
    }

    fn set_sequence(&mut self, sequence: &str, cx: &mut Context<Self>) {
        if self.live() {
            return;
        }
        self.form.actions = sequence.to_string();
        self.error = None;
        if let Some(input) = &self.input {
            input.update(cx, |state, cx| state.emplace(sequence, cx));
        }
        cx.notify();
    }

    /// Handles the hotkey channel, which the OS feeds whether or not this
    /// window has focus.
    fn drain_hotkeys(&mut self, cx: &mut Context<Self>) {
        while let Some(signal) = self.router.poll() {
            match signal {
                Signal::Start => self.start_run(cx),
                Signal::Stop => self.stop_run(cx),
                Signal::Captured(slot, label) => {
                    match slot {
                        Slot::Start => self.bindings.start = label,
                        Slot::Stop => self.bindings.stop = label,
                    }
                    self.router.set_bindings(&self.bindings);
                    store::save_bindings(&self.bindings);
                    cx.notify();
                }
            }
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                match this.update(cx, |this, cx| {
                    // Hotkeys arrive on their own thread; this is where they land.
                    this.drain_hotkeys(cx);
                    if this.live() {
                        cx.notify();
                        true
                    } else {
                        this.since = None;
                        cx.notify();
                        false
                    }
                }) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        }));
    }
}

impl Render for ClickloopWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Pick up hotkeys even when idle, so F5 works from a cold start.
        self.drain_hotkeys(cx);

        // The editable box is created once and reused across frames.
        let input_id = ElementId::from("sequence-input");
        let initial = self.form.actions.clone();
        let state = EditableTextState::use_keyed_init(input_id, window, cx, move |_, _| {
            StringStorage::from(initial)
        });
        // Focus the field once, the first time it renders, so a person can type
        // straight away. Without this nothing holds focus, no input handler is
        // installed, and every keystroke is dropped.
        if self.input.is_none() {
            window.focus(&state.read(cx).focus_handle(cx), cx);
            self.input = Some(state.clone());
        }

        // The open number has its own field, created on demand and focused when
        // it appears, for the same reason as the sequence box.
        if let Some(field) = self.editing {
            let name = match field {
                Numeric::Delay => "numeric-delay",
                Numeric::StartDelay => "numeric-start",
                Numeric::Duration => "numeric-duration",
            };
            let seed = self.edit_buffer.clone();
            let numeric = EditableTextState::use_keyed_init(
                ElementId::from(name),
                window,
                cx,
                move |_, _| StringStorage::from(seed),
            );
            if self.numeric_input.as_ref() != Some(&numeric) {
                window.focus(&numeric.read(cx).focus_handle(cx), cx);
                self.numeric_input = Some(numeric.clone());
            }
            self.edit_buffer = numeric.read(cx).as_str().to_string();
        } else {
            self.numeric_input = None;
        }
        self.form.actions = state.read(cx).as_str().to_string();

        let theme = Theme::dark();
        let html = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .px(px(22.0))
                    .pt(px(18.0))
                    .pb(px(18.0))
                    .gap(px(13.0))
                    .child(header(&theme))
                    .child(self.hotkey_row(&theme, cx))
                    .child(sequence_card(&theme, &state, &self.form, &self.error, cx))
                    .child(self.progress_band(&theme))
                    .child(self.recent_row(&theme, cx))
                    .child(div().flex_1())
                    .child(self.footer(&theme, cx)),
            );

        if self.panel == Panel::None {
            html.into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .size_full()
                .bg(theme.bg)
                .text_color(theme.text)
                .font_family(".SystemUIFont")
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .px(px(22.0))
                        .pt(px(18.0))
                        .pb(px(18.0))
                        .gap(px(13.0))
                        .child(self.panel_header(&theme, cx))
                        .child(self.hotkey_row(&theme, cx))
                        .child(self.panel_body(&theme, cx))
                        .child(div().flex_1()),
                )
                .into_any_element()
        }
    }
}

fn header(theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child("clickloop"),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_faint)
                .child("keys and clicks, repeated"),
        )
}

/// A `-`/`+` pad inside a numeric control.
fn stepper_button(
    theme: &Theme,
    glyph: &'static str,
    cx: &mut Context<ClickloopWindow>,
    on_click: impl Fn(&mut ClickloopWindow, &mut Context<ClickloopWindow>) + 'static,
) -> impl IntoElement {
    let theme_hover = theme.surface_hover;
    let text = theme.text_dim;
    div()
        .w(px(28.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(14.0))
        .text_color(text)
        .hover_style(move |style| style.bg(theme_hover))
        .child(glyph)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| on_click(this, cx)),
        )
}

/// Rounds to the nearest step so repeated nudges cannot drift into 0.30000004.
fn round_to_step(value: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return value;
    }
    (value / step).round() * step
}

/// A value without trailing zeros: 2 -> "2", 0.5 -> "0.5".
fn trim_zeros(value: f64) -> String {
    if (value - value.round()).abs() < f64::EPSILON {
        format!("{}", value.round() as i64)
    } else {
        let mut text = format!("{value:.2}");
        while text.ends_with('0') {
            text.pop();
        }
        text
    }
}

fn section_label(theme: &Theme, text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(9.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme.text_faint)
        .child(text)
}

impl ClickloopWindow {
    /// The two hotkeys, each one clickable to rebind. This is also the only
    /// place the start/stop keys are stated.
    fn hotkey_row(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let capturing = self.router.is_capturing();
        // Two different "live": whether a run is going, and whether the OS
        // listener is up. Keep the names apart.
        let running = self.live();
        let listening = self.router.is_live();
        // Only a real absence is worth saying. On macOS the OS can grant a tap
        // that still delivers nothing without Accessibility, so the honest
        // message is about the listener, not about a keypress.
        let hint = match capturing {
            Some(Slot::Start) => "Press any key for start",
            Some(Slot::Stop) => "Press any key for stop",
            None if !listening => "Hotkeys unavailable",
            None => "",
        };

        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(hotkey_chip(
                        theme,
                        "start",
                        &self.bindings.start,
                        capturing == Some(Slot::Start),
                        running,
                        cx,
                        Slot::Start,
                    ))
                    .child(hotkey_chip(
                        theme,
                        "stop",
                        &self.bindings.stop,
                        capturing == Some(Slot::Stop),
                        false,
                        cx,
                        Slot::Stop,
                    )),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.text_faint)
                    .child(SharedString::from(hint.to_string())),
            )
    }

    fn progress_band(&self, theme: &Theme) -> impl IntoElement {
        let prediction = self.prediction();
        let phase = self.phase();
        let live = self.live();

        // Where the bar sits, and what it says. One statement per fact: the
        // bar carries progress, the caption carries time.
        let fraction: f32 = if live {
            self.run
                .as_ref()
                .and_then(|run| run.progress.fraction())
                .unwrap_or(0.0)
        } else if phase == Phase::Stopped {
            1.0
        } else {
            0.0
        };

        // The caption and the bar read the same denominator: the target the run
        // froze when it started. A fresh prediction from the form can disagree
        // with it, which is how "148 of 103" happened.
        let caption = if live {
            let done = self.cycles();
            let frozen = self
                .run
                .as_ref()
                .map(|run| {
                    run.progress
                        .target_cycles
                        .load(std::sync::atomic::Ordering::SeqCst)
                })
                .unwrap_or(0);
            let left = self
                .run
                .as_ref()
                .and_then(|run| run.progress.remaining())
                .map(format_duration);
            match (frozen, left) {
                (n, Some(left)) if n > 0 => format!("{done} of {n} cycles · {left} left"),
                (n, None) if n > 0 => {
                    format!("{done} of {n} · {}", format_duration(self.elapsed()))
                }
                _ => format!("{done} cycles · {}", format_duration(self.elapsed())),
            }
        } else if phase == Phase::Stopped {
            let reason = self
                .run
                .as_ref()
                .and_then(|run| run.progress.reason())
                .unwrap_or_else(|| "stopped".to_string());
            format!(
                "{reason} · {} cycles · {}",
                self.cycles(),
                format_duration(self.elapsed())
            )
        } else {
            match &prediction {
                Some(p) if p.total.is_some() => format!(
                    "{} cycles in {}",
                    p.cycles.unwrap_or(0),
                    format_duration(p.total.unwrap_or_default())
                ),
                Some(p) => format!("about {} per cycle", format_duration(p.cycle)),
                None => "Check the sequence".to_string(),
            }
        };

        let ok = self.error.is_none() && prediction.is_some();

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(progress_bar(theme, fraction, live, ok))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(if self.error.is_some() {
                        theme.danger
                    } else {
                        theme.text_faint
                    })
                    .child(SharedString::from(caption)),
            )
    }

    /// The last few sequences, one tap to restore. Empty until something has
    /// been run, so the first open stays quiet.
    fn recent_row(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let live = self.live();
        let mut row = div().flex().flex_col().gap(px(5.0));
        if self.history.is_empty() || live {
            return row;
        }
        row = row.child(section_label(theme, "RECENT"));
        let mut chips = div().flex().flex_wrap().gap(px(6.0));
        for (index, item) in self.history.iter().take(3).enumerate() {
            let sequence = item.clone();
            let selected = *item == self.form.actions;
            chips = chips.child(
                div()
                    .id(SharedString::from(format!("recent-{index}")))
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded(px(RADIUS_CHIP))
                    .bg(if selected {
                        theme.accent_soft
                    } else {
                        theme.surface
                    })
                    .border_1()
                    .border_color(if selected { theme.accent } else { theme.line })
                    .text_size(px(11.5))
                    .font_family("Menlo")
                    .text_color(if selected {
                        theme.accent
                    } else {
                        theme.text_dim
                    })
                    .cursor_pointer()
                    .hover_style(move |style| style.bg(theme.surface_hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| this.set_sequence(&sequence, cx)),
                    )
                    .child(SharedString::from(truncate(item, 22))),
            );
        }
        row.child(chips)
    }

    fn footer(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let live = self.live();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                // The knobs, as knobs. Each one is a stepper you can also type
                // into, so delaying the whole run is one click away instead of
                // something to look up in the syntax.
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.0))
                    .child(div().flex_1().child(self.numeric_control(
                        theme,
                        cx,
                        Numeric::StartDelay,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .child(self.numeric_control(theme, cx, Numeric::Duration)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(self.numeric_control(theme, cx, Numeric::Delay)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme.text_faint)
                            .child(SharedString::from(self.per_cycle_note())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(panel_link(theme, "History", cx, Panel::History, self.panel))
                            .child(panel_link(
                                theme,
                                "Syntax",
                                cx,
                                Panel::Reference,
                                self.panel,
                            )),
                    ),
            )
            .child(
                div()
                    .id("run-button")
                    .w_full()
                    .h(px(42.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS_CARD))
                    // One live action. During a run that is Stop, so it takes
                    // the accent; Run is the accent when nothing is running.
                    .bg(theme.accent)
                    .border_1()
                    .border_color(theme.accent)
                    .text_color(theme.on_accent)
                    .text_size(px(14.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover_style(move |style| style.bg(theme.accent_hover))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            if live {
                                this.stop_run(cx);
                            } else {
                                this.start_run(cx);
                            }
                            cx.notify();
                        }),
                    )
                    .child(if live { "Stop" } else { "Run" }),
            )
    }

    /// Says what the delay means for the whole sequence, so nobody has to work
    /// out whether it applies per action or per cycle.
    fn per_cycle_note(&self) -> String {
        // One line, and it answers the two questions the numbers raise: when
        // each one applies, and what a zero means.
        let when = if self.form.start_delay <= 0.0 {
            "Runs at once.".to_string()
        } else {
            format!(
                "Waits {} before the first cycle.",
                format_secs(self.form.start_delay)
            )
        };
        let gap = if self.form.delay <= 0.0 {
            "Then 0s between cycles, so it repeats back to back.".to_string()
        } else {
            format!(
                "Then {} between cycles, which is where a pause goes.",
                format_secs(self.form.delay)
            )
        };
        format!("{when} {gap}")
    }

    /// One number as a real control: `-`, the value (click to type it), `+`.
    /// A stepper covers the common nudge; typing covers the exact answer.
    fn numeric_control(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        field: Numeric,
    ) -> impl IntoElement {
        let value = field.read(&self.form);
        let text = if field == Numeric::Duration && value <= 0.0 {
            "no limit".to_string()
        } else {
            format_secs(value)
        };
        let display = if self.editing == Some(field) {
            if self.edit_buffer.is_empty() {
                "\u{200b}".to_string()
            } else {
                self.edit_buffer.clone()
            }
        } else {
            text
        };
        let open = self.editing == Some(field);
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.text_dim)
                            .child(field.label()),
                    )
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(theme.text_faint)
                            .child(format!("{} steps", format_secs(field.step()))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_CARD))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(if open { theme.accent } else { theme.line })
                    .child(stepper_button(theme, "\u{2212}", cx, move |this, cx| {
                        let next = (field.read(&this.form) - field.step()).max(0.0);
                        field.write(&mut this.form, round_to_step(next, field.step()));
                        this.editing = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |this, _event, _window, cx| {
                                    // Opening the box seeds it with the current
                                    // value, so a nudge is a starting point and
                                    // a typed number is the exact answer.
                                    this.editing = Some(field);
                                    this.edit_buffer = if field.read(&this.form) <= 0.0 {
                                        String::new()
                                    } else {
                                        trim_zeros(field.read(&this.form))
                                    };
                                    this.commit_edit_for(field);
                                    cx.notify();
                                }),
                            )
                            .child(if open {
                                // While open the number is a text field, so the
                                // caret, selection and backspace all work the
                                // way they do in the sequence box.
                                self.numeric_field(theme, cx, field).into_any_element()
                            } else {
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.text_dim)
                                    .child(SharedString::from(display))
                                    .into_any_element()
                            }),
                    )
                    .child(stepper_button(theme, "+", cx, move |this, cx| {
                        let next = field.read(&this.form) + field.step();
                        field.write(&mut this.form, round_to_step(next, field.step()));
                        this.editing = None;
                        cx.notify();
                    })),
            )
    }

    /// The typed number, as a real text field so editing behaves normally.
    fn numeric_field(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        field: Numeric,
    ) -> gpui::AnyElement {
        let name = match field {
            Numeric::Delay => "numeric-delay",
            Numeric::StartDelay => "numeric-start",
            Numeric::Duration => "numeric-duration",
        };
        let id = ElementId::from(name);
        let Some(state) = self.numeric_input.clone() else {
            return div().into_any_element();
        };
        div()
            .px(px(6.0))
            .child(
                text_input(id)
                    .state(state.downgrade())
                    .caret_blink_interval_500ms()
                    .placeholder_color(theme.text_faint)
                    .text_color(theme.text)
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .w_full(),
            )
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, _window, cx| {
                    // Enter or Escape commits; the buffer is read from the field.
                    let key = event.keystroke.key.as_str();
                    if key == "enter" || key == "escape" {
                        this.commit_edit_for(field);
                        cx.notify();
                    }
                }),
            )
            .into_any_element()
    }

    /// Appends a snippet to the sequence, with a comma when one is needed, and
    /// leaves the caret at the end.
    fn insert_snippet(&mut self, snippet: &str, cx: &mut Context<Self>) {
        let mut text = self.form.actions.trim_end().to_string();
        // A repeat count and a chord modify what is already there; everything
        // else is another action, so it needs separating.
        let modifier = snippet.starts_with('*') || snippet.starts_with(')');
        if !text.is_empty() && !modifier && !text.ends_with(',') {
            text.push(',');
        }
        text.push_str(snippet);
        self.form.actions = text;
        // The field owns the text, so write it back through the entity.
        if let Some(input) = &self.input {
            input.update(cx, |state, cx| {
                state.emplace(&self.form.actions.clone(), cx)
            });
            cx.notify();
        }
    }

    /// Turns the typed digits into the value. An empty box or nonsense leaves
    /// the number alone rather than silently zeroing it.
    fn commit_edit_for(&mut self, field: Numeric) {
        let trimmed = self.edit_buffer.trim().to_string();
        if let Ok(value) = trimmed.parse::<f64>() {
            if value.is_finite() && value >= 0.0 {
                field.write(&mut self.form, round_to_step(value, 0.05));
            }
        }
        self.editing = None;
        self.edit_buffer.clear();
    }

    fn panel_header(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.panel {
            Panel::History => "Past sequences",
            _ => "Sequence syntax",
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .id("panel-close")
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded(px(RADIUS_CHIP))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.line)
                    .text_size(px(11.5))
                    .text_color(theme.text_dim)
                    .cursor_pointer()
                    .hover_style(move |style| style.bg(theme.surface_hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.panel = Panel::None;
                            cx.notify();
                        }),
                    )
                    .child("Back"),
            )
    }

    fn panel_body(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        match self.panel {
            Panel::History => {
                let mut list = div().flex().flex_col().gap(px(4.0));
                if self.history.is_empty() {
                    list = list.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_faint)
                            .child("Nothing yet. Run a sequence and it lands here."),
                    );
                }
                for (index, item) in self.history.iter().take(9).enumerate() {
                    let sequence = item.clone();
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("history-{index}")))
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(RADIUS_CHIP))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(if *item == self.form.actions {
                                theme.accent
                            } else {
                                theme.line
                            })
                            .text_size(px(12.5))
                            .font_family("Menlo")
                            .text_color(theme.text_dim)
                            .cursor_pointer()
                            .hover_style(move |style| style.bg(theme.surface_hover))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_sequence(&sequence, cx);
                                    this.panel = Panel::None;
                                }),
                            )
                            .child(SharedString::from(item.clone())),
                    );
                }
                list.into_any_element()
            }
            _ => {
                let mut rows = div().flex().flex_col().gap(px(5.0));
                for (token, meaning) in REFERENCE {
                    rows = rows.child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(132.0))
                                    .flex_shrink_0()
                                    .text_size(px(11.5))
                                    .font_family("Menlo")
                                    .text_color(theme.accent)
                                    .child(*token),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_dim)
                                    .child(*meaning),
                            ),
                    );
                }
                rows.into_any_element()
            }
        }
    }
}

/// The editable sequence, and one line saying what it does or what is wrong.
/// The snippets worth one click. This is the syntax, where it is needed.
const SNIPPETS: &[(&str, &str)] = &[
    ("wait:0.5", "pause"),
    ("click", "left"),
    ("right-click", "right"),
    ("*3", "repeat"),
    ("cmd+s", "chord"),
];

fn sequence_card(
    theme: &Theme,
    state: &Entity<EditableTextState>,
    form: &Form,
    error: &Option<String>,
    cx: &mut Context<ClickloopWindow>,
) -> impl IntoElement {
    // An error is stated once, in the progress caption, so it is not repeated
    // here; this line only describes a sequence that parsed.
    let description = match form.preview() {
        Ok(actions) => desc(&actions),
        Err(problem) if error.is_none() => problem,
        Err(_) => String::new(),
    };
    let valid = error.is_none() && form.preview().is_ok();
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .px(px(11.0))
                .py(px(9.0))
                .rounded(px(RADIUS_CARD))
                .bg(theme.surface)
                .border_1()
                .border_color(theme.line)
                .child(
                    text_input(ElementId::from("sequence-input"))
                        .state(state.downgrade())
                        .caret_blink_interval_500ms()
                        .placeholder_color(theme.text_faint)
                        .text_color(theme.text)
                        .text_size(px(14.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .w_full(),
                ),
        )
        .child(
            div()
                .px(px(11.0))
                .text_size(px(11.0))
                .text_color(if valid {
                    theme.text_faint
                } else {
                    theme.danger
                })
                .child(SharedString::from(description)),
        )
        .child(
            // Clicking adds the snippet to the sequence, so the way to add a
            // wait is a button rather than something to remember.
            div()
                .flex()
                .flex_row()
                .gap(px(5.0))
                .children(SNIPPETS.iter().map(|(token, what)| {
                    let token = *token;
                    let label = format!("{token}  {what}");
                    div()
                        .id(SharedString::from(format!("snippet-{token}")))
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.line)
                        .text_size(px(10.0))
                        .text_color(theme.text_dim)
                        .whitespace_nowrap()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .hover_style(move |style| {
                            style.text_color(theme.text).border_color(theme.line_strong)
                        })
                        .child(SharedString::from(label))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, _event, _window, cx| {
                                this.insert_snippet(token, cx);
                            }),
                        )
                })),
        )
}

/// Shortens a sequence for a chip, keeping it recognisable.
fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{kept}…")
}

fn hotkey_chip(
    theme: &Theme,
    label: &'static str,
    value: &str,
    capturing: bool,
    dimmed: bool,
    cx: &mut Context<ClickloopWindow>,
    slot: Slot,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("hotkey-{label}")))
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .opacity(if dimmed { 0.45 } else { 1.0 })
        .child(
            div()
                .text_size(px(9.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.text_faint)
                .child(label.to_uppercase()),
        )
        .child(
            div()
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(RADIUS_KEYCAP))
                .bg(if capturing {
                    theme.accent_soft
                } else {
                    theme.surface
                })
                .border_1()
                .border_color(if capturing {
                    theme.accent
                } else {
                    theme.line_strong
                })
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(if capturing {
                    theme.accent
                } else {
                    theme.text_dim
                })
                .child(SharedString::from(if capturing {
                    "press".to_string()
                } else {
                    value.to_string()
                })),
        )
        .hover_style(move |style| style.opacity(0.85))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.router.capture(slot);
                cx.notify();
            }),
        )
}

fn panel_link(
    theme: &Theme,
    label: &'static str,
    cx: &mut Context<ClickloopWindow>,
    target: Panel,
    current: Panel,
) -> impl IntoElement {
    let active = current == target;
    div()
        .id(SharedString::from(format!("link-{label}")))
        .text_size(px(11.5))
        .text_color(if active {
            theme.accent
        } else {
            theme.text_faint
        })
        .cursor_pointer()
        .hover_style(move |style| style.text_color(theme.accent))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.panel = if active { Panel::None } else { target };
                cx.notify();
            }),
        )
        .child(label)
}

/// A thin progress bar: the accent fills from the left.
fn progress_bar(theme: &Theme, fraction: f32, live: bool, ok: bool) -> impl IntoElement {
    let fraction = fraction.clamp(0.0, 1.0);
    let fill = if !ok { 0.0 } else { fraction };
    let color = if !ok {
        theme.danger
    } else if live {
        theme.accent
    } else if fraction >= 1.0 {
        theme.accent
    } else {
        theme.accent
    };
    div()
        .w_full()
        .h(px(5.0))
        .rounded_full()
        .bg(theme.track)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(fill))
                .rounded_full()
                .bg(color),
        )
}

/// Parses a duration the user typed; kept here so the check and the value
/// agree.
#[allow(dead_code)]
fn seconds_or_zero(text: &str) -> f64 {
    parse_seconds(text).unwrap_or(0.0)
}

#[allow(dead_code)]
fn sequence_is_valid(form: &Form) -> bool {
    form.preview().is_ok() && valid_key(&"f5")
}
