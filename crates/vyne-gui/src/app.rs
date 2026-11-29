//! The window: all that touches GPUI.

mod panels;
mod text;

#[cfg(feature = "capture")]
mod capture;

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::Write;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{
    App, AssetSource, Bounds, Context, EntityInputHandler, FocusHandle, Font, FontFallbacks,
    FontFeatures, FontStyle, FontWeight, Hsla, IntoElement, KeyDownEvent, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, SharedString, Task, TextRenderingMode, TextRun, TitlebarOptions,
    UTF16Selection, UnderlineStyle, Window, WindowAppearance, WindowBounds, WindowOptions, font,
    point, prelude::*, px, rgb, size,
};
use vyne_client::connection::{Connection, Incoming};
use vyne_client::icons::Icon;
use vyne_client::look::{Look, Metrics, PLATFORM_FONT, Palette, Rendering};
use vyne_client::{Event, Frontend, Renderer, status};
use vyne_protocol::{Attach, Request};

use self::panels::{Drawing, Painter};
use self::text::TextArea;
use crate::args::{Capture, Options};

/// The size of a window when it opens, in pixels.
const SIZE: (u32, u32) = (900, 600);
/// The height of the title bar, and where the window's buttons sit in it.
const TITLE: f32 = 28.;
const BUTTONS_AT: (f32, f32) = (9., 8.);

/// Opens a window on the server at `socket` and runs until it is left.
pub fn run(socket: &Path, options: Options) -> Result<(), String> {
    if options.capture.is_some() && !cfg!(feature = "capture") {
        return Err("built without the `capture` feature".to_owned());
    }
    let file = options
        .file
        .map(|file| {
            let path = std::path::absolute(&file).map_err(|error| error.to_string())?;
            path.into_os_string()
                .into_string()
                .map_err(|_| format!("{} is not UTF-8", file.display()))
        })
        .transpose()?;
    // A server, if one is needed, is this program run again.
    let program =
        std::env::current_exe().map_err(|error| format!("cannot start a server: {error}"))?;
    let stream = vyne_server::connect_or_start(socket, &program)?;
    let attach = options.session.map_or(Attach::New, Attach::Session);
    let (send, incoming) = unbounded();
    let mut connection = Connection::open(stream, attach, move |message| {
        send.unbounded_send(message).is_ok()
    })
    .map_err(|error| error.to_string())?;
    let session = connection.session();
    println!("session {session}; attach again with --session {session}");
    if let Some(path) = file {
        connection.send(Request::Open { path });
    }
    let capture = options.capture;
    let application = gpui_platform::application().with_assets(Assets);
    application.run(move |cx: &mut App| {
        if let Err(why) = open(cx, connection, incoming, capture) {
            eprintln!("vyne-gui: cannot open a window: {why}");
            std::process::exit(1);
        }
    });
    Ok(())
}

fn open(
    cx: &mut App,
    connection: Connection,
    incoming: UnboundedReceiver<Incoming>,
    capture: Option<Capture>,
) -> Result<(), String> {
    let (width, height) = capture
        .as_ref()
        .map_or(SIZE, |capture| (capture.width, capture.height));
    let bounds = Bounds::centered(None, size(px(width as f32), px(height as f32)), cx);
    // A window that is only drawn to a file is never seen, and takes no keys from
    // whoever is typing.
    let seen = capture.is_none();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Vyne".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(BUTTONS_AT.0), px(BUTTONS_AT.1))),
        }),
        focus: seen,
        show: seen,
        ..Default::default()
    };
    let dark = capture.as_ref().and_then(|capture| capture.dark);
    let window = cx
        .open_window(options, |window, cx| {
            let editor = cx.new(|cx| Editor::new(connection, incoming, dark, !seen, window, cx));
            let focus = editor.read(cx).focus.clone();
            window.focus(&focus, cx);
            editor
        })
        .map_err(|error| error.to_string())?;
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    match capture {
        None => cx.activate(true),
        #[cfg(feature = "capture")]
        Some(capture) => capture::start(cx, window, capture),
        #[cfg(not(feature = "capture"))]
        Some(_) => {
            let _ = window;
        }
    }
    Ok(())
}

struct Editor {
    /// What the client does; this draws it and tells it what happens.
    frontend: Frontend,
    focus: FocusHandle,
    /// The appearance asked for, in place of the system's.
    dark: Option<bool>,
    /// Where the text's cursor was last drawn, for an input method's own window.
    cursor: Option<Bounds<Pixels>>,
    /// Whether the window is only drawn to a file.
    unseen: bool,
    /// The families of the fonts installed, in lower case.
    fonts: HashSet<String>,
    /// How glyphs were last asked to be smoothed.
    rendering: Rendering,
    /// What waits for the client's next deadline, and when that is.
    timer: Option<(Instant, Task<()>)>,
}

impl Editor {
    fn new(
        connection: Connection,
        mut incoming: UnboundedReceiver<Incoming>,
        dark: Option<bool>,
        unseen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(first) = incoming.next().await {
                // Whatever else has come is taken too, so that only the latest view
                // is drawn.
                let mut batch = vec![first];
                while let Ok(next) = incoming.try_recv() {
                    batch.push(next);
                }
                let shown = this.update_in(cx, |editor, window, cx| {
                    editor.receive(batch, window, cx);
                });
                if shown.is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        let fonts = cx.text_system().all_font_names();
        Self {
            frontend: Frontend::new(connection),
            focus: cx.focus_handle(),
            dark,
            cursor: None,
            unseen,
            fonts: fonts.iter().map(|name| name.to_lowercase()).collect(),
            rendering: Rendering::default(),
            timer: None,
        }
    }

    fn receive(&mut self, batch: Vec<Incoming>, window: &mut Window, cx: &mut Context<Self>) {
        for incoming in batch {
            self.frontend
                .handle(Event::Server(incoming), Instant::now());
        }
        if let Some(why) = self.frontend.closed() {
            println!("{why}");
            cx.quit();
        }
        if let Some(title) = self.frontend.title() {
            window.set_window_title(&title);
        }
        self.wait(cx);
        cx.notify();
    }

    /// Passes the client something that happened here. `false` if it was a key the
    /// editor has no name for.
    fn happened(&mut self, event: Event, cx: &mut Context<Self>) -> bool {
        let taken = self.frontend.handle(event, Instant::now());
        cx.notify();
        taken
    }

    /// Sees to it that the client is told when its next deadline comes.
    fn wait(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.frontend.deadline() else {
            self.timer = None;
            return;
        };
        if self.timer.as_ref().is_some_and(|(set, _)| *set == at) {
            return;
        }
        let delay = at.saturating_duration_since(Instant::now());
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            // The window may have closed meanwhile.
            let _ = this.update(cx, |editor, cx| {
                if editor.frontend.tick(at) {
                    cx.notify();
                }
            });
        });
        self.timer = Some((at, task));
    }

    fn dark(&self, window: &Window) -> bool {
        self.dark.unwrap_or(matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ))
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.happened(Event::Paste(text), cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.platform {
            // The system's own keys, which are not the editor's.
            match keystroke.key.as_str() {
                "q" | "w" => cx.quit(),
                "v" => self.paste(cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        let key = Event::Key {
            key: keystroke.key.clone(),
            typed: keystroke.key_char.clone(),
            control: modifiers.control,
            meta: modifiers.alt,
        };
        // A key with no name is left to the input method.
        if self.happened(key, cx) {
            cx.stop_propagation();
        }
    }

    /// Scrolls the window `over`, or without one the window with the focus.
    fn scroll(
        &mut self,
        over: Option<u64>,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let style = &self.frontend.model().style;
        let height = Palette::new(style, self.dark(window)).metrics().line_height;
        let up = match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(pixels) => pixels.y.as_f32() / height,
        };
        let scrolled = Event::Scroll {
            window: over,
            lines: -up,
        };
        self.happened(scrolled, cx);
    }

    /// The sizes and fonts in force, with fonts that are not installed replaced, and
    /// the names of those.
    fn metrics(&self, palette: Palette<'_>) -> (Metrics, Vec<String>) {
        let mut metrics = palette.metrics();
        let mut missing = Vec::new();
        for family in [&mut metrics.font, &mut metrics.interface_font] {
            if !installed(&self.fonts, family) {
                missing.push(std::mem::replace(family, PLATFORM_FONT.to_owned()));
            }
        }
        metrics.fallbacks.retain(|family| {
            let found = installed(&self.fonts, family);
            if !found {
                missing.push(family.clone());
            }
            found
        });
        missing.sort_unstable();
        missing.dedup();
        (metrics, missing)
    }

    /// Whether the window has the keyboard. One drawn only to a file is drawn as
    /// though it had.
    fn active(&self, window: &Window) -> bool {
        self.unseen || window.is_window_active()
    }

    /// How long until the client has something to do of itself, if it has.
    #[cfg(feature = "capture")]
    fn due(&self) -> Option<std::time::Duration> {
        let at = self.frontend.deadline()?;
        Some(at.saturating_duration_since(Instant::now()))
    }
}

/// Whether a font family is one of those installed. A name beginning with a full
/// stop is the system's own.
fn installed(fonts: &HashSet<String>, family: &str) -> bool {
    family.starts_with('.') || fonts.contains(&family.to_lowercase())
}

/// The drawings of the icons.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::load(path).map(|drawing| Cow::Borrowed(drawing.as_bytes())))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Prints the families of the fonts installed, which are what the font settings
/// take, and leaves.
pub fn list_fonts() {
    gpui_platform::headless().run(|cx: &mut App| {
        let mut names = cx.text_system().all_font_names();
        names.sort_unstable();
        names.dedup();
        let mut out = std::io::stdout().lock();
        for name in names {
            // Whoever reads may stop before the end.
            if writeln!(out, "{name}").is_err() {
                break;
            }
        }
        std::process::exit(0);
    });
}

/// Text that stays on one line.
fn one_line(text: &str) -> SharedString {
    status::one_line(text).into()
}

fn editor_font(metrics: &Metrics, family: &str) -> Font {
    let mut font = font(SharedString::from(family.to_owned()));
    font.features = FontFeatures(Arc::new(metrics.features.clone()));
    font.weight = FontWeight(metrics.weight);
    if metrics.italic {
        font.style = FontStyle::Italic;
    }
    if !metrics.fallbacks.is_empty() {
        font.fallbacks = Some(FontFallbacks::from_fonts(metrics.fallbacks.clone()));
    }
    font
}

fn text_run(len: usize, font: &Font, look: Look) -> TextRun {
    let color: Hsla = rgb(look.foreground).into();
    let mut font = font.clone();
    if let Some(weight) = look.weight {
        font.weight = FontWeight(f32::from(weight));
    } else if look.bold {
        // Bolder than the weight in force, whatever that is.
        font.weight = FontWeight((font.weight.0 + 300.).min(900.));
    }
    if look.italic {
        font.style = FontStyle::Italic;
    }
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: look.underline.then_some(UnderlineStyle {
            color: Some(color),
            thickness: px(1.),
            wavy: false,
        }),
        strikethrough: None,
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.dark(window);
        let style = &self.frontend.model().style;
        let (metrics, missing) = self.metrics(Palette::new(style, dark));
        if self.rendering != metrics.rendering {
            self.rendering = metrics.rendering;
            cx.set_text_rendering_mode(match metrics.rendering {
                Rendering::Platform => TextRenderingMode::PlatformDefault,
                Rendering::Grayscale => TextRenderingMode::Grayscale,
                Rendering::Subpixel => TextRenderingMode::Subpixel,
            });
        }
        let viewport = window.viewport_size();
        let rows = panels::rows_that_fit(&metrics, viewport.height);
        self.frontend.handle(Event::Resize(rows), Instant::now());
        let palette = Palette::new(&self.frontend.model().style, dark);
        let font = editor_font(&metrics, &metrics.interface_font);
        let size = px(metrics.interface_size);
        let plain = text_run(1, &font, palette.look([]));
        let zero = window
            .text_system()
            .shape_line("0".into(), size, &[plain], None);
        let mut painter = Painter {
            drawing: Drawing {
                palette,
                metrics: &metrics,
                font: &font,
                cell: zero.width.max(px(1.)),
                width: viewport.width,
                height: viewport.height,
            },
            editor: cx.entity(),
            missing,
        };
        let frame = self.frontend.frame(painter.space(), painter.notices());
        painter
            .draw(&self.frontend, frame)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(cx.listener(|editor, event, window, cx| {
                editor.scroll(None, event, window, cx);
            }))
    }
}

/// Text from an input method, which the client sorts into key presses and text.
impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<u16> = self.frontend.composing().encode_utf16().collect();
        let start = range.start.min(units.len());
        let end = range.end.clamp(start, units.len());
        adjusted.replace(start..end);
        Some(String::from_utf16_lossy(&units[start..end]))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.frontend.composing().encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let end = self.frontend.composing().encode_utf16().count();
        (end > 0).then_some(0..end)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.happened(Event::Unmark, cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.happened(Event::Text(text.to_owned()), cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.happened(Event::Compose(text.to_owned()), cx);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.cursor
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
