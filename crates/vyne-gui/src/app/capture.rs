//! Drawing to a file, to check what the window would show.

use std::time::{Duration, Instant};

use gpui::{
    AsyncApp, Keystroke, MouseDownEvent, MouseUpEvent, OperatingSystem, PlatformInput,
    WindowHandle, point,
};

use super::*;

/// What a step that clicks begins with, before the place: `click:200,640`, in pixels
/// from the window's top left.
const CLICK: &str = "click:";
/// The same with the right button.
const RIGHT_CLICK: &str = "right-click:";
/// What a step that drags begins with, before where from and where to:
/// `drag:200,300:200,400`.
const DRAG: &str = "drag:";

/// What a step that scrolls begins with, before the place and the lines: `scroll:200,300:0.5`
/// moves the text half a line up as a trackpad does, in pixels; `wheel:200,300:3` as a wheel
/// does, which eases in; a negative number goes the other way.
const SCROLL: &str = "scroll:";
const WHEEL: &str = "wheel:";

/// What a step that waits begins with, before the milliseconds: `wait:1500`. For what the
/// server does in the background, such as running `git`, which no key waits for.
const WAIT: &str = "wait:";

/// What a step that waits for text begins with, before the text, in which `+` is a space:
/// `wait-for:Log+of`. It waits until a window shows the text, or the message area says it.
const WAIT_FOR: &str = "wait-for:";

/// All the text the windows show and the message under them.
fn shown(editor: &Editor, cx: &App) -> String {
    fn walk(element: &vyne_protocol::Element, out: &mut String) {
        match element {
            vyne_protocol::Element::Window(window) => {
                out.push_str(&window.name);
                out.push('\n');
                for line in &window.lines {
                    out.push_str(&line.text);
                    out.push('\n');
                }
            }
            vyne_protocol::Element::Node(node) => {
                for child in &node.children {
                    walk(child, out);
                }
            }
        }
    }
    /// What a surface says: its texts, and the cells of the rows of its tables and lists.
    fn said(element: &vyne_protocol::Element, out: &mut String) {
        let vyne_protocol::Element::Node(node) = element else {
            return;
        };
        if node.kind == "text" {
            match node.attributes.get("spans") {
                Some(vyne_protocol::Value::List(spans)) => {
                    for span in spans {
                        if let vyne_protocol::Value::List(parts) = span {
                            if let Some(vyne_protocol::Value::Text(text)) = parts.first() {
                                out.push_str(text);
                            }
                        }
                    }
                }
                _ => {
                    if let Some(vyne_protocol::Value::Text(text)) = node.attributes.get("text") {
                        out.push_str(text);
                    }
                }
            }
            out.push('\n');
        }
        for child in &node.children {
            said(child, out);
        }
    }
    let mut out = String::new();
    if let Some(view) = editor.frontend.model().view.as_ref() {
        walk(&view.root, &mut out);
        // Not the placeholder a window has for a surface, but what the surface shows.
        for surface in editor.frontend.model().surfaces.values() {
            said(
                &vyne_protocol::Element::Node(surface.root.clone()),
                &mut out,
            );
            for row in surface.pages.iter().flat_map(|page| &page.rows) {
                for cell in &row.cells {
                    out.push_str(&cell.text);
                    out.push(' ');
                }
                out.push('\n');
            }
        }
        out.extend(view.message.as_deref());
        // The row of keys at the foot, as the message area draws it.
        for key in &view.key_row {
            out.push_str(&format!("\n{} {}", key.key, key.label));
        }
    }
    let _ = cx;
    out
}

fn place_of(place: &str) -> Result<Point<Pixels>, String> {
    let parsed = place.split_once(',').and_then(|(x, y)| {
        let (x, y): (f32, f32) = (x.parse().ok()?, y.parse().ok()?);
        Some(point(px(x), px(y)))
    });
    parsed.ok_or_else(|| format!("not a place to click: {place:?}"))
}

/// How long the server has to answer each step.
const PATIENCE: Duration = Duration::from_secs(60);

pub(super) fn start(cx: &mut App, window: WindowHandle<Editor>, capture: Capture) {
    cx.spawn(async move |cx| {
        if let Err(why) = take(cx, window, &capture).await {
            eprintln!("vyne-gui: capture failed: {why}");
            std::process::exit(1);
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Draws the window, which also tells the server its size, until what was sent
/// has had its effect.
async fn settle(cx: &mut AsyncApp, window: WindowHandle<Editor>) -> Result<(), String> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        // Drawing renders the editor, so it is only read around it.
        let settled = cx
            .update_window(window.into(), |view, window, cx| {
                let editor = view.downcast::<Editor>().ok()?;
                let before = editor.read(cx).frontend.sent();
                window.draw(cx).clear(cx);
                // Drawing may have sent the size, which has still to take effect.
                let editor = editor.read(cx);
                Some(before == editor.frontend.sent() && editor.frontend.settled())
            })
            .map_err(|error| error.to_string())?
            .ok_or("the window shows something else")?;
        if settled {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err("the server did not answer in time".to_owned());
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
}

async fn take(
    cx: &mut AsyncApp,
    window: WindowHandle<Editor>,
    capture: &Capture,
) -> Result<(), String> {
    settle(cx, window).await?;
    for key in &capture.keys {
        // As though typed or clicked, so that it goes the way the real thing does.
        if let Some(text) = key.strip_prefix(WAIT_FOR) {
            let wanted = text.replace('+', " ");
            let deadline = Instant::now() + PATIENCE;
            loop {
                settle(cx, window).await?;
                let all = cx
                    .update_window(window.into(), |view, _, cx| {
                        let editor = view.downcast::<Editor>().ok()?;
                        Some(shown(editor.read(cx), cx))
                    })
                    .map_err(|error| error.to_string())?
                    .unwrap_or_default();
                if all.contains(&wanted) {
                    break;
                }
                if Instant::now() > deadline {
                    let head: String = all.chars().take(1500).collect();
                    let state = cx
                        .update_window(window.into(), |view, _, cx| {
                            let editor = view.downcast::<Editor>().ok()?;
                            let editor = editor.read(cx);
                            let view = editor.frontend.model().view.as_ref()?;
                            Some(format!(
                                "keys {:?}, running {:?}, prompt {}, menu {}, search {}",
                                view.keys,
                                view.running,
                                view.prompt.is_some(),
                                view.menu.is_some(),
                                view.search.is_some()
                            ))
                        })
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    return Err(format!(
                        "the window never showed {wanted:?} ({state}), but {head:?}"
                    ));
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        } else if let Some(millis) = key.strip_prefix(WAIT) {
            let millis: u64 = millis
                .parse()
                .map_err(|_| format!("not a time to wait: {millis:?}"))?;
            cx.background_executor()
                .timer(Duration::from_millis(millis))
                .await;
        } else if let Some((place, button)) = key
            .strip_prefix(CLICK)
            .map(|place| (place, MouseButton::Left))
            .or_else(|| {
                key.strip_prefix(RIGHT_CLICK)
                    .map(|place| (place, MouseButton::Right))
            })
        {
            let position = place_of(place)?;
            cx.update_window(window.into(), |_, window, cx| {
                let press = MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::MouseDown(press), cx);
            })
            .map_err(|error| error.to_string())?;
        } else if let Some((asked, wheel)) = key
            .strip_prefix(SCROLL)
            .map(|asked| (asked, false))
            .or_else(|| key.strip_prefix(WHEEL).map(|asked| (asked, true)))
        {
            let (place, lines) = asked
                .rsplit_once(':')
                .ok_or_else(|| format!("not a scroll: {asked:?}"))?;
            let lines: f32 = lines
                .parse()
                .map_err(|_| format!("not a number of lines: {lines:?}"))?;
            let position = place_of(place)?;
            cx.update_window(window.into(), |view, window, cx| {
                let height = view
                    .downcast::<Editor>()
                    .map_or(20., |editor| editor.read(cx).line_height(window));
                let delta = match wheel {
                    true => ScrollDelta::Lines(point(0., -lines)),
                    false => ScrollDelta::Pixels(point(px(0.), px(-lines * height))),
                };
                let scrolled = ScrollEvent {
                    position,
                    delta,
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::Scroll(scrolled), cx);
            })
            .map_err(|error| error.to_string())?;
        } else if let Some(places) = key.strip_prefix(DRAG) {
            let (from, to) = places
                .split_once(':')
                .ok_or_else(|| format!("not a drag: {places:?}"))?;
            let (from, to) = (place_of(from)?, place_of(to)?);
            cx.update_window(window.into(), |_, window, cx| {
                let press = MouseDownEvent {
                    button: MouseButton::Left,
                    position: from,
                    click_count: 1,
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::MouseDown(press), cx);
                let held = MouseMoveEvent {
                    position: to,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::MouseMove(held), cx);
                let release = MouseUpEvent {
                    button: MouseButton::Left,
                    position: to,
                    click_count: 1,
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::MouseUp(release), cx);
            })
            .map_err(|error| error.to_string())?;
        } else {
            let keystroke = Keystroke::parse_with_os(key, OperatingSystem::Mac)
                .map_err(|error| error.to_string())?;
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })
            .map_err(|error| error.to_string())?;
        }
        settle(cx, window).await?;
    }
    // What can follow a prefix is shown only after a delay.
    let delay = cx
        .update_window(window.into(), |view, _, cx| {
            let editor = view.downcast::<Editor>().ok()?;
            editor.read(cx).due()
        })
        .map_err(|error| error.to_string())?;
    if let Some(delay) = delay {
        cx.background_executor()
            .timer(delay + Duration::from_millis(100))
            .await;
    }
    let image = cx
        .update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            window.render_to_image()
        })
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    image
        .save(&capture.path)
        .map_err(|error| error.to_string())?;
    println!(
        "drawn to {} ({}x{})",
        capture.path.display(),
        image.width(),
        image.height()
    );
    Ok(())
}
