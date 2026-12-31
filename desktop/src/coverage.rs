//! Whether windows of other programs hide a browser window that is not the
//! one in use, so that the video being watched there can come along. Looked
//! at only while such a window is on screen; nothing is asked of the others
//! but their place.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongW, GetWindowRect, IsIconic, IsWindow, IsWindowVisible, GWL_EXSTYLE,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
};
use zephium_app::{Command, Handle};

const EVERY: Duration = Duration::from_millis(500);
/// With less of the window than this in sight, its video is taken as hidden.
const IN_SIGHT: f64 = 0.4;
const ACROSS: i32 = 16;
const DOWN: i32 = 12;

/// The windows being looked at, each with the turn it was left in.
static LEFT: Mutex<Option<HashMap<isize, u64>>> = Mutex::new(None);

/// The new turn; none when the window was already left, or already in use.
fn turn(window: isize, left: bool) -> Option<u64> {
    let mut all = LEFT.lock().unwrap_or_else(|error| error.into_inner());
    let turn = all.get_or_insert_default().entry(window).or_default();
    // Odd while the window is left; every change ends an older look-out.
    if (*turn % 2 == 1) == left {
        return None;
    }
    *turn += 1;
    Some(*turn)
}

/// The person went to another window.
pub(crate) fn left(window: isize, shell: Handle) {
    let Some(mine) = turn(window, true) else {
        return;
    };
    let looking = std::thread::Builder::new()
        .name("window-coverage".into())
        .spawn(move || {
            let (mut told, mut last) = (false, false);
            loop {
                std::thread::sleep(EVERY);
                // SAFETY: a query of a handle that may be gone.
                let live = unsafe { IsWindow(Some(HWND(window as _))) }.as_bool();
                if !live || turn_now(window) != mine {
                    return;
                }
                // Minimised or in the tray it is known to be out of sight, and
                // it comes back with the focus.
                let Some(share) = in_sight(HWND(window as _)) else {
                    return;
                };
                let covered = share < IN_SIGHT;
                // Twice in a row, so that a window passing by changes nothing.
                if covered == last && covered != told {
                    told = covered;
                    shell.dispatch(Command::SetWindowCovered(covered));
                }
                last = covered;
            }
        });
    if looking.is_err() {
        eprintln!("coverage: a window left is not looked at");
    }
}

fn turn_now(window: isize) -> u64 {
    LEFT.lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .and_then(|all| all.get(&window).copied())
        .unwrap_or_default()
}

/// The person is back in the window.
pub(crate) fn back(window: isize, shell: &Handle) {
    if turn(window, false).is_some() {
        shell.dispatch(Command::SetWindowCovered(false));
    }
}

/// How much of `window` a person can see; none while it is not on screen.
fn in_sight(window: HWND) -> Option<f64> {
    struct Search {
        window: HWND,
        above: Vec<RECT>,
    }
    unsafe extern "system" fn each(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the live local of the call below.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        if window == search.window {
            return false.into();
        }
        if hides(window) {
            let mut rect = RECT::default();
            // SAFETY: a query of a handle that may be gone, into a local.
            if unsafe { GetWindowRect(window, &mut rect) }.is_ok() {
                search.above.push(rect);
            }
        }
        true.into()
    }
    let mut rect = RECT::default();
    // SAFETY: queries of a handle that may be gone, into live locals; the
    // callback, which goes from the top window down, runs inside its call.
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        GetWindowRect(window, &mut rect).ok()?;
        let mut search = Search {
            window,
            above: Vec::new(),
        };
        // Stopping at the window itself is reported as an error.
        let _ = EnumWindows(Some(each), LPARAM(&raw mut search as isize));
        Some(share(rect, &search.above, |x, y| {
            !MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_invalid()
        }))
    }
}

/// Whether a window can hide what is under it: overlays that let the mouse
/// through, and windows of other desktops, do not.
fn hides(window: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: queries of a handle that may be gone, into a live local.
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return false;
        }
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        cloaked == 0
            && style & WS_EX_TRANSPARENT.0 == 0
            && style & (WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0)
                != (WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0)
    }
}

/// The part of `window` on a screen and under none of `above`, by points
/// spread evenly over it.
fn share(window: RECT, above: &[RECT], on_screen: impl Fn(i32, i32) -> bool) -> f64 {
    let (width, height) = (window.right - window.left, window.bottom - window.top);
    let mut seen = 0;
    for row in 0..DOWN {
        for column in 0..ACROSS {
            let x = window.left + width * (2 * column + 1) / (2 * ACROSS);
            let y = window.top + height * (2 * row + 1) / (2 * DOWN);
            let under = above.iter().any(|rect| {
                (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y)
            });
            seen += i32::from(!under && on_screen(x, y));
        }
    }
    f64::from(seen) / f64::from(ACROSS * DOWN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn a_window_is_hidden_by_what_lies_over_it_together() {
        let window = rect(0, 0, 1600, 1200);
        let screen = |x: i32, _: i32| (0..1600).contains(&x);
        assert_eq!(share(window, &[], screen), 1.0);
        // Another screen's window beside it, however large, hides nothing.
        assert_eq!(share(window, &[rect(1600, 0, 4000, 2000)], screen), 1.0);
        assert_eq!(share(window, &[rect(0, 0, 800, 1200)], screen), 0.5);
        let halves = [rect(0, 0, 800, 1200), rect(800, 0, 1600, 1200)];
        assert_eq!(share(window, &halves, screen), 0.0);
        // What hangs over the edge of the screen is not seen either.
        assert_eq!(share(rect(800, 0, 2400, 1200), &[], screen), 0.5);
        assert_eq!(share(rect(0, 0, 0, 0), &[rect(-1, -1, 1, 1)], screen), 0.0);
    }

    #[test]
    fn coming_back_ends_the_look_out_and_leaving_twice_keeps_one() {
        let window = -7;
        let first = turn(window, true).unwrap();
        assert_eq!(turn(window, true), None);
        assert!(turn(window, false).is_some());
        assert_eq!(turn(window, false), None);
        assert_ne!(turn_now(window), first);
        assert_ne!(turn(window, true), Some(first));
    }
}
