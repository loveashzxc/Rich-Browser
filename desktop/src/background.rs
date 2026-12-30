//! Keeping the browser running after its window is closed: the window hides,
//! an icon stands in the notification area, and only "Quit Completely" (or
//! Windows ending the session) closes it. Without that icon the close button
//! quits as before, so there is never a process a person cannot reach.
//! Windows only.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::Manager;

use super::*;

const TRAY: &str = "background";
const HINT_SEEN: &str = "app.background-hint";

static ENABLED: AtomicBool = AtomicBool::new(true);
static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Set for a launch at login until its window would first have been shown.
static QUIETLY: AtomicBool = AtomicBool::new(false);
static ASKING: AtomicBool = AtomicBool::new(false);

pub(crate) fn hidden() -> bool {
    HIDDEN.load(Ordering::Acquire)
}

pub(crate) fn follow_preference(key: &str, value: &str) {
    if key == "app.background" {
        ENABLED.store(value != "false", Ordering::Release);
    }
}

fn hides(enabled: bool, tray: bool, closing: bool) -> bool {
    enabled && tray && !closing
}

/// Whether a window at `position` of `size` shows too little of its top edge
/// on any monitor to be taken hold of, as after one was unplugged.
fn off_screen(position: (i32, i32), size: (u32, u32), monitors: &[(i32, i32, u32, u32)]) -> bool {
    const GRIP: i64 = 80;
    let (left, top) = (i64::from(position.0), i64::from(position.1));
    let right = left + i64::from(size.0);
    !monitors.iter().any(|&(x, y, width, height)| {
        let (x, y) = (i64::from(x), i64::from(y));
        let shown = right.min(x + i64::from(width)) - left.max(x);
        shown >= GRIP && top >= y - GRIP / 2 && top <= y + i64::from(height) - GRIP / 2
    })
}

#[cfg(target_os = "windows")]
pub(crate) fn install(app: &tauri::AppHandle, stored: Option<&str>) {
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    follow_preference("app.background", stored.unwrap_or("true"));
    login_item::follow_launch();
    let Some(icon) = app.default_window_icon().cloned() else {
        return;
    };
    let built = menu(app).and_then(|menu| {
        TrayIconBuilder::with_id(TRAY)
            .icon(icon)
            .tooltip("Rich Browser")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id().0.as_str() {
                "tray.open" => external_links::bring_forward(app),
                "tray.new-tab" => run(app, "tab.new"),
                "tray.private" => run(app, "window.newPrivate"),
                "tray.quit" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    external_links::bring_forward(tray.app_handle());
                }
            })
            .build(app)
    });
    QUIETLY.store(
        std::env::args().any(|argument| argument == login_item::BACKGROUND_ARGUMENT),
        Ordering::Release,
    );
    if built.is_err() {
        write_diagnostic(format_args!(
            "background: the notification area icon could not be created"
        ));
    }
}

#[cfg(target_os = "windows")]
fn menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};

    let item = |id: &str, label: String| MenuItemBuilder::with_id(id, label).build(app);
    MenuBuilder::new(app)
        .item(&item("tray.open", menu_text::label("Open Rich Browser"))?)
        .item(&item("tray.new-tab", menu_text::label("New Tab"))?)
        .item(&item(
            "tray.private",
            menu_text::label("New Private Window"),
        )?)
        .separator()
        .item(&item("tray.quit", menu_text::label("Quit Completely"))?)
        .build()
}

/// Puts the icon's menu into the language now shown.
pub(crate) fn translate(app: &tauri::AppHandle) {
    #[cfg(target_os = "windows")]
    if let Some(tray) = app.tray_by_id(TRAY) {
        if let Ok(menu) = menu(app) {
            let _ = tray.set_menu(Some(menu));
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app;
}

#[cfg(target_os = "windows")]
fn run(app: &tauri::AppHandle, command: &str) {
    external_links::bring_forward(app);
    let _ = execute_command(app, command);
}

/// The icon Windows actually shows. Its registration can fail silently, and
/// then there would be no way back to a hidden window.
fn tray_shown(app: &tauri::AppHandle) -> bool {
    #[cfg(target_os = "windows")]
    return app
        .tray_by_id(TRAY)
        .is_some_and(|tray| matches!(tray.rect(), Ok(Some(_))));
    #[allow(unreachable_code)]
    {
        let _ = (app, TRAY);
        false
    }
}

/// The close button and Alt+F4. False leaves the caller to close as before.
pub(crate) fn close_requested(app: &tauri::AppHandle) -> bool {
    if !hides(
        ENABLED.load(Ordering::Acquire),
        tray_shown(app),
        shutdown_started(app),
    ) || app.try_state::<Handle>().is_none()
    {
        return false;
    }
    if ASKING.load(Ordering::Acquire) {
        return true;
    }
    if app_setting(HINT_SEEN).is_some() {
        enter(app, false);
        return true;
    }
    // The first time only. The person has just clicked this window, so the
    // question takes no focus from anything else.
    ask(
        app,
        menu_text::message(
            "native_background_message",
            "Rich Browser stays running next to the clock, so it opens at once. Private tabs close.",
        ),
        menu_text::label("Got It"),
        |app| {
            remember_hint();
            enter(&app, false);
        },
    );
    true
}

fn remember_hint() {
    if let Some(store) = APP_STORE.get() {
        let store = store.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _ = store.set_app_setting(HINT_SEEN.into(), "seen".into());
        });
    }
}

fn enter(app: &tauri::AppHandle, keep_capture: bool) {
    let Some(shell) = app.try_state::<Handle>() else {
        return;
    };
    let answered = app.clone();
    shell.dispatch(Command::EnterBackground {
        keep_capture,
        reply: zephium_app::BackgroundReply::new(move |capturing| {
            let app = answered.clone();
            let _ = answered.run_on_main_thread(move || {
                if capturing {
                    ask(
                        &app,
                        menu_text::message(
                            "native_background_capture",
                            "A page is using your camera or microphone. Keep it running in the background?",
                        ),
                        menu_text::label("Keep Running"),
                        |app| enter(&app, true),
                    );
                } else {
                    hide(&app);
                }
            });
        }),
    });
}

/// One question with three answers: go on, quit, or (also Escape) stay.
fn ask(
    app: &tauri::AppHandle,
    message: String,
    go_on: String,
    then: impl FnOnce(tauri::AppHandle) + Send + 'static,
) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};

    ASKING.store(true, Ordering::Release);
    let quit = menu_text::label("Quit Completely");
    let mut dialog = app
        .dialog()
        .message(message)
        .title(menu_text::label("Rich Browser runs in the background"))
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            go_on.clone(),
            quit.clone(),
            menu_text::label("Cancel"),
        ));
    if let Some(window) = crate::secondary_windows::front(app) {
        dialog = dialog.parent(&window);
    }
    let app = app.clone();
    dialog.show_with_result(move |answer| {
        ASKING.store(false, Ordering::Release);
        match answer {
            MessageDialogResult::Yes => then(app),
            MessageDialogResult::Custom(chosen) if chosen == go_on => then(app),
            MessageDialogResult::No => app.exit(0),
            MessageDialogResult::Custom(chosen) if chosen == quit => app.exit(0),
            _ => {}
        }
    });
}

/// Whether the window that is ready to be shown waits next to the clock
/// instead, as after a launch at login. Without the setting or the icon it is
/// shown as usual.
pub(crate) fn stay_hidden(window: &tauri::WebviewWindow) -> bool {
    let app = window.app_handle();
    if !QUIETLY.swap(false, Ordering::AcqRel)
        || !hides(
            ENABLED.load(Ordering::Acquire),
            tray_shown(app),
            shutdown_started(app),
        )
    {
        return false;
    }
    // Nothing is open to close or capturing yet; the shell only has to know
    // that the window is away, so that pages may sleep.
    if let Some(shell) = app.try_state::<Handle>() {
        shell.dispatch(Command::EnterBackground {
            keep_capture: true,
            reply: zephium_app::BackgroundReply::new(|_| {}),
        });
    }
    rest(window);
    true
}

fn rest(window: &tauri::WebviewWindow) {
    HIDDEN.store(true, Ordering::Release);
    #[cfg(target_os = "windows")]
    platform::imp::set_chrome_minimized(window, true);
    if let Some(shell) = crate::caller::shell_for(window.app_handle(), window.label()) {
        shell.dispatch(Command::SetWindowVisible(false));
    }
}

fn hide(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    if shutdown_started(app) || window.hide().is_err() {
        return;
    }
    chrome_menu::cancel(app);
    voice::window_blurred(app);
    #[cfg(all(windows, feature = "work-product"))]
    if let Ok(handle) = window.hwnd() {
        passwords::page::window_left(handle.0 as isize);
    }
    // Hidden chrome drops a revealed password and rests its own memory.
    rest(&window);
}

/// Called before the main window is brought forward, whatever asked for it.
pub(crate) fn shown(window: &tauri::WebviewWindow) {
    // Asked for before a quiet launch was ready: it shows as usual.
    QUIETLY.store(false, Ordering::Release);
    if !HIDDEN.swap(false, Ordering::AcqRel) {
        return;
    }
    // The first showing also applies a remembered maximized state.
    #[cfg(target_os = "windows")]
    let _ = window_frame::show(window);
    #[cfg(not(target_os = "windows"))]
    let _ = window.show();
    if let (Ok(position), Ok(size), Ok(monitors)) = (
        window.outer_position(),
        window.outer_size(),
        window.available_monitors(),
    ) {
        let areas: Vec<_> = monitors
            .iter()
            .map(|monitor| {
                let (at, size) = (monitor.position(), monitor.size());
                (at.x, at.y, size.width, size.height)
            })
            .collect();
        if !window.is_maximized().unwrap_or(false)
            && off_screen((position.x, position.y), (size.width, size.height), &areas)
        {
            let _ = window.center();
        }
    }
    #[cfg(target_os = "windows")]
    platform::imp::set_chrome_minimized(window, false);
    if let Some(shell) = crate::caller::shell_for(window.app_handle(), window.label()) {
        shell.dispatch(Command::SetWindowVisible(true));
        if let Some(size) = platform::imp::content_size(window) {
            shell.dispatch(Command::SetWindowSize(size));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{hides, off_screen};

    #[test]
    fn a_quiet_launch_enters_the_background_too() {
        let source = include_str!("background.rs").replace("\r\n", "\n");
        let quiet = source
            .split("fn stay_hidden(")
            .nth(1)
            .and_then(|tail| tail.split("\nfn rest(").next())
            .unwrap();
        assert!(quiet.contains("Command::EnterBackground"));
    }

    #[test]
    fn focus_does_not_wake_a_window_resting_in_the_background() {
        let source = include_str!("lib.rs").replace("\r\n", "\n");
        let events = source
            .split("fn browser_window_event(")
            .nth(1)
            .and_then(|tail| tail.split("\nfn finish_browser_setup(").next())
            .unwrap();
        let first = events
            .split("WindowEvent::Focused(true)")
            .nth(1)
            .and_then(|arm| arm.split("=>").next())
            .unwrap();
        assert!(first.contains("background::hidden()"));
    }

    #[test]
    fn the_window_hides_only_with_the_setting_an_icon_and_no_shutdown() {
        assert!(hides(true, true, false));
        assert!(!hides(false, true, false), "turned off");
        assert!(!hides(true, false, false), "no icon to come back through");
        assert!(!hides(true, true, true), "Windows is ending the session");
    }

    #[test]
    fn a_window_left_on_an_unplugged_monitor_is_found_off_screen() {
        let one = [(0, 0, 1920, 1080)];
        assert!(!off_screen((100, 100), (1200, 800), &one));
        assert!(!off_screen((-7, -7), (1200, 800), &one), "snapped border");
        assert!(off_screen((2400, 100), (1200, 800), &one));
        assert!(off_screen((-1900, 100), (1200, 800), &one));
        assert!(off_screen((100, 2000), (1200, 800), &one));
        let two = [(0, 0, 1920, 1080), (1920, 0, 1920, 1080)];
        assert!(!off_screen((2400, 100), (1200, 800), &two));
    }
}
