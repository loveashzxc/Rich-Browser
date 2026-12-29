//! Browser windows after the first. Each is another view of the same shell:
//! the main window's privileged settings and browser process, its own chrome
//! and its own native stage for pages. The first window stays the browser's
//! own; it is never destroyed while another remains.

#[cfg(all(windows, feature = "work-product"))]
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
#[cfg(all(windows, feature = "work-product"))]
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};
use zephium_core::ids::WindowId;
use zephium_core::windows::FIRST_WINDOW;
#[cfg(all(windows, feature = "work-product"))]
use zephium_ipc::ItemsState;
use zephium_ipc::WindowEntry;

use crate::MAIN_LABEL;

const PREFIX: &str = "window-";

/// The window last given the keyboard, where native menus and dialogs go.
static FRONT: AtomicU64 = AtomicU64::new(FIRST_WINDOW);

pub(crate) fn label(window: WindowId) -> String {
    if window == FIRST_WINDOW {
        MAIN_LABEL.into()
    } else {
        format!("{PREFIX}{window}")
    }
}

/// The browser window `label` names, only in the exact form made here.
pub(crate) fn window_id(label: &str) -> Option<WindowId> {
    if label == MAIN_LABEL {
        return Some(FIRST_WINDOW);
    }
    let id: WindowId = label.strip_prefix(PREFIX)?.parse().ok()?;
    (id != FIRST_WINDOW && self::label(id) == label).then_some(id)
}

/// A private page moves nowhere, and no page changes profile.
fn targets(listed: &[WindowEntry], from: Option<WindowId>) -> (bool, Vec<(WindowId, String)>) {
    let Some(own) = listed
        .iter()
        .find(|window| Some(window.id) == from && !window.private)
    else {
        return (true, Vec::new());
    };
    let others = listed
        .iter()
        .filter(|window| window.id != own.id && window.profile == own.profile)
        .map(|window| (window.id, short(&window.title)))
        .collect();
    (own.tabs < 2, others)
}

/// A title as a menu row can carry it.
fn short(title: &str) -> String {
    let title = title.trim();
    // A blank tab's title is the engine's own word for it.
    let title = if title.is_empty() || title == "New Tab" {
        crate::menu_text::label("New Tab")
    } else {
        title.to_owned()
    };
    let mut shown: String = title.chars().filter(|c| !c.is_control()).take(48).collect();
    if shown.chars().count() < title.chars().count() {
        shown.push('…');
    }
    // A bare `&` would become a Windows mnemonic.
    shown.replace('&', "&&")
}

pub(crate) fn is_browser(label: &str) -> bool {
    window_id(label).is_some()
}

pub(crate) fn focused(label: &str) {
    if let Some(window) = window_id(label) {
        FRONT.store(window, Ordering::Release);
    }
}

pub(crate) fn front_label(app: &AppHandle) -> String {
    let front = label(FRONT.load(Ordering::Acquire));
    if app.get_webview_window(&front).is_some() {
        front
    } else {
        MAIN_LABEL.into()
    }
}

pub(crate) fn front(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(&front_label(app))
}

/// The window whose menu is, or was last, open. A choice made in it acts
/// there even if another window has come forward since.
static MENU: AtomicU64 = AtomicU64::new(FIRST_WINDOW);

pub(crate) fn menu_opened(label: &str) {
    if let Some(window) = window_id(label) {
        MENU.store(window, Ordering::Release);
    }
}

pub(crate) fn menu_label(app: &AppHandle) -> String {
    let menu = label(MENU.load(Ordering::Acquire));
    if app.get_webview_window(&menu).is_some() {
        menu
    } else {
        MAIN_LABEL.into()
    }
}

/// The shell, speaking for the window the menu was opened in.
pub(crate) fn menu_shell(app: &AppHandle) -> Option<zephium_app::Handle> {
    crate::caller::shell_for(app, &menu_label(app))
}

pub(crate) fn all(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows()
        .into_values()
        .filter(|window| is_browser(window.label()))
        .collect()
}

/// What every window's chrome must hear, not only the one that acted. True
/// when the first window took it.
pub(crate) fn broadcast<T: Serialize>(app: &AppHandle, event: &str, payload: &T) -> bool {
    for window in all(app) {
        if window.label() != MAIN_LABEL {
            let _ = crate::try_emit_to_privileged(app, window.label(), event, payload);
        }
    }
    crate::try_emit_to_privileged(app, MAIN_LABEL, event, payload)
}

/// The tabs each window's chrome shows, by its label.
#[cfg(all(windows, feature = "work-product"))]
static SHOWN: Mutex<BTreeMap<String, Vec<String>>> = Mutex::new(BTreeMap::new());

#[cfg(all(windows, feature = "work-product"))]
pub(crate) fn shows(label: &str, state: &ItemsState) {
    let split = state.split_group.iter().flat_map(|group| &group.members);
    let tabs = split.chain(&state.active).cloned().collect();
    SHOWN
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(label.to_owned(), tabs);
}

#[cfg(all(windows, feature = "work-product"))]
fn showing<'a>(shown: &'a BTreeMap<String, Vec<String>>, tab: &str) -> Option<&'a str> {
    let holder = shown
        .iter()
        .find(|(_, tabs)| tabs.iter().any(|held| held == tab));
    holder.map(|(label, _)| label.as_str())
}

/// A password field only concerns the window currently showing its page.
/// Ignore late events while a tab is hidden or between windows.
#[cfg(all(windows, feature = "work-product"))]
pub(crate) fn tell_tab<T: Serialize>(app: &AppHandle, tab: &str, event: &str, payload: &T) {
    let holder = showing(
        &SHOWN.lock().unwrap_or_else(|error| error.into_inner()),
        tab,
    )
    .map(str::to_owned)
    .filter(|label| app.get_webview_window(label).is_some());
    if let Some(label) = holder {
        let _ = crate::try_emit_to_privileged(app, &label, event, payload);
    }
}

#[cfg(target_os = "windows")]
pub(crate) use native::{
    adopt, allowed, close, close_requested, install, move_targets, open, open_next_at, others_open,
    place_at, ready, reload, remember, takers,
};

#[cfg(target_os = "windows")]
mod native {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, MutexGuard};

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use tauri::{AppHandle, Manager, WebviewWindow};
    use zephium_app::{Command, Handle};
    use zephium_core::ids::WindowId;
    use zephium_core::windows::FIRST_WINDOW;
    use zephium_engine::WebviewEngine;
    use zephium_ipc::WindowEntry;

    use super::{label, window_id};
    use crate::{platform, resource_close, write_diagnostic, MAIN_LABEL};

    /// A chrome that keeps failing is left as it is rather than reloaded.
    const RELOADS: u8 = 3;

    struct Windows {
        browser_url: tauri::Url,
        data_directory: PathBuf,
        engine: Arc<WebviewEngine>,
        ready: Mutex<BTreeSet<WindowId>>,
        reloads: Mutex<BTreeMap<WindowId, u8>>,
        unsaved: Mutex<BTreeSet<WindowId>>,
        /// Opened from a maximized window, so maximized when first shown.
        fill: Mutex<BTreeSet<WindowId>>,
        /// Where a tab was just let go, for the window asked for there.
        next: Mutex<Option<(std::time::Instant, (i32, i32))>>,
        listed: Mutex<Vec<WindowEntry>>,
        /// Where each window stands, or is to be put back.
        frames: Mutex<BTreeMap<WindowId, String>>,
    }

    fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn install(
        app: &AppHandle,
        browser_url: tauri::Url,
        data_directory: PathBuf,
        engine: Arc<WebviewEngine>,
    ) {
        app.manage(Windows {
            browser_url,
            data_directory,
            engine,
            ready: Mutex::default(),
            reloads: Mutex::default(),
            unsaved: Mutex::default(),
            fill: Mutex::default(),
            next: Mutex::default(),
            listed: Mutex::default(),
            frames: Mutex::default(),
        });
    }

    pub(crate) fn remember(app: &AppHandle, list: Vec<WindowEntry>) {
        if let Some(windows) = app.try_state::<Windows>() {
            *held(&windows.listed) = list;
        }
    }

    /// For a tab of the window labelled `from`: whether it is that window's
    /// only one, and the other windows that could take it, by title.
    pub(crate) fn move_targets(app: &AppHandle, from: &str) -> (bool, Vec<(WindowId, String)>) {
        let listed = app
            .try_state::<Windows>()
            .map(|windows| held(&windows.listed).clone())
            .unwrap_or_default();
        super::targets(&listed, window_id(from))
    }

    /// Whether the window labelled `from` holds one tab, and the other windows
    /// that may take one of its tabs; None for a window whose tabs cannot
    /// leave it.
    pub(crate) fn takers(app: &AppHandle, from: &str) -> Option<(bool, Vec<String>)> {
        let listed = held(&app.try_state::<Windows>()?.listed).clone();
        let own = window_id(from)?;
        listed
            .iter()
            .any(|window| window.id == own && !window.private)
            .then(|| {
                let (alone, others) = super::targets(&listed, Some(own));
                let others = others.into_iter().map(|(id, _)| label(id)).collect();
                (alone, others)
            })
    }

    /// The window about to be opened as `id` goes where `frame` says.
    pub(crate) fn place_at(app: &AppHandle, id: WindowId, frame: String) {
        if let Some(windows) = app.try_state::<Windows>() {
            held(&windows.frames).insert(id, frame);
        }
    }

    fn keep_frame(window: &WebviewWindow, id: WindowId) {
        let app = window.app_handle();
        let Some(windows) = app.try_state::<Windows>() else {
            return;
        };
        // Not before it is up: what it passes through on the way is not its place.
        if crate::shutdown_started(app) || !held(&windows.ready).contains(&id) {
            return;
        }
        let previous = held(&windows.frames).get(&id).cloned();
        let Some(frame) = crate::window_frame::describe(window, previous.as_deref()) else {
            return;
        };
        if previous.as_ref() == Some(&frame) {
            return;
        }
        held(&windows.frames).insert(id, frame.clone());
        if let Some(shell) = shell(app) {
            shell
                .for_window(id)
                .dispatch(Command::SetWindowFrame(frame));
        }
    }

    /// The next window opens at this point of the desktop.
    pub(crate) fn open_next_at(app: &AppHandle, point: (i32, i32)) {
        if let Some(windows) = app.try_state::<Windows>() {
            *held(&windows.next) = Some((std::time::Instant::now(), point));
        }
    }

    /// Puts a window made for a dropped tab under the cursor, its tab strip
    /// near it, on that screen and inside it.
    fn place(
        window: &WebviewWindow,
        (x, y): (i32, i32),
        size: Option<(f64, f64)>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let monitor = window
            .monitor_from_point(f64::from(x), f64::from(y))?
            .ok_or("no screen holds the point")?;
        let work = monitor.work_area();
        let room = (
            work.position.x,
            work.position.y,
            work.size.width,
            work.size.height,
        );
        let (left, top, width, height) = placement((x, y), room, monitor.scale_factor(), size);
        // Moved first: the size is in the pixels of the screen it lands on.
        window.set_position(tauri::PhysicalPosition::new(left, top))?;
        window.set_size(tauri::PhysicalSize::new(width, height))?;
        Ok(())
    }

    /// Where a window for a tab let go at `at` goes on the screen whose free
    /// area is `room`: its tab strip near the cursor, all of it on that screen.
    /// `size` is the source window's, in logical pixels.
    fn placement(
        at: (i32, i32),
        room: (i32, i32, u32, u32),
        scale: f64,
        size: Option<(f64, f64)>,
    ) -> (i32, i32, u32, u32) {
        let (room_x, room_y) = (f64::from(room.0), f64::from(room.1));
        let (room_w, room_h) = (f64::from(room.2), f64::from(room.3));
        // A maximized window's tab opens a window most of the screen wide.
        let (width, height) = size.map_or((room_w * 0.75, room_h * 0.8), |(w, h)| {
            ((w * scale).min(room_w), (h * scale).min(room_h))
        });
        let left = (f64::from(at.0) - 70.0 * scale)
            .min(room_x + room_w - width)
            .max(room_x);
        let top = (f64::from(at.1) - 20.0 * scale)
            .min(room_y + room_h - height)
            .max(room_y);
        (left as i32, top as i32, width as u32, height as u32)
    }

    /// Whether a window besides the first is on screen.
    pub(crate) fn others_open(app: &AppHandle) -> bool {
        app.try_state::<Windows>()
            .is_some_and(|windows| !held(&windows.ready).is_empty())
    }

    fn shell(app: &AppHandle) -> Option<Handle> {
        app.try_state::<Handle>().map(|shell| shell.inner().clone())
    }

    fn failed(app: &AppHandle, id: WindowId) {
        // Told first: the native window's end must not read as a person
        // closing it, which would close its tabs.
        if let Some(shell) = shell(app) {
            let _ = shell.dispatch(Command::WindowFailed(id));
        }
        destroy(app, id);
    }

    /// The shell asked for a window. It hears back once the native window
    /// exists, or that there is none.
    pub(crate) fn open(app: &AppHandle, id: WindowId) {
        let target = app.clone();
        let _ = app.run_on_main_thread(move || {
            if crate::shutdown_started(&target) {
                return;
            }
            if let Err(error) = build(&target, id) {
                write_diagnostic(format_args!("window: could not open another: {error}"));
                failed(&target, id);
            }
        });
        let target = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(crate::UI_INITIALIZATION_TIMEOUT).await;
            let app = target.clone();
            let _ = target.run_on_main_thread(move || {
                let waiting = app.try_state::<Windows>().is_some_and(|windows| {
                    app.get_webview_window(&label(id)).is_some()
                        && !held(&windows.ready).contains(&id)
                });
                if waiting && !crate::shutdown_started(&app) {
                    write_diagnostic(format_args!("window: chrome was not ready in time"));
                    failed(&app, id);
                }
            });
        });
    }

    fn build(app: &AppHandle, id: WindowId) -> Result<(), Box<dyn std::error::Error>> {
        let windows = app
            .try_state::<Windows>()
            .ok_or("windows are unavailable")?;
        let mut config = app
            .config()
            .app
            .windows
            .first()
            .cloned()
            .ok_or("window configuration is missing")?;
        config.label = label(id);
        config.url =
            tauri::WebviewUrl::External(tauri::Url::parse(crate::PRIVILEGED_BOOTSTRAP_URL)?);
        let builder = tauri::WebviewWindowBuilder::from_config(app, &config)?
            .visible(false)
            .incognito(true)
            .devtools(cfg!(debug_assertions))
            .general_autofill_enabled(false)
            .initialization_script_for_all_frames(zephium_engine::PAGE_PRINT_DENY_SCRIPT)
            .decorations(false)
            .background_color(tauri::utils::config::Color(0, 0, 0, 0))
            .data_directory(windows.data_directory.clone())
            .additional_browser_args(crate::PRIVILEGED_WEBVIEW2_BROWSER_ARGS)
            .on_download(|_, _| false)
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .on_web_resource_request(|_, response| {
                crate::harden_privileged_headers(response.headers_mut());
            })
            .on_page_load(move |window, payload| {
                if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                    if let Some(shell) = shell(window.app_handle()) {
                        crate::reset_document_state(&shell.for_window(id));
                    }
                    crate::chrome_menu::reset(window.app_handle());
                }
            });
        // A tab let go a moment ago says where; a stale point says nothing.
        let dropped = held(&windows.next)
            .take()
            .filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(5))
            .map(|(_, point)| point);
        let mut size_there = None;
        // Beside the window it came from, a step down and across.
        let builder = match super::front(app) {
            Some(front) if dropped.is_some() => {
                if !front.is_maximized()? {
                    let size = front.inner_size()?.to_logical::<f64>(front.scale_factor()?);
                    size_there = Some((size.width, size.height));
                }
                builder
            }
            Some(front) => {
                let scale = front.scale_factor()?;
                let at = front.outer_position()?.to_logical::<f64>(scale);
                let size = front.inner_size()?.to_logical::<f64>(scale);
                // Read now: the new window takes the front before it is shown.
                if front.is_maximized()? {
                    held(&windows.fill).insert(id);
                }
                builder
                    .position(at.x + 32.0, at.y + 32.0)
                    .inner_size(size.width, size.height)
            }
            None => builder,
        };
        let window = builder.build()?;
        if let Some(point) = dropped {
            place(&window, point, size_there)?;
        }
        platform::imp::init_secondary(&window, &windows.data_directory)?;
        let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
            return Err("the window has no native parent".into());
        };
        let saved = held(&windows.frames).get(&id).cloned();
        if let Some(saved) = saved {
            let minimum = (
                config.min_width.unwrap_or(680.0),
                config.min_height.unwrap_or(480.0),
            );
            match crate::window_frame::reapply(&window, &saved, minimum) {
                Some(true) => held(&windows.fill).insert(id),
                _ => held(&windows.fill).remove(&id),
            };
        }
        windows.engine.attach_window(id, handle.hwnd.get());
        watch(app, &window, id, windows.engine.clone())?;
        crate::refresh_native_materials(app);
        // The shell knows the window before its chrome loads, so what the
        // chrome asks while starting is answered like any window's.
        if let Some(shell) = shell(app) {
            shell.dispatch(Command::WindowReady(id));
        }
        window.navigate(windows.browser_url.clone())?;
        Ok(())
    }

    fn watch(
        app: &AppHandle,
        window: &WebviewWindow,
        id: WindowId,
        engine: Arc<WebviewEngine>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let shell = shell(app).ok_or("the shell is unavailable")?.for_window(id);
        let owned = window.clone();
        window.on_window_event(move |event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                close_requested(&owned);
            }
            tauri::WindowEvent::Destroyed => {
                platform::imp::unwatch_middle_clicks(&owned);
                platform::imp::remove_privileged_version_observer(owned.label());
                if !crate::shutdown_started(owned.app_handle()) {
                    // Gone without being asked to: its tabs close with it.
                    let _ = shell.dispatch(Command::CloseWindow);
                }
            }
            event => {
                if matches!(
                    event,
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
                ) {
                    keep_frame(&owned, id);
                }
                if matches!(event, tauri::WindowEvent::Focused(_)) {
                    let overlay = owned.app_handle().try_state::<crate::overlay::Overlay>();
                    if let Some(overlay) = overlay {
                        overlay.focus_changed();
                    }
                }
                crate::browser_window_event(&owned, &shell, &engine, event);
            }
        });
        Ok(())
    }

    /// The person asked to close a browser window while others are open. Its
    /// drafts are saved first; if that fails it stays, and asking again closes.
    pub(crate) fn close_requested(window: &WebviewWindow) {
        let app = window.app_handle().clone();
        let Some(id) = window_id(window.label()) else {
            return;
        };
        let Some(shell) = shell(&app) else {
            return;
        };
        let shell = shell.for_window(id);
        let again = app
            .try_state::<Windows>()
            .is_some_and(|windows| held(&windows.unsaved).remove(&id));
        // The first window keeps its chrome: its drafts stay where they are.
        if again || id == FIRST_WINDOW {
            let _ = shell.dispatch(Command::CloseWindow);
            return;
        }
        let target = app.clone();
        resource_close::flush_window(app, window.label().to_owned(), move |saved| {
            if saved {
                let _ = shell.dispatch(Command::CloseWindow);
            } else if let Some(windows) = target.try_state::<Windows>() {
                held(&windows.unsaved).insert(id);
            }
        });
    }

    /// The chrome of `window` finished loading.
    pub(crate) fn ready(window: &WebviewWindow) -> bool {
        let app = window.app_handle();
        let Some(id) = window_id(window.label()) else {
            return false;
        };
        let Some(windows) = app.try_state::<Windows>() else {
            return false;
        };
        if window.url().ok().as_ref() != Some(&windows.browser_url) {
            return false;
        }
        if !held(&windows.ready).insert(id) {
            return true;
        }
        let Some(shell) = shell(app) else {
            return false;
        };
        let own = shell.for_window(id);
        own.dispatch(Command::SetWindowSize(
            platform::imp::content_size(window).unwrap_or_else(|| crate::inner_logical(window)),
        ));
        if held(&windows.fill).remove(&id) {
            let _ = window.maximize();
        }
        if window.show().is_err() {
            failed(app, id);
            return false;
        }
        // One brought back from the last run has a place kept for it already.
        // It comes up behind the first window, which stays in front.
        let restored = held(&windows.frames).contains_key(&id);
        match app.get_webview_window(MAIN_LABEL).filter(|_| restored) {
            Some(first) => {
                let _ = first.set_focus();
            }
            None => {
                let _ = window.set_focus();
            }
        }
        keep_frame(window, id);
        crate::updates::fullscreen(app);
        true
    }

    /// Whether `url` is one a later window's chrome may show.
    pub(crate) fn allowed(app: &AppHandle, url: &tauri::Url) -> bool {
        url.as_str() == crate::PRIVILEGED_BOOTSTRAP_URL
            || app
                .try_state::<Windows>()
                .is_some_and(|windows| url == &windows.browser_url)
    }

    /// The chrome's renderer ended.
    pub(crate) fn reload(app: &AppHandle, label: &str) {
        let (Some(id), Some(windows)) = (window_id(label), app.try_state::<Windows>()) else {
            return;
        };
        let attempts = {
            let mut reloads = held(&windows.reloads);
            let attempts = reloads.entry(id).or_default();
            *attempts = attempts.saturating_add(1);
            *attempts
        };
        if attempts > RELOADS {
            return;
        }
        if let Some(window) = app.get_webview_window(label) {
            write_diagnostic(format_args!(
                "chrome: recovering {label} renderer, attempt {attempts}"
            ));
            let _ = window.navigate(windows.browser_url.clone());
        }
    }

    fn destroy(app: &AppHandle, id: WindowId) {
        if id == FIRST_WINDOW {
            return;
        }
        let name = label(id);
        #[cfg(feature = "work-product")]
        held(&super::SHOWN).remove(&name);
        resource_close::forget(&name);
        crate::tab_drag::window_gone(app, &name);
        let Some(windows) = app.try_state::<Windows>() else {
            return;
        };
        held(&windows.ready).remove(&id);
        held(&windows.frames).remove(&id);
        held(&windows.reloads).remove(&id);
        held(&windows.unsaved).remove(&id);
        held(&windows.fill).remove(&id);
        // Pages leave the window before it goes.
        windows.engine.detach_window(id);
        let target = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(window) = target.get_webview_window(&name) {
                let _ = window.destroy();
            }
        });
    }

    /// The shell no longer has window `id`.
    pub(crate) fn close(app: &AppHandle, id: WindowId) {
        let target = app.clone();
        let _ = app.run_on_main_thread(move || destroy(&target, id));
    }

    /// The first window takes `other`'s place on screen, then `other` closes.
    /// Its content has already moved to the first window in the shell.
    pub(crate) fn adopt(app: &AppHandle, other: WindowId) {
        let target = app.clone();
        let _ = app.run_on_main_thread(move || {
            let from = target.get_webview_window(&label(other));
            if let (Some(main), Some(from)) = (target.get_webview_window(MAIN_LABEL), from) {
                crate::local_files::destroy(MAIN_LABEL);
                crate::translation::close(MAIN_LABEL, &target);
                let maximized = from.is_maximized().unwrap_or(false);
                if main.is_maximized().unwrap_or(false) {
                    let _ = main.unmaximize();
                }
                if let Ok(position) = from.outer_position() {
                    let _ = main.set_position(position);
                }
                if maximized {
                    let _ = main.maximize();
                } else if let Ok(size) = from.inner_size() {
                    let _ = main.set_size(size);
                }
                let _ = main.unminimize();
                let _ = main.set_focus();
            }
            let gone = target.clone();
            resource_close::flush_window(target, label(other), move |saved| {
                if !saved {
                    write_diagnostic(format_args!("window: drafts were not confirmed saved"));
                }
                destroy(&gone, other);
            });
        });
    }

    #[cfg(test)]
    mod placement_tests {
        use super::placement;

        #[test]
        fn a_dropped_window_opens_under_the_cursor_and_wholly_on_its_screen() {
            for (scale, room) in [
                (1.0, (0, 0, 1920, 1040)),
                (1.25, (2560, -152, 1920, 1030)),
                (1.5, (-2880, -300, 2880, 1540)),
            ] {
                let (x, y, w, h) = room;
                let corners = [
                    (x, y),
                    (x + w as i32 - 1, y + h as i32 - 1),
                    (x + w as i32 / 2, y + 100),
                ];
                for at in corners {
                    for size in [None, Some((900.0, 600.0)), Some((4000.0, 3000.0))] {
                        let (left, top, width, height) = placement(at, room, scale, size);
                        assert!(left >= x && top >= y, "{scale} {at:?} {size:?}");
                        assert!(left + width as i32 <= x + w as i32);
                        assert!(top + height as i32 <= y + h as i32);
                    }
                }
                // With room around it, the cursor is just inside its top left.
                let (left, top, ..) =
                    placement((x + 400, y + 100), room, scale, Some((600.0, 400.0)));
                assert_eq!(left, (f64::from(x + 400) - 70.0 * scale) as i32);
                assert_eq!(top, (f64::from(y + 100) - 20.0 * scale) as i32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(windows, feature = "work-product"))]
    #[test]
    fn a_tabs_events_go_to_the_window_showing_it() {
        let shown = std::collections::BTreeMap::from([
            ("main".to_owned(), vec!["a".to_owned()]),
            ("window-2".to_owned(), vec!["b".to_owned(), "c".to_owned()]),
        ]);
        assert_eq!(super::showing(&shown, "c"), Some("window-2"));
        assert_eq!(super::showing(&shown, "d"), None);
    }

    #[test]
    fn only_the_labels_made_here_name_a_window() {
        assert_eq!(window_id(MAIN_LABEL), Some(FIRST_WINDOW));
        assert_eq!(window_id(&label(2)), Some(2));
        for label in [
            "panel",
            "page",
            "",
            "window-",
            "window-1",
            "window-02",
            "window-+2",
            "window-2x",
            "Window-2",
        ] {
            assert_eq!(window_id(label), None, "{label}");
        }
    }

    #[test]
    fn a_tab_may_go_only_to_a_window_of_its_own_profile() {
        let entry = |id, profile: u128, private, tabs| WindowEntry {
            id,
            title: format!("window {id} & co"),
            profile: profile.into(),
            private,
            tabs,
        };
        let listed = [
            entry(1, 1, false, 2),
            entry(2, 1, false, 1),
            entry(3, 2, false, 1),
            entry(4, 3, true, 2),
        ];
        let (alone, others) = targets(&listed, Some(1));
        assert!(!alone);
        assert_eq!(others, [(2, "window 2 && co".to_owned())]);
        assert!(targets(&listed, Some(2)).0);
        assert_eq!(targets(&listed, Some(4)), (true, Vec::new()));
        assert_eq!(targets(&listed, Some(9)), (true, Vec::new()));
        assert!(short(&"x".repeat(60)).ends_with('…'));
    }
}
