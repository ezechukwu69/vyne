//! GPUI spike: a window with a large scrolling text view and a line that takes
//! IME input. `gpui-spike` opens it for manual testing; `gpui-spike --check`
//! runs the automated checks and quits. macOS only.

use std::cell::Cell;
use std::ffi::c_void;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, Context, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, ScrollStrategy, ShapedLine, Style, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, UniformListScrollHandle, Window, WindowBounds, WindowOptions, div, prelude::*,
    px, relative, rgb, size, uniform_list,
};
use objc2::msg_send;
use objc2::runtime::{AnyObject, Bool};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSRange, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

const LINES: usize = 1_000_000;

/// One line of editable text: just enough state to take IME composition.
struct ImeLine {
    focus: FocusHandle,
    content: String,
    selected: Range<usize>,
    marked: Option<Range<usize>>,
    layout: Option<ShapedLine>,
}

impl ImeLine {
    fn byte_of(&self, utf16: usize) -> usize {
        let mut units = 0;
        for (byte, ch) in self.content.char_indices() {
            if units >= utf16 {
                return byte;
            }
            units += ch.len_utf16();
        }
        self.content.len()
    }

    fn utf16_of(&self, byte: usize) -> usize {
        self.content[..byte].encode_utf16().count()
    }

    fn bytes(&self, range: &Range<usize>) -> Range<usize> {
        self.byte_of(range.start)..self.byte_of(range.end)
    }

    fn units(&self, range: &Range<usize>) -> Range<usize> {
        self.utf16_of(range.start)..self.utf16_of(range.end)
    }

    /// Replaces the given range, else the composition, else the selection.
    fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> usize {
        let range = range
            .map(|r| self.bytes(&r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone());
        self.content.replace_range(range.clone(), text);
        range.start
    }
}

impl EntityInputHandler for ImeLine {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = self.bytes(&range);
        adjusted.replace(self.units(&bytes));
        Some(self.content[bytes].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.units(&self.selected),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.units(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self.replace(range, text);
        self.selected = start + text.len()..start + text.len();
        self.marked = None;
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self.replace(range, text);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        let base = self.utf16_of(start);
        self.selected = match selected {
            Some(r) => self.bytes(&(base + r.start..base + r.end)),
            None => start + text.len()..start + text.len(),
        };
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        element: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.layout.as_ref()?;
        let bytes = self.bytes(&range);
        Some(Bounds::from_corners(
            gpui::point(
                element.left() + line.x_for_index(bytes.start),
                element.top(),
            ),
            gpui::point(
                element.left() + line.x_for_index(bytes.end),
                element.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// Paints an [`ImeLine`] and registers it as the window's text input.
struct ImeElement(Entity<ImeLine>);

impl Element for ImeElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<ShapedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<ShapedLine> {
        let line = self.0.read(cx);
        let content = line.content.clone();
        let marked = line.marked.clone();
        let style = window.text_style();
        let run = TextRun {
            len: content.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // The composition is underlined.
        let runs = match marked {
            Some(marked) => vec![
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.len(),
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: content.len() - marked.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        Some(
            window
                .text_system()
                .shape_line(content.into(), font_size, &runs, None),
        )
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Option<ShapedLine>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.0.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        if let Some(line) = prepaint.take() {
            line.paint(
                bounds.origin,
                window.line_height(),
                TextAlign::Left,
                None,
                window,
                cx,
            )
            .expect("painting the input line");
            self.0.update(cx, |this, _| this.layout = Some(line));
        }
    }
}

struct Editor {
    ime: Entity<ImeLine>,
    scroll: UniformListScrollHandle,
    /// First row of the most recently built range, and rows built.
    built: Rc<Cell<(usize, usize)>>,
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ime = self.ime.read(cx);
        let status = format!(
            "IME line below. content: {:?}  composing: {:?}",
            ime.content,
            ime.marked.as_ref().map(|r| &ime.content[r.clone()])
        );
        let built = self.built.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xfdfdfd))
            .text_color(rgb(0x202428))
            .font_family("Menlo")
            .text_size(px(13.))
            .child(div().px_2().child(status))
            .child(
                div()
                    .track_focus(&ime.focus)
                    .px_2()
                    .py_1()
                    .bg(rgb(0xeeeeee))
                    .child(ImeElement(self.ime.clone())),
            )
            .child(
                uniform_list("lines", LINES, move |range, _, _| {
                    built.set((range.start, range.len()));
                    range
                        .map(|ix| {
                            div().px_2().whitespace_nowrap().child(format!(
                                "{ix:>7}  fn item_{ix}() {{ compute({ix}, \"héllo 漢字 🦀\"); }} // a line"
                            ))
                        })
                        .collect()
                })
                .track_scroll(&self.scroll)
                .flex_1(),
            )
    }
}

#[cfg_attr(feature = "capture", allow(dead_code))]
fn percentiles(mut samples: Vec<Duration>) -> String {
    samples.sort_unstable();
    let at = |p: f64| samples[((samples.len() - 1) as f64 * p).round() as usize];
    format!(
        "n={} p50={:.2?} p99={:.2?} max={:.2?}",
        samples.len(),
        at(0.50),
        at(0.99),
        samples[samples.len() - 1]
    )
}

async fn pause(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

/// Calls the view's `NSTextInputClient` methods, as the system input method
/// does. Must not run while GPUI's app state is borrowed.
async fn check_ime(
    view: *mut c_void,
    window: AnyWindowHandle,
    ime: &Entity<ImeLine>,
    cx: &mut AsyncApp,
) {
    // SAFETY: `view` is the live GPUI view of an open window, on the main thread.
    let view: &AnyObject = unsafe { &*view.cast() };
    let nowhere = NSRange {
        location: isize::MAX as usize,
        length: 0,
    };
    let mut failures = 0;
    let mut expect = |label: &str, ok: bool, detail: String| {
        println!("  {} {label}: {detail}", if ok { "ok  " } else { "FAIL" });
        failures += usize::from(!ok);
    };

    let composing = NSString::from_str("にほん");
    // SAFETY: Selector and argument types follow `NSTextInputClient`.
    let _: () = unsafe {
        msg_send![view, setMarkedText: &*composing, selectedRange: NSRange { location: 3, length: 0 }, replacementRange: nowhere]
    };
    pause(cx, 100).await;
    // Lay the composition out now: the candidate window is placed from the layout.
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .expect("window closed");
    // SAFETY: As above.
    let (has, marked): (Bool, NSRange) =
        unsafe { (msg_send![view, hasMarkedText], msg_send![view, markedRange]) };
    let content = cx.update(|cx| ime.read(cx).content.clone());
    expect(
        "compose",
        has.as_bool() && marked.location == 0 && marked.length == 3 && content == "にほん",
        format!(
            "content={content:?} marked={}+{}",
            marked.location, marked.length
        ),
    );
    // SAFETY: As above; the actual-range pointer may be null.
    let rect: CGRect = unsafe {
        msg_send![view, firstRectForCharacterRange: marked, actualRange: std::ptr::null_mut::<NSRange>()]
    };
    expect(
        "candidate window position",
        rect.size.width > 0. && rect.size.height > 0.,
        format!(
            "x={:.0} y={:.0} w={:.0} h={:.0}",
            rect.origin.x, rect.origin.y, rect.size.width, rect.size.height
        ),
    );

    for (label, text, want, caret) in [
        ("commit", "日本", "日本", 2),
        ("surrogate pair", "🦀", "日本🦀", 4),
    ] {
        let committed = NSString::from_str(text);
        // SAFETY: As above.
        let _: () = unsafe { msg_send![view, insertText: &*committed, replacementRange: nowhere] };
        pause(cx, 100).await;
        // SAFETY: As above.
        let (has, selected): (Bool, NSRange) = unsafe {
            (
                msg_send![view, hasMarkedText],
                msg_send![view, selectedRange],
            )
        };
        let content = cx.update(|cx| ime.read(cx).content.clone());
        expect(
            label,
            !has.as_bool() && content == want && selected.location == caret,
            format!("content={content:?} caret={} (UTF-16)", selected.location),
        );
    }
    println!("IME entry points: {failures} failures");
}

/// CPU time to build, lay out and paint a frame after a jump to a new position.
#[cfg_attr(feature = "capture", allow(dead_code))]
async fn check_draw(window: AnyWindowHandle, editor: &Entity<Editor>, cx: &mut AsyncApp) {
    let mut samples = Vec::new();
    let mut rows = 0;
    let mut wrong = 0;
    // Largest distance from the requested row, and the first row that missed.
    let (mut furthest, mut first_miss) = (0, usize::MAX);
    for step in 0..1_000_usize {
        let target = (step * 7_919) % (LINES - 1_000);
        let took = cx
            .update_window(window, |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.scroll.scroll_to_item(target, ScrollStrategy::Top);
                    cx.notify();
                });
                let start = Instant::now();
                window.draw(cx).clear(cx);
                start.elapsed()
            })
            .expect("window closed");
        let (first, built) = cx.update(|cx| editor.read(cx).built.get());
        rows = built;
        if first != target {
            wrong += 1;
            furthest = furthest.max(first.abs_diff(target));
            first_miss = first_miss.min(target);
        }
        samples.push(took);
    }
    cx.update_window(window, |_, window, _| {
        let view = window.viewport_size();
        println!(
            "window content size: {:.0}x{:.0}",
            view.width.as_f32(),
            view.height.as_f32()
        );
    })
    .expect("window closed");
    println!(
        "draw after jumping within {LINES} lines ({rows} rows visible): {}",
        percentiles(samples)
    );
    if wrong == 0 {
        println!("every jump landed on the requested row");
    } else {
        println!(
            "jumps that missed the requested row: {wrong} of 1000, by at most {furthest} rows, lowest at row {first_miss}"
        );
    }
}

/// Scrolls three rows on every display frame and reports the frame intervals.
#[cfg_attr(feature = "capture", allow(dead_code))]
async fn check_frames(window: AnyWindowHandle, editor: &Entity<Editor>, cx: &mut AsyncApp) {
    const FRAMES: usize = 600;
    fn step(
        editor: Entity<Editor>,
        times: Rc<std::cell::RefCell<Vec<Instant>>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let n = times.borrow().len();
        times.borrow_mut().push(Instant::now());
        editor.update(cx, |editor, cx| {
            editor.scroll.scroll_to_item(n * 3, ScrollStrategy::Top);
            cx.notify();
        });
        if n < FRAMES {
            window.on_next_frame(move |window, cx| step(editor, times, window, cx));
        }
    }
    let times = Rc::new(std::cell::RefCell::new(Vec::new()));
    let (editor, recorded) = (editor.clone(), times.clone());
    cx.update_window(window, |_, window, cx| step(editor, recorded, window, cx))
        .expect("window closed");
    let start = Instant::now();
    while times.borrow().len() <= FRAMES && start.elapsed() < Duration::from_secs(30) {
        pause(cx, 200).await;
    }
    let times = times.borrow();
    if times.len() < 2 {
        println!(
            "frame pacing: no frames delivered (is the display awake and the window visible?)"
        );
        return;
    }
    let intervals: Vec<_> = times.windows(2).map(|w| w[1] - w[0]).collect();
    let slow = intervals
        .iter()
        .filter(|d| **d > Duration::from_millis(25))
        .count();
    println!(
        "frame intervals while scrolling: {}; over 25 ms: {slow}",
        percentiles(intervals)
    );
}

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    gpui_platform::application().run(move |cx: &mut App| {
        let ime = cx.new(|cx| ImeLine {
            focus: cx.focus_handle(),
            content: String::new(),
            selected: 0..0,
            marked: None,
            layout: None,
        });
        let editor = cx.new(|_| Editor {
            ime: ime.clone(),
            scroll: UniformListScrollHandle::new(),
            built: Rc::default(),
        });
        let bounds = Bounds::centered(None, size(px(900.), px(700.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // The automated check must not take the keyboard from whoever is typing.
            focus: !check,
            // GPUI limits unfocused windows to 30 frames a second; the check
            // measures at the display's rate.
            inactive_frame_interval: (!check)
                .then(|| WindowOptions::default().inactive_frame_interval)
                .flatten(),
            ..Default::default()
        };
        let root = editor.clone();
        let window: AnyWindowHandle = cx
            .open_window(options, move |window, cx| {
                let focus = root.read(cx).ime.read(cx).focus.clone();
                window.focus(&focus, cx);
                root
            })
            .expect("opening the window")
            .into();
        if !check {
            cx.activate(true);
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        if !check {
            return;
        }
        cx.spawn(async move |cx| {
            pause(cx, 1_000).await;
            // Start from an empty line even if something was typed meanwhile.
            cx.update(|cx| {
                ime.update(cx, |ime, cx| {
                    ime.content.clear();
                    ime.selected = 0..0;
                    ime.marked = None;
                    cx.notify();
                })
            });
            pause(cx, 100).await;
            let view = cx
                .update_window(
                    window,
                    |_, window, _| match HasWindowHandle::window_handle(window)
                        .expect("native handle")
                        .as_raw()
                    {
                        RawWindowHandle::AppKit(handle) => handle.ns_view.as_ptr(),
                        other => panic!("not an AppKit window: {other:?}"),
                    },
                )
                .expect("window closed");
            check_ime(view, window, &ime, cx).await;
            #[cfg(feature = "capture")]
            {
                cx.update_window(window, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    let image = window.render_to_image().expect("rendering to an image");
                    let path = concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../../target/spikes/gpui-window.png"
                    );
                    image.save(path).expect("saving the image");
                    println!(
                        "window rendered to target/spikes/gpui-window.png ({}x{})",
                        image.width(),
                        image.height()
                    );
                })
                .expect("window closed");
            }
            #[cfg(not(feature = "capture"))]
            {
                check_draw(window, &editor, cx).await;
                check_frames(window, &editor, cx).await;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
