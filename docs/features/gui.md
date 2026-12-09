# The graphical client

`crates/vyne-gui`, the plan's [M25](../../PLAN.md#m25--basic-graphical-client): a basic
GPUI client, built ahead of the [full one](../../PLAN.md#m24--graphical-client) so that the
work done so far can be checked on a screen. For users, see [the window](../site/gui.md).

It decides nothing about editing. It draws the [view](protocol.md#views) it is sent with
the [style](style.md) it is sent, and reports what happens in the window.

## Parts

What a client does is in [`vyne-client`](client.md), which builds and is tested on every
platform: the connection, what is sent, the delay of key hints, and what to draw, in
columns and rows. This crate is the GPUI renderer on it. All GPUI types are in `app.rs` and
`app/` ([decision 0002](../decisions/0002-gpui.md)).

| File | Holds |
|---|---|
| `cli.rs`, `args.rs` | `vyne` with no subcommand: the command line, and handing the window to a running window process |
| `app.rs` | The window, its keyboard, wheel, clipboard, input method, fonts and timer |
| `app/panels.rs` | The renderer: the title bar, status line, prompt, menu, key hints and message area |
| `app/text.rs` | The text area |
| `app/capture.rs` | Drawing to a PNG |

## Processes

There is one program, `vyne` (`crates/vyne-cli`), and the window is part of it, behind the
`gui` cargo feature, which is on by default. `vyne-gui` and `vyne-tui` are libraries that
`vyne` calls: no subcommand runs `vyne_gui::cli`, and `vyne tui` runs `vyne_tui::cli`.
`vyne server`, `attach`, `stop` and `api` never reach GPUI, and a build with
`--no-default-features` does not link it, which is what `vyne relay --remote` will need on
a remote host (M37).
`connect_or_start` re-runs the current program as `vyne server --socket PATH`.

One window process opens any number of windows, each its own connection and session. It
declares `Capabilities::open_windows`. A second `vyne` connects to the server as a control
connection and sends `Request::OpenWindow { path, session }`; the server passes it on as
`ServerMessage::OpenWindow` to the longest-connected window process and tells the asker. If
there is none (the answer is an error), or no server, the second `vyne` becomes the window
process itself. The process leaves when its last window closes. The server's own lock (a
`flock` beside the socket) is unchanged: the server is the single instance, and the window
process is found through it. Whether the server stays after the last window closes is the
engine's, in M37; today it quits, unless the init file keeps it.

`vyne-server` gives both clients `connect_or_start` and `serve`
([server](server.md)). `vyne-protocol`'s `Client::split` parts the two directions of a
connection.

## Threads

| Thread | Does |
|---|---|
| GPUI's main thread | Draws, and turns input into requests, which it only queues |
| `vyne-receive` | Waits for the server and passes messages to the main thread |
| `vyne-send` | Writes queued requests to the socket, in order |
| `vyne-client` | `vyne-protocol`'s thread that reads frames from the socket, for every client |

The main thread never waits for the server (plan, section 1.3), except before the window
opens, while it connects, starts a server if need be and greets it. It takes every message
waiting before it draws, so only the latest view is drawn.

## Drawing

Each [window](windows.md#drawing) of text is one custom element. For each row it shapes the text with one run per
stretch of the same faces, paints the backgrounds of the current line, marks and cursors as
rectangles, then the text. It sends `Resize` whenever the number of lines that fit changes.
It does not scroll by pixels ([decision 0002](../decisions/0002-gpui.md)): the server says
which line is first and how far into it the window starts. Moving the text sideways to keep
the cursor in sight is the client's alone, as the protocol has no columns.

`layout::rows` says where a line's own spaces and tabs are shown, which the text area marks
if `show-whitespace` asks. It draws indent guides from the spaces a row begins with. Where
`cursor-blink` asks and the window has the keyboard, a task turns the cursor off and on;
each turn draws the window again, and a key starts it over.

Scrolling is smooth (`smooth-scrolling`, on). The window's offset into its first line is in the
protocol (`TextWindow::offset`), so a trackpad's pixels become `Request::Scroll` with a part of a
line (`Frontend` and `vyne_client::glide`), a wheel's lines are eased over frames, and the text
area draws the first row moved up by the offset: the cursor, marks, popups and clicks are placed
from the same rows. A jump the server makes, which sends the new rows alone, is drawn as a slide
between the rows last drawn and the new (`Snap` in `text.rs`). Frames are asked for only while
something moves. `VYNE_FRAME_TIMES=file` writes what each frame cost.

Everything else is ordinary GPUI elements. A prompt, or the list of key hints, covers the
bottom lines of the text without telling the server that the window has fewer. The title
bar is the client's, in place of the system's, whose buttons stay.

A candidate's icon comes from its `kind`, and for a file from the end of its name. The
client finds again where the input matches, as the core does but without being told; a
different way of matching (M2) will need the server to say.

Colours and sizes come from the style. The constants that remain are the font used when
`font-family` is empty and the window's opening size. Plain black and
white are used only if no theme says otherwise.

Faces are applied as [themes and settings](style.md#faces) lists them: selections first,
then highlights, then the cursor, whose text takes the colour of the background.

## Keys and text

A key with a name the protocol knows is sent as `Key` and goes no further. Any other is left
to the input method, as are all keys while it composes. What the input method enters is sent
as `Text`, except a single character entered with nothing composed, which is a key press and
is sent as `Key`, so that it still completes a sequence such as `C-x b`.

## Stand-ins

These are decided in the clients, where the plan says Scheme should decide (section 1.9). M24
and M18 replace them with elements the server describes:

- The status line's contents and order, and the title bar.
- The prompt's layout and icons, the key hints, and where the search line and pending keys
  appear.
- Command-V, Command-Q and Command-W.

## Testing and changing it

```sh
cargo test -p vyne-client -p vyne-gui
```

`vyne-client` is tested against a server in the same process, and with a second renderer
that draws characters. No test opens a window.

To see what is drawn without showing a window, build with `capture`, which uses GPUI's test
support to draw to a PNG, and look at the file:

```sh
cargo run -p vyne-cli --features capture -- \
  --socket target/gui-check/s.sock \
  --capture shot.png --appearance dark --keys "alt-x w o r d click:200,640" FILE
```

`click:X,Y` presses the mouse button there, and `drag:X,Y:X,Y` presses at the first
place, moves to the second and lets go. `wait:MS` waits, for what the server does in the
background, and `wait-for:TEXT` (`+` is a space) waits until a window shows the text.

Keys are in GPUI's notation and go through its key dispatch. They do not pass through
macOS, so the system's translation of a physical key, and the input method, are not checked
this way. A simulated shifted digit or symbol types the unshifted one. Give `--socket` a
path of its own, so that a test does not reach a server in use, and set `VYNE_CONFIG_DIR`
`VYNE_STATE_DIR` and `VYNE_DATA_DIR` to scratch directories, so that it neither reads
your init file or packages nor keeps recovery copies among yours; the path must be under about
100 bytes. The server it starts quits when the window does.

[The GUI check](../checks/gui.md) runs this for every feature built so far and compares the
pictures with their baselines and with the design: `scripts/gui-check/run.py`.

CI builds and lints the macOS client without `capture`, so check that feature by hand after
changing `app.rs` or `app/`:

```sh
cargo clippy -p vyne-gui --all-targets --features capture -- -D warnings
```

## Timing keys

With `VYNE_KEY_TIMES` set to a file's path, the window adds two numbers to it for each key
that the server answers: the microseconds from the key until the server's next view had
come, and until the text was painted with it. It stops at the end of painting the text
window with the keyboard, so the GPU and the screen come on top.

On 2026-11-29, in a release build, 265 keys of plain typing were sent by an automation tool
to a window that was open on a 4,452-line Rust file, on an Apple laptop's built-in screen
while other programs kept the machine busy (load average above 25):

| From the key to | Median | 99th percentile | Worst |
|---|---|---|---|
| the server's view | 1.0 ms | 10.6 ms | 23.5 ms |
| painted | 16.5 ms | 22.2 ms | 34.0 ms |

The [budget](../../PLAN.md#2-performance-budget) of 16 ms at the 99th percentile was **not
met**. In a second run of 154 keys, which also timed the start of drawing, drawing took
1.3 ms in the middle case and 2.8 ms at the 99th percentile; most of the time went waiting
for GPUI to begin the next frame. GPUI draws at once after a key, before the server has
answered. Not redrawing for the key itself was tried and changed nothing. Waiting on the
key press for the answer is ruled out by the rule that the main thread never waits.

Not measured: a stalled worker or a running script, keys that run Scheme or open a prompt,
a physical keyboard, and a quiet machine.

## Known risks and limits

- GPUI is pre-1.0 and taken from a moving branch; `Cargo.lock` records the commit.
- Linux: built with GPUI's X11 and Wayland backends and run in a container under Xvfb (M34).
  Seen drawn under Wayland (headless Sway), opened from its desktop entry; under Xvfb
  (X11) nothing was drawn, a bare GPUI window included. Web pages show their address on
  Linux (no web view). Other platforms say the window does not run there.
- Tested through simulated keys. The owner tried the window by hand on 2026-11-29 and
  reported that it worked, without saying what was tried, so an input method, pasting and
  the wheel are still to be checked, as is each of these. `C-h`: GPUI's macOS code
  (`gpui_macos/src/window.rs`) offers a key held with Control to the application before the
  system's text handling, so it should arrive. Option keys that macOS composes with, such as `M-n`: `gpui_macos/src/events.rs` gives
  them a character even so, which sends them to the application.
- Key press to paint [missed its budget](#timing-keys) when measured.
- Each redraw shapes every visible line again.
- Wide characters count as one column towards tab stops.
- Right-to-left text is drawn as GPUI draws it; cursors in it are not tested.
- The input method's window is placed by the text's cursor even during a prompt.
- A few requests typed just before the window closes may not be sent.
