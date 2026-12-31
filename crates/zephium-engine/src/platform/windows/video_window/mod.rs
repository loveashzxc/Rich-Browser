//! The video window: the engine's own picture-in-picture window shows the
//! video, and a see-through window of ours lies over it with the controls.
//! Ours takes the mouse and decides place and size; the engine's follows. The
//! page keeps its tab, its layout and its place throughout.
//!
//! The engine's window is found by its process and by having appeared after
//! this one was made. When exactly one such window cannot be told, it is left
//! as the engine shows it, without our controls.

mod geometry;
pub(crate) mod page;

use std::cell::{Cell, RefCell};
use std::num::NonZeroIsize;
use std::rc::Rc;

use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::*;
use wry::{WebViewBuilderExtWindows, WebViewExtWindows};

use geometry::{Edge, Frame, Screen};

const PAGE: &str = include_str!("layer.html");
/// Corrections of a window that will not take its place, before it is let be.
const MOST_CORRECTIONS: u8 = 8;

/// What the person did in the window, and what became of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Said {
    Toggle,
    By(f64),
    To(f64),
    Mute,
    Close,
    Return,
    Never,
    Settings,
    Ready,
    Moved([i32; 4]),
    /// The engine took its window away.
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Move,
    Size(u32),
}

struct Inner {
    glass: HWND,
    browser: u32,
    before: Vec<isize>,
    engine: Cell<HWND>,
    shape: Cell<f64>,
    wanted: Option<[i32; 4]>,
    placing: Cell<bool>,
    corrections: Cell<u8>,
    controller: RefCell<Option<wry::WebView>>,
    say: Box<dyn Fn(Said)>,
}

thread_local! {
    // One at a time, on the UI thread, as the engine has one of its own.
    static SHOWN: RefCell<Option<Rc<Inner>>> = const { RefCell::new(None) };
}

fn shown() -> Option<Rc<Inner>> {
    SHOWN.with(|shown| shown.try_borrow().ok()?.clone())
}

pub(crate) struct VideoWindow {
    inner: Rc<Inner>,
    hook: HWINEVENTHOOK,
}

impl VideoWindow {
    /// Made before the video leaves its page, so that the engine's window is
    /// in place from the moment it appears.
    pub(crate) fn new(
        browser: u32,
        wanted: Option<[i32; 4]>,
        say: impl Fn(Said) + 'static,
    ) -> Result<Self, String> {
        // SAFETY: a window class and a window of this process and thread.
        let glass = unsafe {
            let module = GetModuleHandleW(None).map_err(|error| error.to_string())?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module.into(),
                lpszClassName: w!("RichVideoWindow"),
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class.lpszClassName,
                w!("Rich Browser"),
                WS_POPUP | WS_THICKFRAME,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(module.into()),
                None,
            )
            .map_err(|error| error.to_string())?
        };
        let (corner, border) = (DWMWCP_ROUND, DWMWA_COLOR_NONE);
        // SAFETY: attributes of our own window, read from live locals.
        unsafe {
            let _ = DwmSetWindowAttribute(
                glass,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::from_ref(&corner).cast(),
                std::mem::size_of_val(&corner) as u32,
            );
            let _ = DwmSetWindowAttribute(
                glass,
                DWMWA_BORDER_COLOR,
                std::ptr::from_ref(&border).cast(),
                std::mem::size_of_val(&border) as u32,
            );
        }
        let inner = Rc::new(Inner {
            glass,
            browser,
            before: videos_of(browser),
            engine: Cell::default(),
            shape: Cell::new(16.0 / 9.0),
            wanted,
            placing: Cell::new(false),
            corrections: Cell::new(0),
            controller: RefCell::new(None),
            say: Box::new(say),
        });
        SHOWN.with(|shown| *shown.borrow_mut() = Some(inner.clone()));
        // SAFETY: an out-of-context hook, called on this thread's own queue
        // and removed with this value.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_DESTROY,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(engine_event),
                browser,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        let window = Self { inner, hook };
        if window.hook.is_invalid() {
            return Err("the engine's windows cannot be followed".into());
        }
        Ok(window)
    }

    /// Puts the controls in. Until then the window already keeps the mouse
    /// from the engine's own.
    pub(crate) fn dress(&self, environment: ICoreWebView2Environment) -> Result<(), String> {
        let glass = self.inner.glass.0 as isize;
        let view = wry::WebViewBuilder::new()
            .with_environment(environment)
            .with_incognito(true)
            .with_transparent(true)
            .with_focused(false)
            .with_devtools(false)
            .with_autoplay(false)
            .with_fullscreen_enabled(false)
            .with_picture_in_picture_enabled(false)
            .with_general_autofill_enabled(false)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_download_policy(wry::DownloadPolicy::DenyWithoutMetadata)
            .with_page_close_policy(wry::PageClosePolicy::Ignore)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_navigation_handler(|target| {
                target == "about:blank" || target.starts_with("data:text/html")
            })
            .with_html(PAGE)
            .with_bounds(bounds(self.inner.glass))
            .with_ipc_handler(move |message| {
                let Some(inner) = shown().filter(|inner| inner.glass.0 as isize == glass) else {
                    return;
                };
                match parse(message.body()) {
                    Some(Heard::Said(said)) => (inner.say)(said),
                    Some(Heard::Grip(grip)) => hold(inner.glass, grip),
                    None => {}
                }
            })
            .build_as_child(&Parent(self.inner.glass))
            .map_err(|error| error.to_string())?;
        // The menu is light or dark with the rest of the browser.
        crate::color_scheme::apply(&view.webview());
        *self.inner.controller.borrow_mut() = Some(view);
        Ok(())
    }

    /// The engine has said the video is out. False when its window cannot be
    /// told from others.
    pub(crate) fn settle(&self) -> bool {
        if self.inner.engine.get().is_invalid() {
            if let Some(window) = only_new(&videos_of(self.inner.browser), &self.inner.before) {
                self.inner.adopt(HWND(window as _));
            }
        }
        !self.inner.engine.get().is_invalid()
    }

    /// The video's own size, which the window's shape follows.
    pub(crate) fn shape(&self, width: f64, height: f64) {
        let shape = geometry::shape(width, height);
        if (self.inner.shape.replace(shape) / shape - 1.0).abs() < 0.005 {
            return;
        }
        if let Some(frame) = self.inner.frame() {
            self.inner
                .place(geometry::reshape(frame, shape, screen_of(frame)));
        }
    }

    pub(crate) fn run(&self, call: &str, value: &serde_json::Value) {
        if let Some(view) = self.inner.controller.borrow().as_ref() {
            let _ = view.evaluate_script(&format!("{call}({value})"));
        }
    }
}

impl Drop for VideoWindow {
    fn drop(&mut self) {
        // SAFETY: both were made on this thread by `new`. The hook goes first,
        // so nothing of the engine's reaches a window being taken down.
        unsafe {
            let _ = UnhookWinEvent(self.hook);
        }
        SHOWN.with(|shown| {
            if let Ok(mut shown) = shown.try_borrow_mut() {
                if shown
                    .as_ref()
                    .is_some_and(|now| Rc::ptr_eq(now, &self.inner))
                {
                    *shown = None;
                }
            }
        });
        drop(self.inner.controller.borrow_mut().take());
        // SAFETY: as above; the controller inside has been closed.
        unsafe {
            let _ = DestroyWindow(self.inner.glass);
        }
    }
}

impl Inner {
    fn frame(&self) -> Option<Frame> {
        (!self.engine.get().is_invalid())
            .then(|| rect_of(self.glass))
            .flatten()
    }

    fn adopt(&self, engine: HWND) {
        self.engine.set(engine);
        let shape = self.shape.get();
        let frame = match self.wanted {
            Some([x, y, width, height]) => {
                let saved = Frame {
                    x,
                    y,
                    width,
                    height,
                };
                geometry::settle(saved, shape, screen_of(saved))
            }
            None => geometry::first(shape, screen_of(rect_of(engine).unwrap_or(FALLBACK))),
        };
        self.place(frame);
        // SAFETY: our own window, shown without taking the keyboard.
        unsafe {
            let _ = ShowWindow(self.glass, SW_SHOWNOACTIVATE);
            // An engine that ended without a word leaves nothing under ours.
            SetTimer(Some(self.glass), STILL_THERE, 1000, None);
        }
    }

    fn place(&self, frame: Frame) {
        if self.placing.replace(true) {
            return;
        }
        let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // SAFETY: plain moves of our window and of the engine's; the latter
        // is asked without waiting, so a busy engine cannot hold the browser.
        unsafe {
            let _ = SetWindowPos(
                self.engine.get(),
                Some(self.glass),
                frame.x,
                frame.y,
                frame.width,
                frame.height,
                flags | SWP_ASYNCWINDOWPOS,
            );
            let _ = SetWindowPos(
                self.glass,
                None,
                frame.x,
                frame.y,
                frame.width,
                frame.height,
                flags | SWP_NOZORDER,
            );
        }
        self.placing.set(false);
    }

    /// Our window moved: the engine's goes with it, and so do the controls.
    fn follow(&self) {
        if self.placing.get() {
            self.fill();
            return;
        }
        let Some(frame) = self.frame() else { return };
        // SAFETY: as in `place`.
        unsafe {
            let _ = SetWindowPos(
                self.engine.get(),
                Some(self.glass),
                frame.x,
                frame.y,
                frame.width,
                frame.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
            );
        }
        self.fill();
    }

    fn fill(&self) {
        if let Ok(view) = self.controller.try_borrow() {
            if let Some(view) = view.as_ref() {
                let _ = view.set_bounds(bounds(self.glass));
                // SAFETY: the live controller of our own view.
                let _ = unsafe { view.controller().NotifyParentWindowPositionChanged() };
            }
        }
    }

    /// Brings the window wholly onto the screen it is on and tells the place.
    fn rest(&self) {
        if let Some(frame) = self.frame() {
            let frame = geometry::settle(frame, self.shape.get(), screen_of(frame));
            self.place(frame);
            self.corrections.set(0);
            (self.say)(Said::Moved([frame.x, frame.y, frame.width, frame.height]));
        }
    }
}

const STILL_THERE: usize = 1;

const FALLBACK: Frame = Frame {
    x: 0,
    y: 0,
    width: 1,
    height: 1,
};

struct Parent(HWND);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let window = NonZeroIsize::new(self.0 .0 as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: the window outlives the view built in it.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(window)))
        })
    }
}

enum Heard {
    Said(Said),
    Grip(Grip),
}

/// The whole of what the controls can say.
fn parse(message: &str) -> Option<Heard> {
    let said = match message {
        "toggle" => Said::Toggle,
        "back" => Said::By(-10.0),
        "on" => Said::By(10.0),
        "mute" => Said::Mute,
        "close" => Said::Close,
        "return" => Said::Return,
        "never" => Said::Never,
        "settings" => Said::Settings,
        "ready" => Said::Ready,
        "move" => return Some(Heard::Grip(Grip::Move)),
        _ => {
            if let Some(edge) = message.strip_prefix("size:") {
                let hit = match edge {
                    "w" => HTLEFT,
                    "e" => HTRIGHT,
                    "n" => HTTOP,
                    "s" => HTBOTTOM,
                    "nw" => HTTOPLEFT,
                    "ne" => HTTOPRIGHT,
                    "sw" => HTBOTTOMLEFT,
                    "se" => HTBOTTOMRIGHT,
                    _ => return None,
                };
                return Some(Heard::Grip(Grip::Size(hit)));
            }
            let part: f64 = message.strip_prefix("to:")?.parse().ok()?;
            Said::To(Some(part).filter(|part| (0.0..=1.0).contains(part))?)
        }
    };
    Some(Heard::Said(said))
}

/// Hands a press on the controls to Windows' own move or resize.
fn hold(glass: HWND, grip: Grip) {
    let hit = match grip {
        Grip::Move => HTCAPTION,
        Grip::Size(hit) => hit,
    };
    let mut point = POINT::default();
    // SAFETY: a message to our own window, handled after this callback.
    unsafe {
        let _ = GetCursorPos(&mut point);
        let _ = ReleaseCapture();
        let at = (point.x as u16 as u32) | ((point.y as u16 as u32) << 16);
        let _ = PostMessageW(
            Some(glass),
            WM_NCLBUTTONDOWN,
            WPARAM(hit as usize),
            LPARAM(at as i32 as isize),
        );
    }
}

fn rect_of(window: HWND) -> Option<Frame> {
    let mut rect = RECT::default();
    // SAFETY: a query of a handle that may be gone, into a live local.
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    Some(from_rect(rect))
}

fn from_rect(rect: RECT) -> Frame {
    Frame {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

fn to_rect(frame: Frame) -> RECT {
    RECT {
        left: frame.x,
        top: frame.y,
        right: frame.x.saturating_add(frame.width),
        bottom: frame.y.saturating_add(frame.height),
    }
}

fn screen_of(frame: Frame) -> Screen {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut across, mut down) = (96, 96);
    // SAFETY: queries of the nearest screen into live locals.
    unsafe {
        let screen = MonitorFromRect(&to_rect(frame), MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(screen, &mut info);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut across, &mut down);
    }
    Screen {
        work: from_rect(info.rcWork),
        scale: f64::from(across.max(96)) / 96.0,
    }
}

fn bounds(window: HWND) -> wry::Rect {
    let frame = rect_of(window).unwrap_or(FALLBACK);
    wry::Rect {
        position: wry::dpi::PhysicalPosition::new(0, 0).into(),
        size: wry::dpi::PhysicalSize::new(frame.width.max(1) as u32, frame.height.max(1) as u32)
            .into(),
    }
}

/// A visible window of `browser` that stands above all others and has a
/// title: what its video window is, and its menus and tooltips are not.
fn is_video(window: HWND, browser: u32) -> bool {
    let (mut owner, mut name) = (0, [0u16; 32]);
    // SAFETY: queries of a handle that may be gone, into live locals. The
    // title is read from the window manager, not asked of the other process.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut owner));
        owner == browser
            && IsWindowVisible(window).as_bool()
            && GetAncestor(window, GA_ROOT) == window
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
            && GetClassNameW(window, &mut name) > 0
            && String::from_utf16_lossy(&name).starts_with("Chrome_WidgetWin")
            && GetWindowTextLengthW(window) > 0
    }
}

/// The one window that was not there before; none when there are several.
fn only_new(now: &[isize], before: &[isize]) -> Option<isize> {
    let mut new = now.iter().filter(|window| !before.contains(window));
    new.next().filter(|_| new.next().is_none()).copied()
}

fn videos_of(browser: u32) -> Vec<isize> {
    unsafe extern "system" fn each(window: HWND, data: LPARAM) -> windows::core::BOOL {
        // SAFETY: `data` is the live local of the call below.
        let (browser, found) = unsafe { &mut *(data.0 as *mut (u32, Vec<isize>)) };
        if is_video(window, *browser) {
            found.push(window.0 as isize);
        }
        true.into()
    }
    let mut data = (browser, Vec::new());
    // SAFETY: the callback runs inside this call only.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut data as isize));
    }
    data.1
}

unsafe extern "system" fn engine_event(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    let Some(inner) = shown() else { return };
    let engine = inner.engine.get();
    if engine.is_invalid() {
        if (event == EVENT_OBJECT_SHOW || event == EVENT_OBJECT_LOCATIONCHANGE)
            && is_video(window, inner.browser)
            && only_new(&videos_of(inner.browser), &inner.before) == Some(window.0 as isize)
        {
            inner.adopt(window);
        }
        return;
    }
    if window != engine {
        return;
    }
    match event {
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE => (inner.say)(Said::Gone),
        // The engine sizes its window to each new video by itself.
        EVENT_OBJECT_LOCATIONCHANGE => {
            let corrections = inner.corrections.get();
            if corrections < MOST_CORRECTIONS && rect_of(engine) != rect_of(inner.glass) {
                inner.corrections.set(corrections + 1);
                inner.follow();
            }
        }
        _ => {}
    }
}

fn edge_of(side: usize) -> Edge {
    match side as u32 {
        WMSZ_LEFT => Edge(-1, 0),
        WMSZ_RIGHT => Edge(1, 0),
        WMSZ_TOP => Edge(0, -1),
        WMSZ_BOTTOM => Edge(0, 1),
        WMSZ_TOPLEFT => Edge(-1, -1),
        WMSZ_TOPRIGHT => Edge(1, -1),
        WMSZ_BOTTOMLEFT => Edge(-1, 1),
        _ => Edge(1, 1),
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let inner = shown().filter(|inner| inner.glass == window);
    match (message, inner) {
        // No frame of Windows' own: the video goes to the edge.
        (WM_NCCALCSIZE, _) if wparam.0 != 0 => return LRESULT(0),
        (WM_TIMER, Some(inner)) if wparam.0 == STILL_THERE => {
            // SAFETY: a query of a handle that may be gone.
            if !unsafe { IsWindowVisible(inner.engine.get()) }.as_bool() {
                (inner.say)(Said::Gone);
            }
            return LRESULT(0);
        }
        (WM_NCHITTEST, _) => return LRESULT(HTCLIENT as isize),
        (WM_GETMINMAXINFO, _) => {
            // SAFETY: Windows supplies a MINMAXINFO with this message.
            let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            info.ptMinTrackSize = POINT { x: 1, y: 1 };
            return LRESULT(0);
        }
        (WM_SIZING, Some(inner)) => {
            // SAFETY: Windows supplies the proposed RECT with this message.
            let wanted = unsafe { &mut *(lparam.0 as *mut RECT) };
            if let Some(frame) = inner.frame() {
                let size = (wanted.right - wanted.left, wanted.bottom - wanted.top);
                let edge = edge_of(wparam.0);
                *wanted = to_rect(geometry::pull(
                    frame,
                    edge,
                    size,
                    inner.shape.get(),
                    screen_of(frame),
                ));
            }
            return LRESULT(1);
        }
        (WM_WINDOWPOSCHANGED, Some(inner)) => {
            inner.corrections.set(0);
            inner.follow();
            return LRESULT(0);
        }
        (WM_EXITSIZEMOVE, Some(inner)) => inner.rest(),
        (WM_DPICHANGED, Some(inner)) => {
            // SAFETY: Windows supplies the suggested RECT with this message.
            let frame = from_rect(unsafe { *(lparam.0 as *const RECT) });
            inner.place(geometry::settle(frame, inner.shape.get(), screen_of(frame)));
            return LRESULT(0);
        }
        (WM_DISPLAYCHANGE | WM_SETTINGCHANGE, Some(inner)) => {
            if let Some(frame) = inner.frame() {
                let settled = geometry::settle(frame, inner.shape.get(), screen_of(frame));
                if settled != frame {
                    inner.place(settled);
                }
            }
        }
        (WM_SETFOCUS, Some(inner)) => {
            if let Ok(view) = inner.controller.try_borrow() {
                if let Some(view) = view.as_ref() {
                    let _ = view.focus();
                }
            }
        }
        (WM_CLOSE, Some(inner)) => {
            (inner.say)(Said::Close);
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: forwards the original message.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(message: &str) -> Option<Said> {
        match parse(message) {
            Some(Heard::Said(said)) => Some(said),
            _ => None,
        }
    }

    #[test]
    fn the_controls_can_say_only_what_is_listed() {
        assert_eq!(said("toggle"), Some(Said::Toggle));
        assert_eq!(said("back"), Some(Said::By(-10.0)));
        assert_eq!(said("to:0.25"), Some(Said::To(0.25)));
        assert!(matches!(
            parse("size:nw"),
            Some(Heard::Grip(Grip::Size(HTTOPLEFT)))
        ));
        for other in [
            "", "to:", "to:NaN", "to:-1", "to:2", "to:inf", "size:", "size:x", "open", "Toggle",
        ] {
            assert!(parse(other).is_none(), "{other}");
        }
    }

    #[test]
    fn the_engines_window_is_taken_only_when_exactly_one_is_new() {
        assert_eq!(only_new(&[1, 2], &[1]), Some(2));
        assert_eq!(only_new(&[1, 2, 3], &[1]), None);
        assert_eq!(only_new(&[1], &[1]), None);
        assert_eq!(only_new(&[], &[]), None);
    }

    #[test]
    fn a_video_window_is_looked_for_only_among_the_engines_own() {
        unsafe extern "system" fn plain(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
            // SAFETY: forwards the original message.
            unsafe { DefWindowProcW(w, m, a, b) }
        }
        // SAFETY: windows of this thread, far off every screen, gone below.
        let make = |above: WINDOW_EX_STYLE, title| unsafe {
            CreateWindowExW(
                above | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Chrome_WidgetWin_RichTest"),
                title,
                WS_POPUP | WS_VISIBLE,
                -32000,
                -32000,
                1,
                1,
                None,
                None,
                Some(GetModuleHandleW(None).unwrap().into()),
                None,
            )
            .unwrap()
        };
        // SAFETY: a window class of this process.
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(plain),
                hInstance: GetModuleHandleW(None).unwrap().into(),
                lpszClassName: w!("Chrome_WidgetWin_RichTest"),
                ..Default::default()
            });
        }
        let video = make(WS_EX_TOPMOST, w!("Video"));
        let others = [
            make(WS_EX_TOPMOST, w!("")),
            make(WINDOW_EX_STYLE(0), w!("Page")),
        ];
        let mine = std::process::id();
        assert_eq!(videos_of(mine), [video.0 as isize]);
        // The same window is nothing to the engine of another profile.
        assert_eq!(videos_of(mine + 1), [0; 0]);
        for window in others.into_iter().chain([video]) {
            // SAFETY: made above, on this thread.
            unsafe { DestroyWindow(window) }.unwrap();
        }
    }

    #[test]
    fn the_page_says_nothing_the_window_does_not_know() {
        for (start, _) in PAGE.match_indices("say(\"") {
            let message = PAGE[start + 5..].split('"').next().unwrap();
            assert!(parse(message).is_some(), "{message}");
        }
        let map = PAGE.split("Object.entries({ play:").nth(1).unwrap();
        let map = map.split("})").next().unwrap();
        let messages: Vec<_> = map.split('"').skip(1).step_by(2).collect();
        assert_eq!(messages.len(), 8);
        for message in messages {
            assert!(said(message).is_some(), "{message}");
        }
        for (start, _) in PAGE.match_indices("<i class=\"") {
            let edge = PAGE[start + 10..].split('"').next().unwrap();
            assert!(parse(&format!("size:{edge}")).is_some(), "{edge}");
        }
    }
}
