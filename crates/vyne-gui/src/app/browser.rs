//! Web pages in the window: a `browser` element of a surface is a `WKWebView` made by
//! `wry` and placed by GPUI as a native view, so that what GPUI draws later (popups, the
//! command menu) covers it. The server holds only the address; the page lives here. What
//! a page says is sent to the server as events, which only a handler a script names
//! receives. This is the one module that may use `unsafe`, once: see
//! `docs/decisions/0005-embedded-browser.md`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ptr::NonNull;
use std::rc::Rc;

use futures::channel::mpsc::UnboundedSender;
use gpui::{App, NativeView, Window};
use vyne_protocol::{Element, Node, Surface, Value};
use wry::{NewWindowResponse, WebView, WebViewBuilder, WebViewExtMacOS};

/// What a page did: which element of which surface, the event's name and its value.
pub(super) struct Posted {
    pub surface: u64,
    pub element: u64,
    pub event: &'static str,
    pub value: String,
}

/// Lets the page post text to the script that shows it: `window.vyne.postMessage(text)`.
const SCRIPT: &str =
    r#"window.vyne = { postMessage: (text) => window.ipc.postMessage(String(text)) };"#;

/// Added to [`SCRIPT`] where the element names `on-link`: stops a click or a right click on
/// a web link (Enter on a link is a click too) so that Vyne asks where to open it, as it does for
/// links elsewhere. A link is told with [`LINK`] before it; a page could send that itself,
/// which only asks the same question. Without `on-link` a link is followed in the page.
const LINKS: &str = r#"
const ask = (event) => {
  const link = event.target instanceof Element && event.target.closest("a[href]");
  if (!link || event.defaultPrevented || (event.type === "click" && event.button !== 0)) return;
  const href = link.href;
  if (!/^https?:\/\//.test(href)) return;
  event.preventDefault();
  window.ipc.postMessage("\uE000link:" + href);
};
document.addEventListener("click", ask, true);
document.addEventListener("contextmenu", ask, true);"#;

/// What starts a message from [`LINKS`] that a link was chosen: a character of private
/// use, as the channel cuts a message at a NUL.
const LINK: &str = "\u{E000}link:";

/// Added to every page: once the web view has the keyboard, AppKit gives it keys that GPUI
/// never sees, so the keys the editor needs (Control and Option chords, and Escape unless
/// the page is being typed in) are kept from the page and sent, as [`KEY`], with the
/// modifiers as four 0s and 1s, `code` and `key`. Command's keys, which the page and the
/// system have, and plain typing are left alone.
const KEYS: &str = r#"
document.addEventListener("keydown", (event) => {
  if (event.isComposing || event.metaKey || ["Control", "Alt", "Shift", "Meta"].includes(event.key)) return;
  const target = event.target;
  const typing = target instanceof Element &&
    (target.isContentEditable || !!target.closest("input, textarea, select"));
  if (!(event.ctrlKey || event.altKey || (event.key === "Escape" && !typing))) return;
  event.preventDefault();
  event.stopPropagation();
  const flags = [event.ctrlKey, event.altKey, event.shiftKey, event.metaKey].map((on) => (on ? "1" : "0")).join("");
  window.ipc.postMessage("\uE001key:" + flags + ":" + event.code + ":" + event.key);
}, true);"#;

/// What starts a message from [`KEYS`]: a character of private use, as the channel cuts a
/// message at a NUL.
const KEY: &str = "\u{E001}key:";

struct Page {
    view: NativeView,
    /// Kept alive: it owns the web view and its handlers.
    web: WebView,
    /// The last address the element asked for, so that a redraw does not ask again.
    asked: String,
    /// Where the page is, as it last said. A page that is already there is not sent.
    at: Rc<RefCell<String>>,
    /// The serial of the last script run, so that a redraw never runs one twice.
    serial: Option<i64>,
}

pub(super) struct Pages {
    pages: HashMap<(u64, u64), Page>,
    tell: UnboundedSender<Posted>,
}

fn text<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    match node.attributes.get(name) {
        Some(Value::Text(text)) => Some(text),
        _ => None,
    }
}

fn number(node: &Node, name: &str) -> Option<i64> {
    match node.attributes.get(name) {
        Some(Value::Integer(number)) => Some(*number),
        _ => None,
    }
}

fn find(node: &Node, surface: u64, found: &mut Vec<(u64, u64, Node)>) {
    if node.kind == "browser"
        && let Some(element) = number(node, "id")
    {
        found.push((surface, element as u64, node.clone()));
    }
    for child in &node.children {
        if let Element::Node(child) = child {
            find(child, surface, found);
        }
    }
}

/// Pages the browser may be sent to: nothing that reads files or runs a program.
fn browsable(address: &str) -> bool {
    address == "about:blank" || address.starts_with("https://") || address.starts_with("http://")
}

/// The window that shows a surface, found in the server's view.
pub(super) fn window_showing(root: &Element, surface: u64) -> Option<u64> {
    match root {
        Element::Window(window) => (window.surface == Some(surface)).then_some(window.id),
        Element::Node(node) => node
            .children
            .iter()
            .find_map(|child| window_showing(child, surface)),
    }
}

impl Pages {
    pub(super) fn new(tell: UnboundedSender<Posted>) -> Self {
        Self {
            pages: HashMap::new(),
            tell,
        }
    }

    /// The page of an element, to put in the window where the element is.
    pub(super) fn view(&self, surface: u64, element: u64) -> Option<NativeView> {
        self.pages
            .get(&(surface, element))
            .map(|page| page.view.clone())
    }

    /// Takes the keyboard from a page, back to the window, so that what follows a key
    /// the page gave up (the rest of a chord) goes to the editor.
    pub(super) fn give_back_keyboard(&self, surface: u64, element: u64) {
        if let Some(page) = self.pages.get(&(surface, element)) {
            let _ = page.web.focus_parent();
        }
    }

    /// Makes the pages those the surfaces ask for: new ones made, those gone dropped, an
    /// address changed gone to once, and a script run once for each serial.
    pub(super) fn sync(
        &mut self,
        surfaces: &BTreeMap<u64, Surface>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut wanted = Vec::new();
        for surface in surfaces.values() {
            find(&surface.root, surface.id, &mut wanted);
        }
        self.pages.retain(|key, _| {
            wanted
                .iter()
                .any(|(surface, element, _)| (*surface, *element) == *key)
        });
        for (surface, element, node) in wanted {
            let address = text(&node, "url").unwrap_or("about:blank");
            if !self.pages.contains_key(&(surface, element)) {
                let links = text(&node, "on-link").is_some();
                match self.make(surface, element, address, links, window, cx) {
                    Ok(page) => {
                        self.pages.insert((surface, element), page);
                    }
                    Err(why) => eprintln!("vyne-gui: cannot make a web page: {why}"),
                }
            }
            let Some(page) = self.pages.get_mut(&(surface, element)) else {
                continue;
            };
            if page.asked != address {
                page.asked = address.to_owned();
                if browsable(address) && *page.at.borrow() != address {
                    let _ = page.web.load_url(address);
                }
            }
            let serial = number(&node, "serial");
            if serial != page.serial {
                page.serial = serial;
                if let Some(script) = text(&node, "script").filter(|script| !script.is_empty()) {
                    let _ = page.web.evaluate_script(script);
                }
            }
        }
    }

    fn make(
        &self,
        surface: u64,
        element: u64,
        address: &str,
        stops_links: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Page, String> {
        let post = move |tell: &UnboundedSender<Posted>, event: &'static str, value: String| {
            let _ = tell.unbounded_send(Posted {
                surface,
                element,
                event,
                value,
            });
        };
        let at = Rc::new(RefCell::new(String::new()));
        let (messages, navigations, titles, links) = (
            self.tell.clone(),
            self.tell.clone(),
            self.tell.clone(),
            self.tell.clone(),
        );
        let seen = at.clone();
        let web = WebViewBuilder::new()
            .with_url(if browsable(address) {
                address
            } else {
                "about:blank"
            })
            .with_initialization_script(&if stops_links {
                format!("{SCRIPT}{KEYS}{LINKS}")
            } else {
                format!("{SCRIPT}{KEYS}")
            })
            .with_ipc_handler(move |request| {
                let body = request.into_body();
                if let Some(address) = body.strip_prefix(LINK) {
                    post(&messages, "link", address.to_owned());
                } else if let Some(key) = body.strip_prefix(KEY) {
                    post(&messages, "key", key.to_owned());
                } else {
                    post(&messages, "message", body);
                }
            })
            .with_navigation_handler(move |address| {
                if !browsable(&address) {
                    return false;
                }
                *seen.borrow_mut() = address.clone();
                post(&navigations, "navigated", address);
                true
            })
            .with_document_title_changed_handler(move |title| post(&titles, "title", title))
            .with_new_window_req_handler(move |address, _| {
                post(&links, "link", address);
                NewWindowResponse::Deny
            })
            .build_as_child(&*window)
            .map_err(|error| error.to_string())?;
        // It was added to the window's own view; GPUI places it from here.
        web.webview().removeFromSuperview();
        let view = attach(&web, window, cx)?;
        Ok(Page {
            view,
            web,
            asked: address.to_owned(),
            at,
            serial: None,
        })
    }
}

/// Hands the web view to GPUI, which sizes it with the element it is in and draws what
/// comes after it over it.
#[allow(unsafe_code)]
fn attach(web: &WebView, window: &mut Window, cx: &mut App) -> Result<NativeView, String> {
    let handle = web.webview();
    let pointer = NonNull::from(&*handle).cast::<std::ffi::c_void>();
    // SAFETY: the pointer is a live `WKWebView`, which `web` keeps alive for as long as
    // the page is kept; it was taken out of every view above, and nothing else changes
    // its frame or its parent afterwards. This is on the main thread, in a render.
    unsafe { NativeView::new(pointer, window, cx) }.map_err(|error| error.to_string())
}
