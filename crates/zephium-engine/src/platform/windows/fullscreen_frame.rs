//! The last picture of the screen, held still while a page takes it or gives it
//! back. It lives in memory only, for as long as its cover does.
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, HBITMAP, HDC, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};

use crate::fullscreen::ScreenRect;

pub(super) struct Frame {
    picture: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    /// The monitor the picture was taken of. The cover stands over all of it,
    /// so it need not move when the window does and nothing shows in between.
    pub(super) monitor: ScreenRect,
}

impl Frame {
    /// Copies the monitor the window is on. One and a half screen frames at
    /// 2560x1440, and nothing is read back: the copy goes from screen to
    /// bitmap and from there to the cover.
    pub(super) fn take(window: HWND, client: ScreenRect) -> Option<Self> {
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

    /// Draws the picture where it was taken. It never moves: where the page's
    /// content will stand is unknown before fullscreen, so the old picture
    /// dissolves into the new one instead of travelling to it.
    pub(super) fn paint(&self, target: HDC) {
        let (width, height) = (
            self.monitor.right - self.monitor.left,
            self.monitor.bottom - self.monitor.top,
        );
        // SAFETY: both contexts are live for the call.
        let _ = unsafe {
            BitBlt(
                target,
                0,
                0,
                width,
                height,
                Some(self.picture),
                0,
                0,
                SRCCOPY,
            )
        };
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{GetPixel, SetPixel};

    fn blank() -> Frame {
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
                monitor: ScreenRect {
                    left: 100,
                    top: 0,
                    right: 200,
                    bottom: 80,
                },
            }
        }
    }

    #[test]
    fn the_picture_is_drawn_where_it_was_taken() {
        let (source, target) = (blank(), blank());
        let marks = [(0, 0), (30, 20), (99, 79)];
        let red = COLORREF(0x0000_00ff);
        for (x, y) in marks {
            unsafe { SetPixel(source.picture, x, y, red) };
        }
        source.paint(target.picture);
        for (x, y) in marks {
            assert_eq!(unsafe { GetPixel(target.picture, x, y) }, red);
        }
        assert_ne!(unsafe { GetPixel(target.picture, 50, 40) }, red);
    }
}
