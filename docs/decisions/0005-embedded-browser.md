# 0005: Embedded browser feasibility

Date: 2026-11-28. Status: accepted for macOS. Other platforms are open.

## Decision

M12 does not require a different GPUI. Official GPUI has `NativeView`, which places a
platform view such as a `WKWebView` inside a window, so the browser can be added later
without changing the choice in [0002](0002-gpui.md).

This replaces the earlier plan to use `gpui-wry`, which cannot be used with official
GPUI. Creating the web view directly (as the spike does) or through the `wry` crate can
be decided in M12; `wry` was not tried.

## Evidence

`spikes/gpui/src/bin/browser.rs`, results in `spikes/gpui/results.txt`. All seven checks
passed:

- A local page loads and runs JavaScript.
- The page follows the size of its split.
- A GPUI panel drawn over the page takes mouse input there (it must ask for it, with
  `occlude`); the exposed page takes it elsewhere.
- The page is hidden when its element is not painted, and detaches when dropped.

GPUI documents that the view is composited beneath its content, so later elements cover
it. That answers the earlier concern about popups and the minibuffer being hidden
behind a web view. It also documents that a focused native view takes keys directly
from the platform, so M12 must reserve the editor's key bindings that have to reach
Vyne first (`NativeView::reserve_action`).

## Limits

- **macOS only.** `NativeView::new` fails on other platforms. Linux and Windows need
  another approach or must wait for GPUI.
- Mouse routing was tested with AppKit hit testing, not real input. Drawing order,
  keyboard focus and input methods inside the page need the
  [manual check](README.md).
- The native view is treated as opaque and ignores element opacity and transforms.

## Update 2026-12-02: built with `wry`

`wry` 0.58.2 (Apache-2.0 OR MIT) makes the web view, with the owner's approval, as a
macOS-only dependency of `vyne-gui`. The view is taken out of the window's own view and
handed to GPUI's `NativeView`, so that popups and the command menu are drawn over it as the
spike showed. `NativeView::new` is an `unsafe fn`, so `vyne-gui` denies unsafe code
instead of forbidding it, and the one call is allowed in `app/browser.rs` with a safety
comment (the owner agreed to exactly that one). The keys the editor needs while a page has
the keyboard are kept by a script in the page, which sends them back, not by
`NativeView::reserve_action` (built 2026-12-04, not yet seen in a window).
