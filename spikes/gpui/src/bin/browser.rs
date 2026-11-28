//! Browser feasibility check for M12: a `WKWebView` shown inside a GPUI split
//! through GPUI's `NativeView`, with a GPUI panel drawn over it. `browser` opens
//! it for manual testing; `browser --check` runs the automated checks. macOS only.

use std::ffi::{CStr, c_void};
use std::ptr::{self, NonNull};
use std::time::Duration;

use gpui::{
    App, AsyncApp, Bounds, Context, Entity, NativeView, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_core_foundation::CGPoint;
use objc2_foundation::NSString;

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

/// Local content only: the check makes no network requests. The page reports its
/// own size in its title.
const PAGE: &CStr = cr#"<!doctype html>
<html><head><title>loading</title></head>
<body style="font: 15px -apple-system; margin: 24px">
  <p>A page inside a GPUI window.</p>
  <p><input placeholder="Type here" size="30"></p>
  <script>
    const report = () => { document.title = "vyne " + innerWidth + "x" + innerHeight; };
    addEventListener("resize", report);
    report();
  </script>
</body></html>"#;

/// The panel drawn over the page, in window coordinates.
const PANEL: (f32, f32, f32, f32) = (350., 150., 300., 120.);

struct Browser {
    web: Option<NativeView>,
    sidebar: f32,
    show_page: bool,
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (x, y, w, h) = PANEL;
        div()
            .size_full()
            .flex()
            .bg(rgb(0x202428))
            .text_color(rgb(0xdddddd))
            .child(div().w(px(self.sidebar)).p_2().child("A GPUI split"))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .children(self.web.clone().filter(|_| self.show_page)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .p_2()
                    .bg(rgb(0x5a3fc0))
                    .occlude()
                    .child("A GPUI panel over the page"),
            )
    }
}

async fn pause(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn title(web: &AnyObject) -> String {
    // SAFETY: `title` is a nullable `NSString` property of `WKWebView`.
    let title: Option<Retained<NSString>> = unsafe { msg_send![web, title] };
    title.map(|t| t.to_string()).unwrap_or_default()
}

/// Whether a mouse event at this window position would reach the web view.
fn reaches_page(web: &AnyObject, x: f64, y: f64) -> bool {
    // SAFETY: The web view is attached to a live window, on the main thread.
    unsafe {
        let window: *mut AnyObject = msg_send![web, window];
        let content: *mut AnyObject = msg_send![window, contentView];
        let bounds: objc2_core_foundation::CGRect = msg_send![content, bounds];
        let flipped: Bool = msg_send![content, isFlipped];
        let y = if flipped.as_bool() {
            y
        } else {
            bounds.size.height - y
        };
        let superview: *mut AnyObject = msg_send![content, superview];
        let point: CGPoint =
            msg_send![content, convertPoint: CGPoint::new(x, y), toView: superview];
        let hit: *mut AnyObject = msg_send![content, hitTest: point];
        if hit.is_null() {
            return false;
        }
        let inside: Bool = msg_send![hit, isDescendantOf: web];
        inside.as_bool()
    }
}

async fn run_checks(web: Retained<AnyObject>, browser: Entity<Browser>, cx: &mut AsyncApp) {
    let mut failures = 0;
    let mut expect = |label: &str, ok: bool, detail: String| {
        println!("  {} {label}: {detail}", if ok { "ok  " } else { "FAIL" });
        failures += usize::from(!ok);
    };
    let width = |t: &str| {
        t.strip_prefix("vyne ")
            .and_then(|s| s.split('x').next())
            .and_then(|s| s.parse::<i64>().ok())
    };

    pause(cx, 2_000).await;
    let first = title(&web);
    expect(
        "page loads and runs JavaScript",
        width(&first).is_some(),
        first.clone(),
    );

    cx.update(|cx| {
        browser.update(cx, |b, cx| {
            b.sidebar = 300.;
            cx.notify();
        })
    });
    pause(cx, 800).await;
    let second = title(&web);
    expect(
        "page follows the split's size",
        width(&first)
            .zip(width(&second))
            .is_some_and(|(a, b)| a - b == 100),
        format!("{first} then {second} after the sidebar grew by 100"),
    );

    let (x, y, w, h) = PANEL;
    let exposed = reaches_page(&web, f64::from(x + w / 2.), f64::from(y + h + 100.));
    expect(
        "mouse input reaches the exposed page",
        exposed,
        exposed.to_string(),
    );
    let covered = reaches_page(&web, f64::from(x + w / 2.), f64::from(y + h / 2.));
    expect(
        "the GPUI panel takes mouse input over the page",
        !covered,
        format!("reaches page={covered}"),
    );
    let sidebar = reaches_page(&web, 50., 500.);
    expect(
        "mouse input outside the split stays in GPUI",
        !sidebar,
        format!("reaches page={sidebar}"),
    );

    cx.update(|cx| {
        browser.update(cx, |b, cx| {
            b.show_page = false;
            cx.notify();
        })
    });
    pause(cx, 500).await;
    // SAFETY: The web view is live, on the main thread.
    let hidden: Bool = unsafe { msg_send![&*web, isHiddenOrHasHiddenAncestor] };
    expect(
        "page is hidden when its element is not painted",
        hidden.as_bool(),
        hidden.as_bool().to_string(),
    );

    cx.update(|cx| {
        browser.update(cx, |b, cx| {
            b.web = None;
            cx.notify();
        })
    });
    pause(cx, 500).await;
    // SAFETY: As above.
    let window: *mut AnyObject = unsafe { msg_send![&*web, window] };
    expect(
        "dropping the handle detaches the page",
        window.is_null(),
        format!("detached={}", window.is_null()),
    );

    println!("browser checks: {failures} failures");
}

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    gpui_platform::application().run(move |cx: &mut App| {
        // SAFETY: `WKWebView` is a class in the linked framework; this is the main thread.
        let web: Retained<AnyObject> = unsafe {
            let allocated: Allocated<AnyObject> = msg_send![class!(WKWebView), alloc];
            let web: Retained<AnyObject> = msg_send![allocated, init];
            let html: Retained<NSString> =
                msg_send![class!(NSString), stringWithUTF8String: PAGE.as_ptr()];
            let _: *mut AnyObject =
                msg_send![&*web, loadHTMLString: &*html, baseURL: ptr::null::<AnyObject>()];
            web
        };
        let bounds = Bounds::centered(None, size(px(900.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // The automated check must not take the keyboard from whoever is typing.
            focus: !check,
            ..Default::default()
        };
        let mut browser = None;
        cx.open_window(options, |window, cx| {
            // SAFETY: The pointer is a live web view that is in no view hierarchy,
            // and nothing else changes its frame or superview afterwards.
            let view =
                unsafe { NativeView::new(NonNull::from(&*web).cast::<c_void>(), window, cx) }
                    .expect("this platform cannot show native views");
            let root = cx.new(|_| Browser {
                web: Some(view),
                sidebar: 200.,
                show_page: true,
            });
            browser = Some(root.clone());
            root
        })
        .expect("opening the window");
        if !check {
            cx.activate(true);
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        if check {
            let browser = browser.expect("root view");
            cx.spawn(async move |cx| {
                run_checks(web, browser, cx).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
}
