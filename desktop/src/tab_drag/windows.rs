//! The system side of a carried tab: where the cursor is, which browser window
//! is under it, and the card, a layered window that takes no focus and no
//! pointer. It is drawn here because the page covers the chrome and the chrome
//! ends at its own window.

use std::cell::Cell;

use tauri::{AppHandle, Manager, PhysicalPosition};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GdiFlush,
    GetMonitorInfoW, MonitorFromPoint, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA,
    AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FONT_OUTPUT_PRECISION, HDC, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, EnumWindows, GetAncestor, GetCursorPos, GetWindowLongPtrW,
    GetWindowRect, IsIconic, IsWindowVisible, SetWindowPos, ShowWindow, UpdateLayeredWindow,
    GA_ROOTOWNER, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::{leave, preview, tell, DragCard, Over, TabDrag};

thread_local! {
    /// The card of the drag under way, on the UI thread.
    static CARD: Cell<isize> = const { Cell::new(0) };
    // The title, icon and colours are fixed for the lifetime of this drag.
    static PAINTED: Cell<Option<(u32, bool)>> = const { Cell::new(None) };
}

/// What this drag has done to the system.
#[derive(Clone, Copy, Default)]
pub(super) struct Carried {
    own: bool,
    /// Where the travelling window was, and where in it the cursor holds it.
    start: Option<(PhysicalPosition<i32>, bool)>,
    grab: (i32, i32),
}

pub(super) fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: an out pointer to a live value.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

/// The cursor in the logical pixels of the window labelled `label`.
pub(super) fn point_in(app: &AppHandle, label: &str) -> Option<(f64, f64)> {
    let window = app.get_webview_window(label)?;
    let (x, y) = cursor()?;
    let at = window.inner_position().ok()?;
    let scale = window.scale_factor().ok()?;
    Some((f64::from(x - at.x) / scale, f64::from(y - at.y) / scale))
}

struct Seek {
    point: POINT,
    skip: [isize; 2],
    found: isize,
}

unsafe extern "system" fn seek(
    window: HWND,
    data: windows::Win32::Foundation::LPARAM,
) -> windows::core::BOOL {
    // SAFETY: `data` is the `Seek` on the stack of `window_at` for this walk.
    let seek = unsafe { &mut *(data.0 as *mut Seek) };
    // SAFETY: plain reads of a window the walk handed out, into live values.
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return true.into();
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        if cloaked != 0 || style & WS_EX_TRANSPARENT.0 != 0 {
            return true.into();
        }
        let mut rect = RECT::default();
        if DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
        .is_err()
            && GetWindowRect(window, &mut rect).is_err()
        {
            return true.into();
        }
        let POINT { x, y } = seek.point;
        if x < rect.left || x >= rect.right || y < rect.top || y >= rect.bottom {
            return true.into();
        }
        // A window's own popups, its caption among them, count as it.
        let root = GetAncestor(window, GA_ROOTOWNER).0 as isize;
        if seek.skip.contains(&root) {
            return true.into();
        }
        seek.found = root;
    }
    false.into()
}

/// The frontmost window at `point`, the card and `skip` aside.
fn window_at(point: (i32, i32), skip: isize) -> isize {
    let mut found = Seek {
        point: POINT {
            x: point.0,
            y: point.1,
        },
        skip: [CARD.get(), skip],
        found: 0,
    };
    // SAFETY: the callback only uses `found` while this call is on the stack.
    let _ = unsafe {
        EnumWindows(
            Some(seek),
            windows::Win32::Foundation::LPARAM((&raw mut found) as isize),
        )
    };
    found.found
}

fn handle(app: &AppHandle, label: &str) -> isize {
    app.get_webview_window(label)
        .and_then(|window| window.hwnd().ok())
        .map_or(0, |window| window.0 as isize)
}

pub(super) fn moved(app: &AppHandle, source: &str, own: bool) {
    let Some(state) = app.try_state::<TabDrag>() else {
        return;
    };
    let Some((lone, folder, takers, mut carried)) = state.slot().as_ref().and_then(|drag| {
        (drag.source == source).then(|| {
            (
                drag.lone,
                drag.card.count.is_some(),
                drag.takers.clone(),
                drag.window.unwrap_or_default(),
            )
        })
    }) else {
        return;
    };
    let Some(point) = cursor() else {
        return;
    };
    carried.own = own;
    if lone && !own {
        travel(app, source, point, &mut carried);
    }
    let root = window_at(point, if lone { handle(app, source) } else { 0 });
    let over = app
        .webview_windows()
        .keys()
        .filter(|label| crate::secondary_windows::is_browser(label))
        .find(|label| root != 0 && handle(app, label) == root)
        .map_or(Over::Nothing, |label| {
            if label == source || takers.contains(label) {
                Over::Window(label.clone())
            } else {
                Over::Closed
            }
        });
    let (left, on_list) = {
        let mut slot = state.slot();
        let Some(drag) = slot.as_mut() else {
            return;
        };
        let left = (drag.over != over).then(|| std::mem::replace(&mut drag.over, over.clone()));
        if left.is_some() {
            drag.spot = None;
            drag.aimed = false;
        }
        drag.window = Some(carried);
        let on_list = drag.spot.is_some_and(|spot| spot.on_list);
        (left, (on_list, drag.number))
    };
    let (on_list, number) = on_list;
    if let Some(left) = left {
        leave(app, source, &left);
    }
    if let Over::Window(label) = &over {
        if let Some((x, y)) = point_in(app, label) {
            // The window it left draws its own lists.
            if label != source {
                tell(app, label, Some((x, y, number)));
            }
            // A folder splits no page, so none is previewed for it.
            let aside = folder || on_list || (own && label == source);
            preview(
                app,
                label,
                (!aside).then(|| crate::window_point(x, y)).flatten(),
            );
        }
    }
    redraw(app);
}

/// Carries the window with its only tab.
fn travel(app: &AppHandle, source: &str, point: (i32, i32), carried: &mut Carried) {
    let Some(window) = app.get_webview_window(source) else {
        return;
    };
    if carried.start.is_none() {
        let (Ok(at), Ok(size), Ok(maximized)) = (
            window.outer_position(),
            window.outer_size(),
            window.is_maximized(),
        ) else {
            return;
        };
        let mut grab = (point.0 - at.x, point.1 - at.y);
        if maximized {
            if window.unmaximize().is_err() {
                return;
            }
            // Held at the same share of its width, now smaller.
            if let Ok(restored) = window.outer_size() {
                grab.0 = (i64::from(grab.0) * i64::from(restored.width)
                    / i64::from(size.width.max(1))) as i32;
            }
        }
        carried.start = Some((at, maximized));
        carried.grab = grab;
    }
    let _ = window.set_position(PhysicalPosition::new(
        point.0 - carried.grab.0,
        point.1 - carried.grab.1,
    ));
}

pub(super) fn finish(app: &AppHandle, source: &str, carried: Option<Carried>, undo: bool) {
    let card = CARD.replace(0);
    PAINTED.set(None);
    if card != 0 {
        // SAFETY: made on this thread by `card_window`, and forgotten above.
        let _ = unsafe { DestroyWindow(HWND(card as _)) };
    }
    let Some((at, maximized)) = carried.and_then(|carried| carried.start) else {
        return;
    };
    if !undo {
        return;
    }
    if let Some(window) = app.get_webview_window(source) {
        let _ = if maximized {
            window.maximize()
        } else {
            window.set_position(at)
        };
    }
}

fn hide() {
    let card = CARD.get();
    if card != 0 {
        // SAFETY: the card lives until this thread ends the drag.
        let _ = unsafe { ShowWindow(HWND(card as _), SW_HIDE) };
    }
}

/// Shows, moves or hides the card for where the drag now stands.
pub(super) fn redraw(app: &AppHandle) {
    let Some(state) = app.try_state::<TabDrag>() else {
        return;
    };
    let Some(shown) = state.slot().as_ref().map(|drag| {
        let own = drag.window.is_none_or(|carried| carried.own);
        // A travelling window is its own card until it reaches another list.
        let on_list = drag.spot.is_some_and(|spot| spot.on_list);
        let seen = !own
            && (!drag.lone
                || on_list && matches!(&drag.over, Over::Window(label) if *label != drag.source));
        let opens = !on_list && !drag.aimed && drag.over != Over::Closed;
        seen.then(|| (drag.card.clone(), opens))
    }) else {
        return;
    };
    match (shown, cursor()) {
        (Some((card, opens)), Some(point)) => {
            if draw(point, &card, opens).is_none() {
                hide();
            }
        }
        _ => hide(),
    }
}

/// Top-down BGRA pixels, premultiplied when shown.
struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
}

fn bgra([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

impl Canvas<'_> {
    fn fill(&mut self, left: i32, top: i32, width: i32, height: i32, color: [u8; 3]) {
        for y in top.max(0)..(top + height).min(self.height) {
            for x in left.max(0)..(left + width).min(self.width) {
                self.pixels[(y * self.width + x) as usize] = bgra(color);
            }
        }
    }

    /// `icon` scaled into a square, over what is already there.
    fn icon(&mut self, left: i32, top: i32, side: i32, icon: &super::DragIcon) {
        for y in 0..side {
            for x in 0..side {
                let (from_x, from_y) = (x * icon.side as i32 / side, y * icon.side as i32 / side);
                let at = (from_y * icon.side as i32 + from_x) as usize * 4;
                let Some(&[r, g, b, a]) = icon.rgba.get(at..at + 4) else {
                    continue;
                };
                let (x, y) = (left + x, top + y);
                if x < 0 || y < 0 || x >= self.width || y >= self.height {
                    continue;
                }
                let pixel = &mut self.pixels[(y * self.width + x) as usize];
                let mix = |new: u8, shift: u32| {
                    let old = (*pixel >> shift) & 0xff;
                    (u32::from(new) * u32::from(a) + old * (255 - u32::from(a))) / 255
                };
                *pixel = mix(r, 16) << 16 | mix(g, 8) << 8 | mix(b, 0);
            }
        }
    }

    /// The mark of a tab whose site has no icon.
    fn ring(&mut self, left: i32, top: i32, side: i32, color: [u8; 3]) {
        let radius = side as f32 / 2.0 - 1.0;
        for y in top.max(0)..(top + side).min(self.height) {
            for x in left.max(0)..(left + side).min(self.width) {
                let dx = (x - left) as f32 + 0.5 - side as f32 / 2.0;
                let dy = (y - top) as f32 + 0.5 - side as f32 / 2.0;
                if (dx.hypot(dy) - radius).abs() < 0.8 {
                    self.pixels[(y * self.width + x) as usize] = bgra(color);
                }
            }
        }
    }

    /// Cuts the card's rounded shape out of the painted pixels and lays a soft
    /// shadow around it.
    fn shape(&mut self, margin: i32, radius: f32, spread: f32) {
        let (half_w, half_h) = (
            (self.width - 2 * margin) as f32 / 2.0,
            (self.height - 2 * margin) as f32 / 2.0,
        );
        let distance = |x: f32, y: f32| {
            let dx = ((x - self.width as f32 / 2.0).abs() - (half_w - radius)).max(0.0);
            let dy = ((y - self.height as f32 / 2.0).abs() - (half_h - radius)).max(0.0);
            dx.hypot(dy) - radius
        };
        for y in 0..self.height {
            for x in 0..self.width {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let inside = (0.5 - distance(px, py)).clamp(0.0, 1.0);
                // The shadow falls a little below the card.
                let away = distance(px, py - spread / 4.0).max(0.0);
                let shadow = 0.28 * (1.0 - away / spread).max(0.0).powi(2);
                let alpha = inside + shadow * (1.0 - inside);
                let pixel = &mut self.pixels[(y * self.width + x) as usize];
                let part = |shift: u32| (((*pixel >> shift) & 0xff) as f32 * inside) as u32;
                *pixel = ((alpha * 255.0) as u32) << 24 | part(16) << 16 | part(8) << 8 | part(0);
            }
        }
    }
}

/// Text in one line, returning the width it took.
fn write_text(dc: HDC, text: &str, rect: &mut RECT, color: [u8; 3], measure: bool) -> i32 {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return 0;
    }
    let [r, g, b] = color;
    let mut format = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
    if measure {
        format |= DT_CALCRECT;
    }
    // SAFETY: a live memory DC, its selected font and bitmap, and owned text.
    unsafe {
        SetTextColor(
            dc,
            COLORREF(u32::from(b) << 16 | u32::from(g) << 8 | u32::from(r)),
        );
        DrawTextW(dc, &mut wide, rect, format);
    }
    rect.right - rect.left
}

fn font(height: i32, weight: i32) -> windows::Win32::Graphics::Gdi::HFONT {
    // SAFETY: constant arguments and a static face name.
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            FONT_OUTPUT_PRECISION(0),
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        )
    }
}

fn card_window() -> Option<HWND> {
    let kept = CARD.get();
    if kept != 0 {
        return Some(HWND(kept as _));
    }
    // SAFETY: a system class, no parent, no state of ours behind it.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .ok()?;
    CARD.set(window.0 as isize);
    Some(window)
}

const BODY_LINES: [i32; 5] = [94, 88, 97, 62, 91];

fn draw(cursor: (i32, i32), card: &DragCard, opens: bool) -> Option<()> {
    let window = card_window()?;
    let at = POINT {
        x: cursor.0,
        y: cursor.1,
    };
    let (mut dpi, mut unused) = (96, 96);
    let mut monitor_info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a monitor handle the system just named, and live out pointers.
    unsafe {
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
        if !GetMonitorInfoW(monitor, &mut monitor_info).as_bool() {
            return None;
        }
    }
    let scale = f64::from(dpi) / 96.0;
    let px = |logical: i32| (f64::from(logical) * scale).round() as i32;
    let margin = px(18);
    let (width, header) = (px(270), px(38));
    let body = if opens { px(112) } else { 0 };
    let (full_w, full_h) = (width + 2 * margin, header + body + 2 * margin);
    // Below the cursor and a little to its left, kept on its screen.
    let work = monitor_info.rcWork;
    let left = (cursor.0 - px(24))
        .min(work.right - width - px(6))
        .max(work.left + px(6));
    let top = (cursor.1 + px(12))
        .min(work.bottom - header - body - px(6))
        .max(work.top + px(6));
    if PAINTED.get() == Some((dpi, opens)) {
        // SAFETY: this thread owns the layered window and its retained bitmap.
        return unsafe {
            SetWindowPos(
                window,
                Some(HWND_TOPMOST),
                left - margin,
                top - margin,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
        .ok();
    }

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: full_w,
            biHeight: -full_h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the DC, bitmap and fonts are made, selected and deleted here; the
    // pixel slice covers exactly the bitmap just made and ends before it.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            return None;
        };
        let previous_bitmap = SelectObject(dc, bitmap.into());
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (full_w * full_h) as usize);
        let mut canvas = Canvas {
            pixels,
            width: full_w,
            height: full_h,
        };
        canvas.fill(0, 0, full_w, full_h, card.panel);
        if body > 0 {
            canvas.fill(margin, margin + header, width, body, card.page);
            for (row, share) in BODY_LINES.iter().enumerate() {
                canvas.fill(
                    margin + px(14),
                    margin + header + px(16) + row as i32 * px(17),
                    (width - px(28)) * share / 100,
                    px(7),
                    card.line,
                );
            }
        }
        let icon_top = margin + (header - px(16)) / 2;
        if card.count.is_some() {
            // A folder's outline.
            let (x, y) = (margin + px(11), icon_top);
            canvas.fill(x + px(1), y + px(3), px(5), px(2), card.text);
            canvas.fill(x + px(1), y + px(5), px(14), px(8), card.text);
            canvas.fill(x + px(2), y + px(6), px(12), px(6), card.panel);
        } else if let Some(icon) = &card.icon {
            canvas.icon(margin + px(11), icon_top, px(16), icon);
        } else {
            canvas.ring(margin + px(12), icon_top + px(1), px(14), card.muted);
        }
        let new_window = opens.then(|| crate::menu_text::label("New Window"));
        let note = card.count.as_deref().or(new_window.as_deref());
        let bold = font(px(13), 600);
        let small = font(px(12), 400);
        SetBkMode(dc, TRANSPARENT);
        let previous_font = SelectObject(dc, small.into());
        let row = RECT {
            left: margin + px(36),
            top: margin,
            right: margin + width - px(13),
            bottom: margin + header,
        };
        let note_width = note.map_or(0, |note| {
            let mut measured = row;
            write_text(dc, note, &mut measured, card.muted, true)
        });
        if let Some(note) = note {
            let mut at = row;
            at.left = row.right - note_width;
            write_text(dc, note, &mut at, card.muted, false);
        }
        SelectObject(dc, bold.into());
        let mut title = row;
        if note_width > 0 {
            title.right -= note_width + px(10);
        }
        write_text(dc, &card.title, &mut title, card.text, false);
        let _ = GdiFlush();
        canvas.shape(margin, px(12) as f32, px(16) as f32);

        let position = POINT {
            x: left - margin,
            y: top - margin,
        };
        let size = SIZE {
            cx: full_w,
            cy: full_h,
        };
        let origin = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let shown = UpdateLayeredWindow(
            window,
            None,
            Some(&position),
            Some(&size),
            Some(dc),
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(dc, previous_font);
        SelectObject(dc, previous_bitmap);
        let _ = DeleteObject(bold.into());
        let _ = DeleteObject(small.into());
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        shown.ok()?;
        PAINTED.set(Some((dpi, opens)));
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_round_opaque_inside_and_shadowed_outside() {
        let mut pixels = vec![bgra([200, 100, 50]); 60 * 60];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            width: 60,
            height: 60,
        };
        canvas.shape(10, 8.0, 8.0);
        assert_eq!(pixels[30 * 60 + 30], 0xffc8_6432);
        // The corner is cut away: at most shadow, and none of the fill.
        assert_eq!(pixels[10 * 60 + 10] & 0x00ff_ffff, 0);
        // Beyond the shadow there is nothing at all.
        assert_eq!(pixels[0], 0);
    }
}
