# Smooth scrolling, and where a scroll's time goes (2026-12-09, debug builds)

All numbers are from **debug builds** on a Mac under heavy load from other builds (load average 55–100), so
read them as ratios, not as what a release build does. The windows were captured offscreen (`--capture`),
which draws the same elements but never reaches the GPU.

## What was built

- **Trackpad (pixels).** `Event::ScrollBy` adds the delta to where the window stands within its first line and
  sends `Request::Scroll { lines, offset }`. The protocol already had the offset (`TextWindow::offset`, one
  extra line sent when it is not 0) and the text area already drew by it, so the cursor, selections, marks,
  popups and clicks use the shifted position without further work, and the server stays line based.
  `glide::Position` keeps the offsets sent and not yet answered, so a second event before the server answers
  goes on from the first; an offset the server did not send back (an end of the text, a key) is taken in.
- **Wheel (lines).** `Event::Glide` adds the lines to a `glide::Glide`, which hands them out over 140 ms with an
  ease-out; a new step goes on from what is left. `Editor::render` calls `Frontend::glide` each frame and
  asks for another frame (`window.request_animation_frame`) only while lines are left: nothing runs when idle.
- **Jumps by the server** (`C-v`, `M-v`, `C-l`, cursor-follow, searches, go to line): the text area keeps the
  rows it last drew and, when the first line changes without the text changing and not just after a scroll by
  hand, slides the old rows out and the new in (`glide::moved`, `glide::Slide`), over 140 ms. A jump beyond
  one window's height slides one height. One during a slide goes on from where it stands.
- **Setting** `smooth-scrolling` (on; off is whole lines and instant jumps), and `cx.reduce_motion()` turns it
  off too. GPUI never sets that flag from the system on macOS (nothing calls `set_reduce_motion`), so the
  OS preference is **not** honoured yet; the flag is honoured for when GPUI does.
- Terminals scroll whole rows and the command-line client whole lines, as before. Lists, the agent panel and
  the Board's lists that are text windows scroll like any (they go through the same `scroll`).

## Checked

- Unit tests: offsets, in-flight requests, easing, retargeting, slide continuity, the jump's distance, and a
  click landing in the row drawn there with part of a line moved up (`vyne-client` `glide`). A server test
  scrolls up into the line before with an offset. `Style::has_face` and the highlight cache have tests.
- GUI check: `scrolled-half-line` (3.5 lines by pixels: the first line cut across, no gap below),
  `scrolled-wheel` (3 lines, settled on a whole line), `scrolled-page-down` (settled after a slide, no old text
  left). One capture taken mid-slide showed both pages' rows and both current-line bands, no gaps.
- **Not checked:** a real trackpad or wheel in a live window (the shell cannot be given the screen), momentum
  scrolling, feel on a display at 120 Hz, a slide drawn on a window with a Board dock.
- `editing-mx` differs from its baseline by 3.4 % on this branch; the picture is the M-x list, whose commands
  have changed since the baseline was taken (other packages), not scrolling.

## Where the time goes

### Server: one view per scroll request (`latency -- scroll`)

Each pixel step is a request that brings a view, so the server's time per view is the lag of a smooth scroll.
`crates/vyne-server/examples/latency.rs` has a `scroll` scenario: a 10,000-line Scheme file, a third of a line
at a time, and 40 lines at a time. A sample of the server thread (`sample`) showed 83 % in `text_window`, of
which more than half was `Style::has_face`, walking every theme's faces for every highlight, and the rest
running the tree-sitter highlight query again for a window that had moved a third of a line.

| Change | Fixed by |
|---|---|
| `has_face` went through all themes for each capture of each view | the names are found when themes or faces change (`Style::named`) |
| the highlight query ran over the same lines again for each third of a line | a second question over most of the same text, with the text unchanged, is run over 32 lines around, and the first kept answer serves the steps after it (`Parsing::highlights`) |

Three runs each, before and after, 8 s, interleaved (p50 / late = requests over 16 ms):

| Request | Before p50 | After p50 | Before late | After late |
|---|---|---|---|---|
| a third of a line | 20.1, 26.6, 20.7 ms | 6.1, 5.7, 5.9 ms | 212/330, 151/270, 166/330 | 23/450, 18/510, 20/540 |
| 40 lines (a page) | 21.8, 29.3, 22.9 ms | 26.1, 24.2, 21.9 ms | 81/110, 60/90, 60/110 | 110/150, 110/170, 140/180 |

A page is a miss by design (it is asked for alone, without the lines around, so typing and jumps do not pay
for lines they do not show), so it does not change.

### Window: a frame on a 50,000-line Rust file (`scripts/gui-check/frame-times.py`)

`VYNE_FRAME_TIMES=file` has the window write a line per frame: microseconds spent building elements
(render), shaping the rows (prepare), and painting them (paint). 100 steps of each, 20 rows on a
1280×800 window, medians:

| Input | render | prepare | paint |
|---|---|---|---|
| a trackpad step of 1.3 lines | 393 | 912 | 3415 |
| `C-v` | 372 | 1428 | 1872 |
| typing a letter | 336 | 904 | 3508 |

Sampling the window while it scrolled (`sample`): of the paint, 94 % is `ShapedLine::paint` inside GPUI
(`paint_glyph`: building each glyph's sprite, looking it up in the atlas), which Vyne cannot make cheaper
except by painting fewer glyphs. Of the prepare (a quarter of the frame), the largest parts were
`Palette::look` (about a third), `shape_line` (a quarter) and `layout::rows`.

An attempt to memoize `Palette::look` for the frame measured no change in `prepare` (983, 928 µs against
912) and was **removed**. What did change in the window: the list of installed fonts, which took about
570 ms of the main thread at start in a debug build (`TextSystem::all_font_names`), is made in the
background (until then every family counts as installed); rows wholly outside the window are not painted.
The start-up change was measured only by sampling before it, not after.

## Not done

- A cache of the shaped rows between frames that are the same (blinks, slides): the same rows are shaped
  again each frame; GPUI's own line cache makes that a lookup, and the trackpad's frames all differ.
- Terminal scrollback and surfaces' own scrolling by parts of a row (they scroll whole rows in the server).
