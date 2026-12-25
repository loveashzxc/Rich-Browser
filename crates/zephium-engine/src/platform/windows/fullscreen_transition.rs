//! Conceals intermediate host/controller geometry during element fullscreen:
//! the screen's last picture is held over it and then dissolves into the new
//! one, or, where none could be taken, the window dims for a moment.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use webview2_com::ExecuteScriptCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller;

use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, GetStockObject, InvalidateRect, UpdateWindow,
    BLACK_BRUSH, HBRUSH, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::fullscreen_frame::{monitor, screen_rect, Frame};
use crate::fullscreen::{window_settled, ScreenRect, WindowPlacement};

thread_local! {
    static TIMERS: RefCell<HashMap<usize, Weak<RefCell<State>>>> = RefCell::new(HashMap::new());
    /// Put up before a page was asked to leave, until the exit brings its own.
    static AHEAD: RefCell<Option<FullscreenTransition>> = const { RefCell::new(None) };
}

struct State {
    cover: Option<HWND>,
    parent: HWND,
    timer: usize,
    began: Instant,
    changed: Instant,
    fading: Option<Instant>,
    placement: WindowPlacement,
    animate: bool,
    /// Gone with the cover, and absent when none could be taken.
    frame: Option<Frame>,
    controller: Option<ICoreWebView2Controller>,
    entering: bool,
    restore: Option<ScreenRect>,
    layout_seen: bool,
    epoch: u64,
    pending: bool,
    sampled: Instant,
    sample: Option<String>,
    stable: Instant,
    page_ready: bool,
    /// How long it may stand waiting before it dissolves regardless.
    hold: Duration,
}

const MAX_HOLD: Duration = Duration::from_secs(4);
/// How long a cover put ahead of an exit waits to hear the page has left.
/// Heard within about 100 ms where it does.
const AHEAD_HOLD: Duration = Duration::from_millis(500);
const FADE: Duration = Duration::from_millis(150);
/// How long the window takes to darken when there is no picture to show.
const DIM: Duration = Duration::from_millis(120);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(32);
const PAGE_SETTLE: Duration = SAMPLE_INTERVAL;
// A visual hint only. No page data is returned and this cannot grant a view
// permission to display. Native geometry and the stage's admission remain owners.
const SAMPLE: &str = r#"(() => {
 const videos = Array.from(document.querySelectorAll('video')).slice(0,32)
   .map(v => { const r=v.getBoundingClientRect(); return [r.x,r.y,r.width,r.height].map(Math.round); })
   .filter(r => r[2]>0 && r[3]>0).slice(0,8);
 return [Math.round(innerWidth*devicePixelRatio), Math.round(innerHeight*devicePixelRatio),
   !!document.fullscreenElement, videos];
})()"#;

impl State {
    fn detach(&mut self) -> (HWND, Option<HWND>, usize, Option<ICoreWebView2Controller>) {
        self.frame = None;
        (
            self.parent,
            self.cover.take(),
            std::mem::take(&mut self.timer),
            self.controller.take(),
        )
    }
}

fn release(
    (parent, cover, timer, controller): (
        HWND,
        Option<HWND>,
        usize,
        Option<ICoreWebView2Controller>,
    ),
) {
    if timer != 0 {
        let _ = unsafe { KillTimer(None, timer) };
        let _ = TIMERS.try_with(|timers| timers.borrow_mut().remove(&timer));
    }
    if let Some(cover) = cover {
        unsafe {
            let _ = RemoveWindowSubclass(parent, Some(parent_proc), cover.0 as usize);
            let _ = DestroyWindow(cover);
        }
    }
    drop(controller);
}

fn close(state: &Rc<RefCell<State>>) {
    let native = state.borrow_mut().detach();
    release(native);
}

impl Drop for State {
    fn drop(&mut self) {
        release(self.detach());
    }
}

#[derive(Clone)]
pub(super) struct FullscreenTransition(Rc<RefCell<State>>);

impl FullscreenTransition {
    pub(super) fn new(
        parent: HWND,
        controller: Option<ICoreWebView2Controller>,
        entering: bool,
        restore: Option<ScreenRect>,
    ) -> Option<Self> {
        // An exit a key announced has its cover up already. A second one would
        // replace it before the screen had shown it.
        let ahead = AHEAD.take();
        if let Some(ahead) = ahead
            .as_ref()
            .filter(|ahead| !entering && ahead.still_holds(parent))
        {
            ahead.hand_over(controller, restore);
            return Some(ahead.clone());
        }
        let placement = placement(parent)?;
        // Owned popups support native alpha without the compatibility-manifest
        // and hit-testing problems of layered child windows. Follow owner resize
        // synchronously, allocating only its current client area.
        let module = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cover = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                cover_class(),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                Some(module.into()),
                None,
            )
        }
        .ok()?;
        let mut animation = BOOL(0);
        let animate = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&mut animation as *mut BOOL).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .is_ok()
            && animation.as_bool();
        let frame = unsafe { IsWindowVisible(parent).as_bool() && !IsIconic(parent).as_bool() }
            .then(|| Frame::take(parent, placement.client))
            .flatten();
        let alpha = if frame.is_none() && animate { 0 } else { 255 };
        if unsafe { SetLayeredWindowAttributes(cover, COLORREF(0), alpha, LWA_ALPHA) }.is_err() {
            let _ = unsafe { DestroyWindow(cover) };
            return None;
        }
        let now = Instant::now();
        let state = Rc::new(RefCell::new(State {
            cover: Some(cover),
            parent,
            timer: 0,
            began: now,
            changed: now,
            fading: None,
            placement,
            animate,
            frame,
            controller,
            entering,
            restore,
            layout_seen: false,
            epoch: 0,
            pending: false,
            sampled: now,
            sample: None,
            stable: now,
            page_ready: false,
            hold: MAX_HOLD,
        }));
        let timer = unsafe { SetTimer(None, 0, USER_TIMER_MINIMUM, Some(tick)) };
        if timer == 0 {
            return None;
        }
        state.borrow_mut().timer = timer;
        TIMERS.with(|timers| timers.borrow_mut().insert(timer, Rc::downgrade(&state)));
        if !unsafe { SetWindowSubclass(parent, Some(parent_proc), cover.0 as usize, 0) }.as_bool() {
            return None;
        }
        let transition = Self(state);
        transition.raise();
        // Only now: a cover put ahead and not taken over stood until this one did.
        drop(ahead);
        Some(transition)
    }

    /// Covers the screen and only then asks the page to leave it, so the
    /// picture held is the one from before the exit. A refusal uncovers at
    /// once, and an exit that is not heard of soon dissolves back to the page.
    /// A held key, or a cover already up, gets no second cover and no more time.
    pub(super) fn cover_exit(window: HWND, held: bool, ask: impl FnOnce() -> bool) -> bool {
        // SAFETY: plain query of a handle value.
        let root = unsafe { GetAncestor(window, GA_ROOT) };
        let ahead = (!held && !covered(root))
            .then(|| Self::new(root, None, false, None))
            .flatten();
        if let Some(ahead) = &ahead {
            ahead.0.borrow_mut().hold = AHEAD_HOLD;
        }
        let asked = ask();
        if asked && ahead.is_some() {
            AHEAD.set(ahead);
        }
        asked
    }

    fn still_holds(&self, parent: HWND) -> bool {
        let state = self.0.borrow();
        state.cover.is_some() && state.fading.is_none() && state.parent == parent
    }

    /// Gives a cover put ahead what the exit knows; its deadline starts anew.
    fn hand_over(&self, controller: Option<ICoreWebView2Controller>, restore: Option<ScreenRect>) {
        let mut state = self.0.borrow_mut();
        state.controller = controller;
        state.restore = restore;
        state.began = Instant::now();
        state.changed = state.began;
        state.hold = MAX_HOLD;
    }

    pub(super) fn raise(&self) {
        let native = self
            .0
            .try_borrow()
            .ok()
            .and_then(|state| state.cover.map(|cover| (state.parent, cover)));
        if let Some((parent, cover)) = native {
            position(parent, cover);
        }
    }

    pub(super) fn active(&self) -> bool {
        self.0.borrow().cover.is_some()
    }

    pub(super) fn layout_changed(&self) {
        let mut state = self.0.borrow_mut();
        state.layout_seen = true;
        state.epoch = state.epoch.wrapping_add(1);
        state.sample = None;
        state.page_ready = false;
        state.fading = None;
        state.changed = Instant::now();
    }
}

/// Whether a cover stands over `parent` now.
fn covered(parent: HWND) -> bool {
    TIMERS.with_borrow(|timers| {
        timers.values().filter_map(Weak::upgrade).any(|state| {
            state
                .try_borrow()
                .is_ok_and(|state| state.cover.is_some() && state.parent == parent)
        })
    })
}

fn placement(window: HWND) -> Option<WindowPlacement> {
    let mut outer = RECT::default();
    let mut client = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        GetWindowRect(window, &mut outer).ok()?;
        GetClientRect(window, &mut client).ok()?;
        ClientToScreen(window, &mut origin)
            .as_bool()
            .then_some(())?;
    }
    Some(WindowPlacement {
        window: screen_rect(outer),
        client: ScreenRect {
            left: origin.x,
            top: origin.y,
            right: origin.x + client.right,
            bottom: origin.y + client.bottom,
        },
    })
}

/// The area the shell draws in, which is what the window has to return to
/// after a page has had the screen.
pub(super) fn client_rect(window: HWND) -> Option<ScreenRect> {
    placement(window).map(|placement| placement.client)
}

fn window_ready(
    parent: HWND,
    placement: WindowPlacement,
    entering: bool,
    restore: Option<ScreenRect>,
) -> bool {
    monitor(parent).is_some_and(|monitor| window_settled(placement, monitor, entering, restore))
}

fn sample_page(owner: &Rc<RefCell<State>>) {
    let request = {
        let mut state = owner.borrow_mut();
        if state.cover.is_none()
            || state.pending
            || state.fading.is_some()
            || !state.layout_seen
            || state.sampled.elapsed() < SAMPLE_INTERVAL
        {
            return;
        }
        let Some(controller) = state.controller.clone() else {
            return;
        };
        state.pending = true;
        state.sampled = Instant::now();
        (controller, state.epoch, state.entering, state.parent)
    };
    let weak = Rc::downgrade(owner);
    let (controller, epoch, entering, parent) = request;
    let mut bounds = RECT::default();
    let mut client = RECT::default();
    let core = unsafe {
        controller
            .Bounds(&mut bounds)
            .and_then(|_| controller.CoreWebView2())
    };
    let covers_window = !entering
        || (unsafe { GetClientRect(parent, &mut client) }.is_ok()
            && bounds.right - bounds.left == client.right
            && bounds.bottom - bounds.top == client.bottom);
    let done = ExecuteScriptCompletedHandler::create(Box::new(move |status, reply| {
        if let Some(owner) = weak.upgrade() {
            let mut state = owner.borrow_mut();
            state.pending = false;
            if state.cover.is_none() || epoch != state.epoch {
                return Ok(());
            }
            let valid = status.is_ok() && covers_window && sample_matches(&reply, bounds, entering);
            let now = Instant::now();
            if !valid || state.sample.as_deref() != Some(&reply) {
                state.sample = valid.then_some(reply);
                state.stable = now;
                state.page_ready = false;
            } else {
                state.page_ready = now.duration_since(state.stable) >= PAGE_SETTLE;
            }
        }
        Ok(())
    }));
    if core
        .and_then(|core| unsafe {
            core.ExecuteScript(&windows::core::HSTRING::from(SAMPLE), &done)
        })
        .is_err()
    {
        owner.borrow_mut().pending = false;
    }
}

fn sample_matches(reply: &str, bounds: RECT, entering: bool) -> bool {
    if reply.len() > 4096 {
        return false;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(reply) else {
        return false;
    };
    let Some(parts) = value.as_array().filter(|parts| parts.len() == 4) else {
        return false;
    };
    parts[0]
        .as_i64()
        .is_some_and(|width| (width - i64::from(bounds.right - bounds.left)).abs() <= 2)
        && parts[1]
            .as_i64()
            .is_some_and(|height| (height - i64::from(bounds.bottom - bounds.top)).abs() <= 2)
        && parts[2].as_bool() == Some(entering)
        && parts[3].as_array().is_some_and(|videos| videos.len() <= 8)
}

// The cover is black by its class, not by a control style: a static
// rectangle takes the system's window-frame colour, which is grey on
// current Windows.
fn cover_class() -> PCWSTR {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    let name = NAME.get_or_init(|| {
        let name = "ZephiumFullscreenCover"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let class = WNDCLASSW {
            lpfnWndProc: Some(cover_proc),
            lpszClassName: PCWSTR(name.as_ptr()),
            hInstance: unsafe { GetModuleHandleW(None) }.unwrap_or_default().into(),
            hbrBackground: HBRUSH(unsafe { GetStockObject(BLACK_BRUSH) }.0),
            ..Default::default()
        };
        unsafe { RegisterClassW(&class) };
        name
    });
    PCWSTR(name.as_ptr())
}

unsafe extern "system" fn cover_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // Painting covers every pixel, so clearing first would only flash.
        WM_ERASEBKGND if with_state(hwnd, |state| state.frame.is_some()) == Some(true) => {
            LRESULT(1)
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            unsafe {
                let target = BeginPaint(hwnd, &mut paint);
                with_state(hwnd, |state| {
                    if let Some(frame) = &state.frame {
                        frame.paint(target);
                    }
                });
                let _ = EndPaint(hwnd, &paint);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// The state behind a cover, unless it is being changed right now.
fn with_state<R>(cover: HWND, use_it: impl FnOnce(&mut State) -> R) -> Option<R> {
    let found = TIMERS.with(|timers| {
        timers
            .borrow()
            .values()
            .filter_map(Weak::upgrade)
            .find(|state| {
                state
                    .try_borrow()
                    .is_ok_and(|state| state.cover == Some(cover))
            })
    })?;
    let mut state = found.try_borrow_mut().ok()?;
    Some(use_it(&mut state))
}

fn redraw(cover: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(cover), None, false);
        let _ = UpdateWindow(cover);
    }
}

fn position(parent: HWND, cover: HWND) {
    let shown = unsafe { IsWindowVisible(parent).as_bool() && !IsIconic(parent).as_bool() };
    let framed = with_state(cover, |state| {
        state.frame.as_ref().map(|frame| frame.monitor)
    });
    let area = framed
        .flatten()
        .or_else(|| placement(parent).map(|placed| placed.client));
    unsafe {
        let Some(area) = area.filter(|_| shown) else {
            let _ = ShowWindow(cover, SW_HIDE);
            return;
        };
        let _ = SetWindowPos(
            cover,
            Some(HWND_TOP),
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    // Drawn before the screen shows it.
    redraw(cover);
}

unsafe extern "system" fn parent_proc(
    parent: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_DESTROY {
        let state = TIMERS.with(|timers| {
            timers
                .borrow()
                .values()
                .filter_map(Weak::upgrade)
                .find(|state| {
                    state.try_borrow().is_ok_and(|state| {
                        state.parent == parent
                            && state.cover.is_some_and(|cover| cover.0 as usize == id)
                    })
                })
        });
        if let Some(state) = state {
            close(&state);
        }
    }
    let result = unsafe { DefSubclassProc(parent, msg, wparam, lparam) };
    if matches!(msg, WM_SIZE | WM_MOVE | WM_WINDOWPOSCHANGED | WM_DPICHANGED)
        && unsafe { GetWindowSubclass(parent, Some(parent_proc), id, None) }.as_bool()
    {
        position(parent, HWND(id as *mut _));
    }
    result
}

unsafe extern "system" fn tick(_: HWND, _: u32, timer: usize, _: u32) {
    let state = TIMERS.with(|timers| timers.borrow().get(&timer).and_then(Weak::upgrade));
    let Some(owner) = state else {
        let _ = unsafe { KillTimer(None, timer) };
        return;
    };
    let Ok(current) = owner.try_borrow() else {
        return;
    };
    let parent = current.parent;
    drop(current);
    let current = placement(parent);
    let (cover, alpha) = {
        let Ok(mut state) = owner.try_borrow_mut() else {
            return;
        };
        let Some(current) = current else {
            drop(state);
            close(&owner);
            return;
        };
        let now = Instant::now();
        if state.placement != current {
            state.placement = current;
            state.changed = now;
            state.fading = None;
            state.epoch = state.epoch.wrapping_add(1);
            state.sample = None;
            state.page_ready = false;
        }
        let elapsed = now.duration_since(state.began);
        // A crashed renderer or missing callback must not leave the browser
        // black. This is a failure deadline, never the normal reveal trigger.
        if elapsed >= state.hold + FADE + Duration::from_millis(100) {
            drop(state);
            close(&owner);
            return;
        }
        let settled = state.frame.is_some() || !state.animate || elapsed >= DIM;
        if state.fading.is_none()
            && (elapsed >= state.hold
                || (settled
                    && state.page_ready
                    && state.layout_seen
                    && window_ready(parent, current, state.entering, state.restore)
                    && now.duration_since(state.changed) >= PAGE_SETTLE))
        {
            state.fading = Some(now);
        }
        let alpha = match state.fading {
            None if state.frame.is_none() && state.animate => {
                (255.0 * (elapsed.as_secs_f64() / DIM.as_secs_f64()).min(1.0)) as u8
            }
            None => 255,
            Some(_) if !state.animate => 0,
            Some(start) => {
                let fraction =
                    (now.duration_since(start).as_secs_f64() / FADE.as_secs_f64()).min(1.0);
                (255.0 * (1.0 - fraction * fraction * (3.0 - 2.0 * fraction))) as u8
            }
        };
        if alpha == 0 && state.fading.is_some() {
            drop(state);
            close(&owner);
            return;
        }
        (state.cover, alpha)
    };
    if let Some(cover) = cover {
        let _ = unsafe { SetLayeredWindowAttributes(cover, COLORREF(0), alpha, LWA_ALPHA) };
    }
    sample_page(&owner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    #[test]
    fn page_sample_requires_current_viewport_and_fullscreen_state() {
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 800,
        };
        assert!(sample_matches(
            "[1200,800,true,[[0,0,1200,800]]]",
            bounds,
            true
        ));
        for stale in [
            "null",
            "[800,600,true,[]]",
            "[1200,800,false,[]]",
            "[1200,800,true]",
        ] {
            assert!(!sample_matches(stale, bounds, true));
        }
        assert!(sample_matches("[1200,800,false,[]]", bounds, false));
    }

    /// A small window of the test's own, which never takes the focus.
    fn host(style: WINDOW_STYLE, at: i32) -> HWND {
        unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                style,
                at,
                at,
                80,
                60,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        }
    }

    #[test]
    fn a_shown_window_keeps_its_picture_and_a_missing_one_dims_softly() {
        let shown = host(WS_POPUP | WS_VISIBLE, 0);
        let transition = FullscreenTransition::new(shown, None, true, None).unwrap();
        assert!(transition.0.borrow().frame.is_some());
        let cover = transition.0.borrow().cover.unwrap();
        assert_eq!(alpha(cover), 255, "the picture replaces the window at once");
        unsafe {
            SetWindowPos(
                shown,
                None,
                120,
                90,
                200,
                150,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        }
        .unwrap();
        let mut stands = RECT::default();
        unsafe { GetWindowRect(cover, &mut stands) }.unwrap();
        assert_eq!(
            Some(screen_rect(stands)),
            monitor(shown),
            "the old picture does not travel with the window"
        );
        close(&transition.0);
        assert!(transition.0.borrow().frame.is_none(), "gone with its cover");
        let _ = unsafe { DestroyWindow(shown) };

        let hidden = host(WS_POPUP, 0);
        let transition = FullscreenTransition::new(hidden, None, true, None).unwrap();
        let cover = transition.0.borrow().cover.unwrap();
        assert!(transition.0.borrow().frame.is_none());
        if transition.0.borrow().animate {
            assert_eq!(alpha(cover), 0, "never black at once");
            let timer = transition.0.borrow().timer;
            unsafe { tick(HWND::default(), 0, timer, 0) };
            assert!(transition.active(), "still transparent is not finished");
            transition.0.borrow_mut().began = Instant::now() - DIM;
            unsafe { tick(HWND::default(), 0, timer, 0) };
            assert_eq!(alpha(cover), 255);
        }
        let _ = unsafe { DestroyWindow(hidden) };
    }

    fn alpha(cover: HWND) -> u8 {
        let mut alpha = 0;
        unsafe { GetLayeredWindowAttributes(cover, None, Some(&mut alpha), None) }.unwrap();
        alpha
    }

    fn ahead() -> Option<FullscreenTransition> {
        AHEAD.with_borrow(Clone::clone)
    }

    fn cover_of(transition: &FullscreenTransition) -> HWND {
        transition.0.borrow().cover.unwrap()
    }

    fn tick_after(transition: &FullscreenTransition, passed: Duration) {
        transition.0.borrow_mut().began = Instant::now() - passed;
        let timer = transition.0.borrow().timer;
        unsafe { tick(HWND::default(), 0, timer, 0) };
    }

    #[test]
    fn an_exit_that_is_refused_or_already_asked_leaves_no_cover_behind() {
        let shown = host(WS_POPUP | WS_VISIBLE, 0);
        assert!(!FullscreenTransition::cover_exit(shown, false, || {
            assert!(covered(shown), "covered before the page is asked");
            false
        }));
        assert!(ahead().is_none() && !covered(shown));
        // A held key asks again without covering.
        assert!(FullscreenTransition::cover_exit(shown, true, || true));
        assert!(!covered(shown));
        let _ = unsafe { DestroyWindow(shown) };
    }

    #[test]
    fn a_cover_ahead_of_an_exit_waits_briefly_and_a_second_press_changes_nothing() {
        let shown = host(WS_POPUP | WS_VISIBLE, 0);
        assert!(FullscreenTransition::cover_exit(shown, false, || true));
        let first = ahead().unwrap();
        let (cover, began) = (cover_of(&first), first.0.borrow().began);

        let mut asked = false;
        assert!(FullscreenTransition::cover_exit(shown, false, || {
            asked = true;
            true
        }));
        assert!(asked, "the page is asked every time");
        assert_eq!(cover_of(&ahead().unwrap()), cover);
        assert_eq!(first.0.borrow().began, began);
        assert_eq!(first.0.borrow().hold, AHEAD_HOLD);

        tick_after(&first, AHEAD_HOLD / 2);
        assert!(first.0.borrow().fading.is_none() && first.active());
        tick_after(&first, AHEAD_HOLD);
        assert!(first.0.borrow().fading.is_some() || !first.active());
        tick_after(&first, AHEAD_HOLD + FADE + Duration::from_millis(100));
        assert!(!unsafe { IsWindow(Some(cover)) }.as_bool());
        assert!(!covered(shown));
        let _ = unsafe { DestroyWindow(shown) };
    }

    #[test]
    fn the_exit_takes_the_cover_over_with_the_usual_deadline_and_an_entry_drops_it() {
        let shown = host(WS_POPUP | WS_VISIBLE, 0);
        FullscreenTransition::cover_exit(shown, false, || true);
        let cover = cover_of(&ahead().unwrap());
        let exit = FullscreenTransition::new(shown, None, false, None).unwrap();
        assert_eq!(cover_of(&exit), cover, "the same cover goes on");
        assert!(ahead().is_none());
        tick_after(&exit, AHEAD_HOLD);
        assert!(exit.0.borrow().fading.is_none());
        assert_eq!(exit.0.borrow().hold, MAX_HOLD);
        drop(exit);
        assert!(!unsafe { IsWindow(Some(cover)) }.as_bool());

        // An entry has no use for a cover put ahead of an exit.
        FullscreenTransition::cover_exit(shown, false, || true);
        let stale = cover_of(&ahead().unwrap());
        let entry = FullscreenTransition::new(shown, None, true, None).unwrap();
        assert!(!unsafe { IsWindow(Some(stale)) }.as_bool());
        assert_ne!(cover_of(&entry), stale);
        drop(entry);
        let _ = unsafe { DestroyWindow(shown) };
    }

    #[test]
    fn fullscreen_cover_expires_and_replacement_releases_native_resources() {
        struct Host(HWND);
        impl Drop for Host {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        let parent = Host(unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        });
        let placed = placement(parent.0).unwrap();
        assert!(
            placed.window.left <= placed.client.left
                && placed.window.top <= placed.client.top
                && placed.window.right >= placed.client.right
                && placed.window.bottom >= placed.client.bottom
        );
        let first = FullscreenTransition::new(parent.0, None, true, None).unwrap();
        let first_cover = first.0.borrow().cover.unwrap();
        assert!(unsafe { IsWindow(Some(first_cover)) }.as_bool());
        assert_eq!(
            unsafe { GetClassLongPtrW(first_cover, GCLP_HBRBACKGROUND) },
            unsafe { GetStockObject(BLACK_BRUSH) }.0 as usize,
            "the cover is black, not the system window-frame colour"
        );
        let second = FullscreenTransition::new(parent.0, None, true, None).unwrap();
        drop(first);
        assert!(!unsafe { IsWindow(Some(first_cover)) }.as_bool());
        let second_cover = second.0.borrow().cover.unwrap();
        second.0.borrow_mut().began = Instant::now() - Duration::from_millis(700);
        let timer = second.0.borrow().timer;
        unsafe { tick(HWND::default(), 0, timer, 0) };
        assert!(
            second.active(),
            "an elapsed cosmetic delay is not page readiness"
        );
        second.0.borrow_mut().began = Instant::now() - MAX_HOLD;
        let deadline = Instant::now() + Duration::from_secs(2);
        while second.0.borrow().cover.is_some() {
            assert!(Instant::now() < deadline, "fullscreen cover did not expire");
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                MsgWaitForMultipleObjectsEx(None, 16, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        assert!(!unsafe { IsWindow(Some(second_cover)) }.as_bool());
        assert!(TIMERS.with(|timers| timers.borrow().is_empty()));
        let closing = FullscreenTransition::new(parent.0, None, false, None).unwrap();
        let closing_cover = closing.0.borrow().cover.unwrap();
        drop(parent);
        assert!(closing.0.borrow().cover.is_none());
        assert!(!unsafe { IsWindow(Some(closing_cover)) }.as_bool());
        assert!(TIMERS.with(|timers| timers.borrow().is_empty()));
    }
}
