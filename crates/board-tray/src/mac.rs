//! The macOS tray: a status item in the menu bar, with a menu.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use board_ipc::Status;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};

use crate::{Actions, summary};

/// How often the menu is brought up to date, and how often the engine is asked.
const REFRESH: Duration = Duration::from_millis(500);
const ASKING: Duration = Duration::from_secs(2);

/// A filled circle, drawn as a template image so that the menu bar colours it.
fn icon() -> Result<Icon, String> {
    const SIZE: u32 = 44;
    let middle = (SIZE as f32 - 1.0) / 2.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let distance = ((x as f32 - middle).powi(2) + (y as f32 - middle).powi(2)).sqrt();
            // Edge softened over a pixel.
            let alpha = (middle * 0.78 - distance + 0.5).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[0, 0, 0, (alpha * 255.0) as u8]);
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|error| error.to_string())
}

pub fn run(mut actions: Actions) -> Result<(), String> {
    let mut event_loop = EventLoopBuilder::new().build();
    // No Dock icon and no menu of its own: a menu-bar item only.
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    let latest: Arc<Mutex<Option<Status>>> = Arc::new(Mutex::new(None));
    let asking = Arc::clone(&latest);
    let ask = actions.status;
    thread::Builder::new()
        .name("board-tray-status".to_owned())
        .spawn(move || {
            loop {
                let said = ask();
                *asking.lock().unwrap_or_else(PoisonError::into_inner) = said;
                thread::sleep(ASKING);
            }
        })
        .map_err(|error| error.to_string())?;

    let sessions = MenuItem::new("Starting", false, None);
    let needs_you = MenuItem::new("Needs You: -", false, None);
    let open = MenuItem::new("Open Board", true, None);
    let pause = CheckMenuItem::new("Pause sync", true, false, None);
    let quit = MenuItem::new("Quit Vyne Engine", true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &sessions,
        &needs_you,
        &PredefinedMenuItem::separator(),
        &open,
        &pause,
        &PredefinedMenuItem::separator(),
        &quit,
    ])
    .map_err(|error| error.to_string())?;
    let icon = icon()?;
    let mut tray = None;
    // What the menu and the number were last made to say. Setting the title wakes the
    // loop, so setting it on every pass would never let the loop sleep.
    let mut shown: Option<Option<Status>> = None;

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + REFRESH);
        // The status item is made once the loop runs, on the main thread.
        if matches!(event, Event::NewEvents(StartCause::Init)) {
            tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu.clone()))
                .with_tooltip("Vyne Board")
                .with_icon_templated(icon.clone())
                .build()
                .map_err(|error| eprintln!("vyne: no tray icon: {error}"))
                .ok();
        }
        // Opening Vyne while only the engine runs asks the engine to reopen, since macOS
        // takes it for the app; it has no window of its own, so it opens the editor's.
        if matches!(event, Event::Reopen { .. }) {
            (actions.open_editor)();
        }
        let status = latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if shown.as_ref() != Some(&status) {
            let (first, second) = summary(status.as_ref());
            sessions.set_text(first);
            needs_you.set_text(second);
            if let Some(status) = &status {
                pause.set_checked(status.paused);
                if let Some(tray) = &tray {
                    // The number beside the icon is the sessions; nothing when there are none.
                    tray.set_title((status.sessions > 0).then(|| status.sessions.to_string()));
                }
            }
            shown = Some(status);
        }
        while let Ok(clicked) = MenuEvent::receiver().try_recv() {
            if clicked.id == open.id() {
                (actions.open_board)();
            } else if clicked.id == pause.id() {
                // The check box has already flipped itself.
                (actions.pause)(pause.is_checked());
                // What the engine says goes back over it, changed or not.
                shown = None;
            } else if clicked.id == quit.id() {
                (actions.quit)();
                *flow = ControlFlow::Exit;
            }
        }
    })
}
