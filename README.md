# clickloop

Repeat a sequence of key presses and mouse clicks. One binary, one command, on
macOS, Windows and Linux.

A Rust port of a macOS `auto-click.swift` script. The sequence language and the
safety behaviour are the original's; the platform layer is a single crate
([`rdev`](https://github.com/djmango/rdev)) that maps one key name onto each
system's own key code. The window is built with
[GPUI Community Edition](https://github.com/gpui-ce/gpui-ce).

![The clickloop window](docs/window.png)

Two faces, one binary.

```console
$ clickloop                          # opens the window
$ clickloop --duration 5 --actions "1,1,click"   # a command line run
```

Start it with no arguments and you get the window. Pass any option and you get a
command line run. There is nothing else to install or find; both faces are the
same executable.

```console
$ clickloop --duration 5
Sequence: press 1 x2, left-click. Runs for 5.0 seconds. Stop key: escape.
Starting in 3.0 seconds. Focus the target window.
...
Stopped: time limit reached. Cycles: 1284. Elapsed: 5.01 seconds.
```

A window runs a sequence only when you press start in it; a command line run
starts only when you pass an option. Nothing is sent until then.

## Install

```console
$ cargo install --path .
```

Or build a release binary:

```console
$ cargo build --release      # target/release/clickloop
```

## Use

```
clickloop [options]

Safety options:
  --duration SECONDS   Stop after this time. Default: 5, or unlimited with --hotkey.
                       Use 0 for no time limit.
  --stop-key KEY       Key that stops the script. Default: escape. Use "none" to disable.
  --count N            Stop after N cycles. Default: unlimited.
  --start-delay SEC    Seconds before the first cycle. Default: 3.
  --confirm-keys LIST  Keys that need a yes before the run starts, for keys that are
                       risky to press by accident. Default: "8,9,0".

Sequence options:
  --actions LIST       Comma separated sequence. Default: "1,1,click".
  --delay SECONDS      Seconds between cycles. Default: 0.
  --hotkey KEY         Run the sequence once per key press instead of repeating.
  --list-keys          Print every key name and stop.
  --diagnose           Say whether the stop key can be heard here, then stop.

Other:
  --dry-run            Print the actions, send no input.
  -h, --help           Print this text.
```

### The sequence language

An action is a key name, `click`, `right-click`, or `wait:0.5`. Actions are
comma separated.

```
clickloop --actions "space*3,click"          # repeat one item
clickloop --actions "(1,1,click)*5"          # repeat a group as a unit
clickloop --actions "((a,b)*2,space)*4"      # groups nest and multiply
clickloop --actions "cmd+s"                   # a chord
clickloop --actions "wait:0.5,space,wait:0.5"
```

A group multiplies as a unit, so `(1,1,click)*3` is those three actions three
times, and `((a,b)*2)*3` is `a,b` twelve times. The largest expansion is
1,000,000 actions, so a runaway nest cannot exhaust memory.

Modifier spellings are the same on every OS: `cmd`, `meta`, `super` and `win`
all mean the Command key on macOS and the Windows/Super key elsewhere, so one
sequence runs unchanged everywhere.

### Stopping

A run stops on whichever comes first: the time limit, the cycle count, the stop
key, Control-C, or Enter in the terminal. The stop key is listened for
globally, so it works while another window has focus, and it passes through to
that window rather than being swallowed.

`--hotkey` changes the mode: instead of repeating, the sequence runs once per
key press, and the key also reaches the focused app.

## Platform notes

**macOS** needs **Accessibility** for the app that runs it (the terminal, or
the binary itself), under System Settings > Privacy & Security >
Accessibility. That one grant both sends input and lets a passive event tap
hear the stop key, so Escape works with another app focused. **Input
Monitoring** is only needed if the tap is still refused after Accessibility is
granted; `clickloop --diagnose` prints which of the two the OS reports, plus
the setting to open. macOS never prompts for a tap that was refused, so the
diagnosis is the only signal you get.

**Windows** needs no permission. Input is sent with `SendInput`; the stop key
uses a low-level keyboard hook.

**Linux** uses X11 only: XTest to send and XRecord to hear the stop key. Wayland
is not supported, because neither has a portable Wayland equivalent. X11 is what
`rdev` targets on this platform.

## The window

Run `clickloop` with no arguments. The window is part of the same binary.

- **F5 starts, F6 stops**, globally: the keys work whether or not the window has
  focus, because one passive listener runs for the life of the app. Click either
  key in the window to rebind it; the binding is saved and survives a restart.
- **A progress bar with a prediction.** The bar fills as cycles complete, and the
  caption says how many of the expected cycles are done and how long is left.
  Before a run it says what the whole run will do, not just the sequence.
- **The timing knobs are knobs.** Three steppers under the input: start delay,
  how long to run, and the gap between cycles. Each one has `-` and `+` for a
  nudge and takes a typed number when you want an exact value, so delaying a run
  never means editing the sequence.
- **The syntax is at the input.** Chips under the field insert `wait:0.5`, a
  click, `*3` and `cmd+s` where the sequence is, and the caption underneath
  translates whatever is in the box into plain words.
- **One status, stated once.** The bar and its caption carry the state; there is
  no second place saying "ready".
- **History.** The last three sequences sit under the bar, one click to restore,
  and the full list is behind *History*. It is kept on disk.
- **Syntax reference.** The *Syntax* link opens a table of the sequence language,
  drawn from the same source the parser uses.

![Running](docs/window-running.png)
![History](docs/window-history.png)
![Syntax reference](docs/window-reference.png)

It is built with [GPUI Community Edition](https://github.com/gpui-ce/gpui-ce),
vendored under `gpui-ce/` so the build needs no network beyond crates.io.

It is on by default, so a plain build has both faces. A headless machine can
build the command line alone:

```console
$ cargo build --release --no-default-features   # no GUI stack, CLI only
```

On Linux the window needs the `x11` feature, which `Cargo.toml` enables, and the
usual X11 development packages.

To re-render the screenshots from the real view code:

```console
$ cargo run --example screenshot --features visual-test -- out.png idle
```

Pass `running`, `stopped`, `error`, `history` or `reference` for the other
states.

## What changed from the Swift original

The sequence grammar, the defaults, the safety options and the diagnostic
messages are unchanged, and a 51-case differential test compares the two
programs' output case by case.

The port adds:

- One key table for all three systems, so `cmd+s` or `super+s` works everywhere.
- More key names: `f21` to `f24`, `insert`, `printscreen`, `numlock`, the media
  keys, `kp_*` short forms for keypad keys, and `shiftleft`/`ctrlright` style
  spellings next to the original `leftshift`/`rightctrl`.
- `middle-click` is accepted as an alias for a left click, because the sequence
  language had no middle button.
- Chords are built from explicit modifier key presses rather than a flags field,
  which is what Windows and Linux need and what macOS needs when the event tap
  has not seen the modifier yet.
- A settle time of a few milliseconds after each posted event, so a press that
  follows its own release is not dropped by the OS.

Key events the tool sends itself are excluded from the stop key and hotkey
match, so a sequence that types `escape` does not stop itself. On macOS and
Windows this uses the synthetic-event flag; on Linux, which has no such flag,
recently sent keys are discounted by time.

## Development

```console
$ cargo test                     # unit tests: parser, keys, control, args
$ python3 tests/differential.py  # compare against the Swift original
$ ./tests/ci-local.sh            # every CI step, on this machine
```

`tests/differential.py` runs both programs in dry-run mode over
`tests/cases.txt` and compares the banner, error text and dry-run line. It needs
the Swift script; point it at a copy with `--swift PATH`.

```console
$ python3 tests/differential.py --swift ~/Downloads/auto-click.swift
differential: 51 agreed, 0 differed of 51
```

## Licence

MIT.

## What was verified

Every claim below was produced by running the binary, not by inspection.

| Platform | Built | Ran | Input delivered |
| --- | --- | --- | --- |
| macOS (arm64) | `cargo build --release` | yes, banner and dry run | blocked on this machine: no Accessibility grant for any process the tool starts from here |
| Linux (x86-64) | yes, ELF | yes | yes: three key presses arrived in `xev`, and a `ctrl+shift+s` chord arrived with the modifier state going `0x0`, `0x4`, `0x5` on the key press and unwinding in reverse |
| Linux clicks | yes | yes | yes: left and right button press and release both arrived |
| Windows (x86-64) | yes, PE32+ importing `USER32` and `HID.DLL` | yes, under Wine | yes: a real run sent keys through `SendInput` and exited clean, with parsing, chords, the key table and error text all matching |

`tests/` holds the scripts that produced this: `linux-send-proof.sh`,
`linux-chord-click-proof.sh`, `windows-wine-proof.sh` and `differential.py`.
