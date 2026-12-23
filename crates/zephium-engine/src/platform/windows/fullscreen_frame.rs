//! The last picture of the window, stretched while a page takes the screen or
//! gives it back. It lives in memory only, for as long as its cover does.
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
    ExcludeClipRect, FillRect, GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject,
    SetStretchBltMode, StretchBlt, COLORONCOLOR, HBITMAP, HDC, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};

use crate::fullscreen::ScreenRect;

const STRETCH: Duration = Duration::from_millis(200);
/// What the cover does not draw: a colour no page is likely to show.
pub(super) const CLEAR: COLORREF = COLORREF(0x0003_0201);

pub(super) struct Frame {
    picture: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    /// The monitor the picture was taken of. The cover stands over all of it,
    /// so it need not move when the window does and nothing shows in between.
    pub(super) monitor: ScreenRect,
    /// Where the window stood in it.
    from: ScreenRect,
    /// Since the window first left that place.
    moved: Option<Instant>,
    /// A page is giving the screen back: what lies around the window is no
    /// longer in the picture, and shows through.
    pub(super) leaving: bool,
}

impl Frame {
    /// Copies the monitor the window is on. One and a half screen frames at
    /// 2560x1440, and nothing is read back: the copy goes from screen to
    /// bitmap and from there to the cover.
    pub(super) fn take(window: HWND, client: ScreenRect, leaving: bool) -> Option<Self> {
        let monitor = monitor(window)?;
        // A window across two monitors has no one picture; it dims instead.
        if client.left < monitor.left
            || client.top < monitor.top
            || client.right > monitor.right
            || client.bottom > monitor.bottom
        {
            return None;
        }
        let (width, height) = (monitor.right - monitor.left, monitor.bottom - monitor.top);
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return None;
            }
            let picture = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(picture, bitmap.into());
            // Owns the handles from here, so a refused copy still frees them.
            let frame = Self {
                picture,
                bitmap,
                previous,
                monitor,
                from: client,
                moved: None,
                leaving,
            };
            let copied = !picture.is_invalid()
                && !bitmap.is_invalid()
                && BitBlt(
                    picture,
                    0,
                    0,
                    width,
                    height,
                    Some(screen),
                    monitor.left,
                    monitor.top,
                    SRCCOPY,
                )
                .is_ok();
            ReleaseDC(None, screen);
            copied.then_some(frame)
        }
    }

    /// Starts the stretch once, when the window first takes another place.
    pub(super) fn follow(&mut self, client: ScreenRect, now: Instant) {
        if self.moved.is_none() && client != self.from {
            self.moved = Some(now);
        }
    }

    /// How much of the way is done. Without system animations, all of it.
    pub(super) fn progress(&self, now: Instant, animate: bool) -> f64 {
        match self.moved {
            None => 0.0,
            Some(_) if !animate => 1.0,
            Some(start) => {
                (now.duration_since(start).as_secs_f64() / STRETCH.as_secs_f64()).min(1.0)
            }
        }
    }

    pub(super) fn settled(&self, now: Instant, animate: bool) -> bool {
        self.moved.is_none() || self.progress(now, animate) >= 1.0
    }

    /// Draws the picture on its way to `client`. Every pixel is drawn once, so
    /// nothing flickers: the window's picture, then what stands around it.
    pub(super) fn paint(&self, target: HDC, client: ScreenRect, progress: f64) {
        let at = between(self.from, client, progress);
        let local = |rect: ScreenRect| RECT {
            left: rect.left - self.monitor.left,
            top: rect.top - self.monitor.top,
            right: rect.right - self.monitor.left,
            bottom: rect.bottom - self.monitor.top,
        };
        let (from, at, whole) = (local(self.from), local(at), local(self.monitor));
        unsafe {
            SetStretchBltMode(target, COLORONCOLOR);
            let _ = StretchBlt(
                target,
                at.left,
                at.top,
                at.right - at.left,
                at.bottom - at.top,
                Some(self.picture),
                from.left,
                from.top,
                from.right - from.left,
                from.bottom - from.top,
                SRCCOPY,
            );
            ExcludeClipRect(target, at.left, at.top, at.right, at.bottom);
            if self.leaving {
                let clear = CreateSolidBrush(CLEAR);
                FillRect(target, &whole, clear);
                let _ = DeleteObject(clear.into());
            } else {
                let _ = BitBlt(
                    target,
                    0,
                    0,
                    whole.right,
                    whole.bottom,
                    Some(self.picture),
                    0,
                    0,
                    SRCCOPY,
                );
            }
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.picture, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.picture);
        }
    }
}

pub(super) fn monitor(window: HWND) -> Option<ScreenRect> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    }
    .as_bool()
    .then(|| screen_rect(info.rcMonitor))
}

pub(super) fn screen_rect(rect: RECT) -> ScreenRect {
    ScreenRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

/// Quick to leave and soft to arrive.
fn between(from: ScreenRect, to: ScreenRect, progress: f64) -> ScreenRect {
    let eased = 1.0 - (1.0 - progress).powi(3);
    let edge = |from: i32, to: i32| from + (f64::from(to - from) * eased).round() as i32;
    ScreenRect {
        left: edge(from.left, to.left),
        top: edge(from.top, to.top),
        right: edge(from.right, to.right),
        bottom: edge(from.bottom, to.bottom),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{GetPixel, SelectClipRgn, SetPixel};

    const WINDOW: ScreenRect = ScreenRect {
        left: 20,
        top: 10,
        right: 60,
        bottom: 40,
    };
    const SCREEN: ScreenRect = ScreenRect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 80,
    };

    fn blank(moved: Option<Instant>) -> Frame {
        unsafe {
            let screen = GetDC(None);
            let picture = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, 100, 80);
            let previous = SelectObject(picture, bitmap.into());
            ReleaseDC(None, screen);
            Frame {
                picture,
                bitmap,
                previous,
                monitor: SCREEN,
                from: WINDOW,
                moved,
                leaving: false,
            }
        }
    }

    #[test]
    fn the_stretch_runs_from_the_window_to_the_screen_without_overshoot() {
        assert_eq!(between(WINDOW, SCREEN, 0.0), WINDOW);
        assert_eq!(between(WINDOW, SCREEN, 1.0), SCREEN);
        let mut last = WINDOW;
        for step in 1..=20 {
            let next = between(WINDOW, SCREEN, f64::from(step) / 20.0);
            assert!(next.left <= last.left && next.right >= last.right);
            assert!(next.top <= last.top && next.bottom >= last.bottom);
            last = next;
        }
    }

    #[test]
    fn it_starts_when_the_window_moves_and_only_once() {
        let now = Instant::now();
        let mut frame = blank(None);
        frame.follow(WINDOW, now);
        assert_eq!(frame.progress(now + STRETCH, true), 0.0);
        assert!(
            frame.settled(now, true),
            "a window that stays has no way to go"
        );
        frame.follow(SCREEN, now);
        frame.follow(WINDOW, now + STRETCH / 2);
        assert!(!frame.settled(now + STRETCH / 2, true));
        assert!(frame.settled(now + STRETCH, true));
        // Without system animations there is no motion to wait for.
        assert_eq!(frame.progress(now, false), 1.0);
    }

    #[test]
    fn the_window_grows_over_what_stood_around_it() {
        let (inside, around) = (COLORREF(0x0000_00ff), COLORREF(0x00ff_0000));
        let mut source = blank(None);
        let target = blank(None);
        let pixel = |x, y| unsafe { GetPixel(target.picture, x, y) };
        for y in 0..80 {
            for x in 0..100 {
                let color = if (20..60).contains(&x) && (10..40).contains(&y) {
                    inside
                } else {
                    around
                };
                unsafe { SetPixel(source.picture, x, y, color) };
            }
        }
        // A window's own context starts each painting unclipped.
        let painted = |source: &Frame, target: &Frame, progress| {
            source.paint(target.picture, SCREEN, progress);
            unsafe { SelectClipRgn(target.picture, None) };
        };
        painted(&source, &target, 0.0);
        assert_eq!(
            (pixel(30, 20), pixel(5, 5), pixel(90, 70)),
            (inside, around, around)
        );
        let target = blank(None);
        painted(&source, &target, 1.0);
        for (x, y) in [(0, 0), (99, 0), (50, 40), (99, 79)] {
            assert_eq!(unsafe { GetPixel(target.picture, x, y) }, inside);
        }
        // On the way back the picture says nothing about what is around it.
        source.leaving = true;
        let target = blank(None);
        painted(&source, &target, 0.0);
        assert_eq!(unsafe { GetPixel(target.picture, 5, 5) }, CLEAR);
        assert_eq!(unsafe { GetPixel(target.picture, 30, 20) }, inside);
    }
}
