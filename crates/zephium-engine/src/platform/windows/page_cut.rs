//! What a page window shows of itself: rounded corners, the stage's edge
//! while panes move, and holes under the panels and menu chrome has over it.
//! Through a hole the chrome composites over the window's own material, as it
//! does beside the page. One place builds the region, so no cut overwrites
//! another.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, HRGN, RGN_AND,
    RGN_DIFF,
};

use crate::card_geometry::PixelRect;

/// A region has no anti-aliasing, so chrome over the page is cut this far
/// inside a surface's edge, the hole under it too, and the rim between the two
/// cuts and the edge is drawn smooth on the page's layer. In logical pixels.
pub(super) const RIM: f64 = 1.0;

/// The rim in the window's pixels.
pub(super) fn rim_pixels(scale: f64) -> i32 {
    ((RIM * scale).round() as i32).max(1)
}

/// Where chrome is cut for a surface with corner `diameter`: inside the rim,
/// its corners concentric with the surface's own.
pub(super) fn inside(
    (x, y, width, height): PixelRect,
    diameter: i32,
    rim: i32,
) -> (PixelRect, i32) {
    let twice = rim.saturating_mul(2);
    let rect = (
        x.saturating_add(rim),
        y.saturating_add(rim),
        width.saturating_sub(twice),
        height.saturating_sub(twice),
    );
    (rect, diameter.saturating_sub(twice).max(1))
}

/// A page's cut beyond its rounded corners. Holes are in the page's own
/// pixels, each with its corner diameter: one for a panel, one for a menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PageCut {
    /// The part of the page inside the stage (left, top, right, bottom), while
    /// a pane is moving past its edge.
    pub inside: Option<(i32, i32, i32, i32)>,
    pub holes: [Option<(PixelRect, i32)>; 2],
}

/// Where `surface` falls on `page`, both in the parent's pixels, drawn in by
/// `inset`, in the page's pixels; `None` when they do not meet. It may reach
/// past the page: cut off there first, its corners would be rounded at the
/// page's edge and leave slivers of page under the surface.
pub(super) fn hole(page: PixelRect, surface: PixelRect, inset: i32) -> Option<PixelRect> {
    let x = surface.0.saturating_add(inset).saturating_sub(page.0);
    let y = surface.1.saturating_add(inset).saturating_sub(page.1);
    let width = surface.2.saturating_sub(inset.saturating_mul(2));
    let height = surface.3.saturating_sub(inset.saturating_mul(2));
    let meets = width > 0
        && height > 0
        && x < page.2
        && y < page.3
        && x.saturating_add(width) > 0
        && y.saturating_add(height) > 0;
    meets.then_some((x, y, width, height))
}

/// Gives `container`, `size` pixels, its region. A square page with nothing
/// cut has none at all. False when Windows refused, leaving the old region.
pub(super) fn shape(container: HWND, size: (i32, i32), radius: i32, cut: PageCut) -> bool {
    let (width, height) = size;
    if radius == 0 && cut == PageCut::default() {
        // SAFETY: dropping a window's region hands nothing to delete.
        return unsafe { SetWindowRgn(container, None, true) } != 0;
    }
    // SAFETY: every region made here is combined and deleted on this thread;
    // the system owns the final one only when SetWindowRgn succeeds.
    unsafe {
        let rounded = |x: i32, y: i32, right: i32, bottom: i32, diameter: i32| {
            if diameter == 0 {
                CreateRectRgn(x, y, right, bottom)
            } else {
                CreateRoundRectRgn(
                    x,
                    y,
                    right.saturating_add(1),
                    bottom.saturating_add(1),
                    diameter,
                    diameter,
                )
            }
        };
        let region = rounded(0, 0, width, height, radius);
        if region.0.is_null() {
            return false;
        }
        let combine = |piece: HRGN, mode| {
            if piece.0.is_null() {
                return false;
            }
            let combined = CombineRgn(Some(region), Some(region), Some(piece), mode).0 != 0;
            let _ = DeleteObject(piece.into());
            combined
        };
        let mut whole = true;
        if let Some((left, top, right, bottom)) = cut.inside {
            whole &= combine(rounded(left, top, right, bottom, radius), RGN_AND);
        }
        for (rect, diameter) in cut.holes.into_iter().flatten() {
            let (x, y, w, h) = rect;
            whole &= combine(
                rounded(x, y, x.saturating_add(w), y.saturating_add(h), diameter),
                RGN_DIFF,
            );
        }
        if !whole || SetWindowRgn(container, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::Graphics::Gdi::{GetWindowRgn, PtInRegion, RGN_ERROR};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    #[test]
    fn a_hole_lies_inside_the_surface_and_the_page() {
        let page = (100, 50, 800, 600);
        assert_eq!(
            hole(page, (700, 40, 364, 200), 2),
            Some((602, -8, 360, 196))
        );
        assert_eq!(hole(page, (300, 100, 100, 80), 2), Some((202, 52, 96, 76)));
        // Beside the page, or too thin to have an inside: no hole.
        assert_eq!(hole(page, (0, 0, 90, 700), 2), None);
        assert_eq!(hole(page, (300, 100, 4, 80), 2), None);
    }

    #[test]
    fn chrome_and_the_hole_under_it_are_cut_on_one_line_inside_the_rim() {
        // 100, 125, 150 and 200 percent.
        assert_eq!([1.0, 1.25, 1.5, 2.0].map(rim_pixels), [1, 1, 2, 2]);
        let surface = (300, 100, 364, 200);
        let (rect, diameter) = inside(surface, 36, 1);
        assert_eq!((rect, diameter), ((301, 101, 362, 198), 34));
        assert_eq!(hole((0, 0, 800, 600), surface, 1), Some(rect));
        // A square surface keeps a diameter a region accepts.
        assert_eq!(inside(surface, 1, 1).1, 1);
    }

    #[test]
    fn the_region_carries_corners_edge_and_holes_together() {
        // SAFETY: a hidden window of this test's own, destroyed below.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                200,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let region = || {
            // SAFETY: an owned scratch region read back from the live window.
            unsafe {
                let copy = CreateRectRgn(0, 0, 0, 0);
                (GetWindowRgn(window, copy) != RGN_ERROR).then_some(copy)
            }
        };
        let shown = |x, y| {
            let copy = region().unwrap();
            // SAFETY: the scratch region above, deleted after the question.
            unsafe {
                let inside = PtInRegion(copy, x, y).as_bool();
                let _ = DeleteObject(copy.into());
                inside
            }
        };
        let cut = PageCut {
            inside: Some((0, 0, 150, 100)),
            holes: [Some(((40, 20, 60, 40), 8)), None],
        };
        assert!(shape(window, (200, 100), 20, cut));
        assert!(shown(20, 50), "the page itself");
        assert!(!shown(0, 0), "its rounded corner");
        assert!(!shown(70, 40), "under the panel");
        assert!(!shown(170, 50), "past the stage");
        assert!(shown(40, 20), "the hole's rounded corner stays page");
        assert!(shape(window, (200, 100), 20, PageCut::default()));
        assert!(shown(70, 40) && shown(170, 50), "the whole page comes back");
        assert!(shape(window, (200, 100), 0, PageCut::default()));
        assert!(region().is_none(), "a square page has no region");
        // SAFETY: the test's own window.
        let _ = unsafe { DestroyWindow(window) };
    }
}
