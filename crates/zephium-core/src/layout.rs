//! Pure window layout in top-left logical coordinates. Chrome and content tile
//! without overlap, so the two webviews never contend for the cursor, except
//! while the sidebar is hidden: then the page takes the window and the chrome
//! keeps the column's width beneath it, ready to come over it.

use crate::geometry::{Rect, Size};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Sidebar,
    /// Chrome bands the top of the window: the tab strip and the address row
    /// above the content, as in a conventional tabbed browser. The card the
    /// hidden sidebar comes over the page with keeps its own place below the
    /// band instead of beside it.
    TopBar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub sidebar_width: f64,
    pub padding: f64,
    pub gap: f64,
    /// Optional reserved title band. Native overlay controls reserve no space.
    pub caption: f64,
    /// The column is put away until the pointer asks for it.
    pub sidebar_hidden: bool,
    /// Measured bottom edge of the navigation band in either layout.
    pub chrome_top_height: f64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            sidebar_width: 240.0,
            padding: 8.0,
            gap: 8.0,
            caption: 0.0,
            sidebar_hidden: false,
            chrome_top_height: 0.0,
        }
    }
}

/// The sidebar's admitted width range, spanning the compact rail through the
/// widest expanded column.
///
/// This is the single authority. It used to be restated in the shell actor and
/// again in the privileged IPC guard, which let the rail pass the boundary
/// check and then get silently widened back by the actor, so the chrome and
/// the content region disagreed about where the sidebar ended.
pub const MIN_SIDEBAR_WIDTH: f64 = 56.0;
pub const MAX_SIDEBAR_WIDTH: f64 = 460.0;

pub fn clamp_sidebar_width(width: f64) -> f64 {
    if !width.is_finite() {
        return MIN_SIDEBAR_WIDTH;
    }
    width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
}

/// The top chrome band's admitted height range: a tab strip row, an address
/// row and the window's own padding, with headroom for larger densities and
/// fonts — and, while a panel hangs from the band, for the panel under it,
/// which the frame measures and publishes the same way. This bound only
/// refuses nonsense at the privileged boundary, as the sidebar width bound
/// does; the window's own height clamps the band inside it.
pub const MIN_TOP_CHROME_HEIGHT: f64 = 56.0;
pub const MAX_TOP_CHROME_HEIGHT: f64 = 900.0;

pub fn clamp_top_chrome_height(height: f64) -> f64 {
    if !height.is_finite() {
        return MIN_TOP_CHROME_HEIGHT;
    }
    height.clamp(MIN_TOP_CHROME_HEIGHT, MAX_TOP_CHROME_HEIGHT)
}

/// The gap the top-bar layout keeps between its band and the page. The frame
/// draws the same distance under the band, so the DOM stage starts where the
/// native content rect does.
pub const TOP_CHROME_GAP: f64 = 6.0;

/// The Work browser pane never shrinks below a usable page; the frame around
/// it is drawn by chrome from the applied rect, so clamping is safe here.
pub const MIN_WORK_PANE_WIDTH: f64 = 480.0;
pub const MIN_WORK_PANE_HEIGHT: f64 = 320.0;

/// Fits a requested Work pane rect into the window. `None` when the request
/// is not finite or the window cannot host the minimum pane.
pub fn clamp_work_pane_rect(window: Size, rect: Rect) -> Option<Rect> {
    if ![
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        window.width,
        window.height,
    ]
    .iter()
    .all(|value| value.is_finite())
        || window.width < MIN_WORK_PANE_WIDTH
        || window.height < MIN_WORK_PANE_HEIGHT
    {
        return None;
    }
    let width = rect.width.clamp(MIN_WORK_PANE_WIDTH, window.width);
    let height = rect.height.clamp(MIN_WORK_PANE_HEIGHT, window.height);
    Some(Rect::new(
        rect.x.clamp(0.0, window.width - width),
        rect.y.clamp(0.0, window.height - height),
        width,
        height,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub chrome: Rect,
    // None on an empty tab: chrome fills the inner area and renders the NTP.
    pub content: Option<Rect>,
}

/// How far past the column a hidden sidebar's chrome reaches, so the shadow
/// it casts over the page while it is shown is not cut off.
pub const HIDDEN_SHADOW_REACH: f64 = 64.0;

/// The gap a hidden sidebar's card keeps from the window's left, top and
/// bottom, and the padding it keeps inside its own edge.
pub const HIDDEN_CARD_INSET: f64 = 8.0;

/// How far from the window's left the card ends, given the width of the
/// chrome a hidden sidebar keeps beneath the page: the column and its
/// gutter, the shadow's reach, and the card's padding beyond the column.
pub fn hidden_card_edge(chrome_width: f64) -> f64 {
    (chrome_width - HIDDEN_SHADOW_REACH + 2.0 * HIDDEN_CARD_INSET).max(0.0)
}

/// Where a hidden sidebar's card stands while it is over the page: the column
/// with the inset all round it, as the frame draws it.
pub fn hidden_card(window: Size, m: Metrics) -> Rect {
    let inset = HIDDEN_CARD_INSET;
    Rect::new(
        inset,
        inset,
        (m.sidebar_width + 2.0 * inset).min((window.width - inset).max(0.0)),
        (window.height - 2.0 * inset).max(0.0),
    )
}

pub fn compute(window: Size, mode: Mode, m: Metrics, content_present: bool) -> Layout {
    match mode {
        Mode::Sidebar => sidebar(window, m, content_present),
        Mode::TopBar => topbar(window, m, content_present),
    }
}

/// Where the hidden sidebar's card stands while it is over the page, in
/// either mode. In the top-bar mode the card keeps the column's place below
/// the chrome band, so the strip and address row stay reachable above it.
pub fn peek_card(window: Size, mode: Mode, m: Metrics) -> Rect {
    match mode {
        Mode::Sidebar if m.chrome_top_height <= 0.0 => hidden_card(window, m),
        Mode::Sidebar | Mode::TopBar => {
            let inset = HIDDEN_CARD_INSET;
            let top = m.chrome_top_height.clamp(30.0, MAX_TOP_CHROME_HEIGHT) + TOP_CHROME_GAP;
            Rect::new(
                inset,
                top,
                (m.sidebar_width + 2.0 * inset).min((window.width - inset).max(0.0)),
                (window.height - top - inset).max(0.0),
            )
        }
    }
}

/// Chrome is anchored at the window's corner and draws the gutter around the
/// column itself, so its origin is the same in every shape and only its width
/// changes. Moving the origin between shapes made the whole column jump for
/// the frames between native moving the view and the frame repadding it.
fn sidebar(win: Size, m: Metrics, content_present: bool) -> Layout {
    let p = m.padding;
    let inner_h = win.height - 2.0 * p;

    if !content_present {
        return Layout {
            chrome: Rect::new(0.0, 0.0, win.width, win.height),
            content: None,
        };
    }

    // Hidden, the column keeps its width beneath the page, so it can come
    // over it without laying out again, and the page starts at the gutter.
    let chrome_width = if m.sidebar_hidden {
        (p + m.sidebar_width + HIDDEN_SHADOW_REACH).min(win.width)
    } else {
        p + m.sidebar_width
    };
    // The existing chrome view also hosts navigation above the page.
    // The native page remains in front of it in the content rectangle.
    let banded = m.chrome_top_height > 0.0;
    let chrome = Rect::new(
        0.0,
        0.0,
        if banded { win.width } else { chrome_width },
        win.height,
    );
    let content_x = if m.sidebar_hidden {
        p
    } else {
        p + m.sidebar_width + m.gap
    };
    let reserved = if banded {
        (m.chrome_top_height + TOP_CHROME_GAP - p).max(m.caption)
    } else {
        m.caption
    };
    let content = Rect::new(
        content_x,
        (p + reserved).min(win.height.max(0.0)),
        (win.width - content_x - p).max(0.0),
        (inner_h - reserved).max(0.0),
    );
    Layout {
        chrome,
        content: Some(content),
    }
}

/// The chrome band spans the window's top at the height the frame measured
/// for its tab strip and address rows, and the content tiles below it. The
/// band's own height is the frame's to publish, because its rows are the
/// frame's tokens; native only tiles around the admitted height. A window
/// too short for the band still tiles without overlap or negative sizes.
fn topbar(win: Size, m: Metrics, content_present: bool) -> Layout {
    let p = m.padding;
    if !content_present {
        return Layout {
            chrome: Rect::new(0.0, 0.0, win.width, win.height),
            content: None,
        };
    }
    let chrome_h = clamp_top_chrome_height(m.chrome_top_height).min(win.height.max(0.0));
    let chrome = Rect::new(0.0, 0.0, win.width, chrome_h);
    let content_y = chrome_h + TOP_CHROME_GAP;
    let content = Rect::new(
        p,
        content_y,
        (win.width - 2.0 * p).max(0.0),
        (win.height - content_y - p).max(0.0),
    );
    Layout {
        chrome,
        content: Some(content),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_clamp_admits_the_rail_and_rejects_nonsense() {
        assert_eq!(clamp_sidebar_width(MIN_SIDEBAR_WIDTH), MIN_SIDEBAR_WIDTH);
        assert_eq!(clamp_sidebar_width(MAX_SIDEBAR_WIDTH), MAX_SIDEBAR_WIDTH);
        assert_eq!(clamp_sidebar_width(0.0), MIN_SIDEBAR_WIDTH);
        assert_eq!(clamp_sidebar_width(10_000.0), MAX_SIDEBAR_WIDTH);
        assert_eq!(clamp_sidebar_width(f64::NAN), MIN_SIDEBAR_WIDTH);
        assert_eq!(clamp_sidebar_width(240.0), 240.0);
    }

    const M: Metrics = Metrics {
        sidebar_width: 240.0,
        padding: 8.0,
        gap: 8.0,
        caption: 0.0,
        sidebar_hidden: false,
        chrome_top_height: 0.0,
    };

    #[test]
    fn navigation_spans_the_column_and_page_in_vertical_mode() {
        let m = Metrics {
            chrome_top_height: 40.0,
            sidebar_width: 282.0,
            ..M
        };
        let win = Size::new(2560.0, 1440.0);
        let l = compute(win, Mode::Sidebar, m, true);
        assert_eq!(l.chrome, Rect::new(0.0, 0.0, 2560.0, 1440.0));
        assert_eq!(l.content, Some(Rect::new(298.0, 46.0, 2254.0, 1386.0)));
        assert_eq!(peek_card(win, Mode::Sidebar, m).y, 46.0);
    }

    #[test]
    fn a_hidden_sidebar_gives_the_page_the_window_and_waits_beneath_it() {
        let m = Metrics {
            sidebar_hidden: true,
            ..M
        };
        let l = compute(Size::new(1200.0, 800.0), Mode::Sidebar, m, true);
        assert_eq!(l.content, Some(Rect::new(8.0, 8.0, 1184.0, 784.0)));
        assert_eq!(
            l.chrome,
            Rect::new(0.0, 0.0, 248.0 + HIDDEN_SHADOW_REACH, 800.0)
        );
        // Without a page there is nothing to hide beneath.
        let empty = compute(Size::new(1200.0, 800.0), Mode::Sidebar, m, false);
        assert_eq!(empty.chrome, Rect::new(0.0, 0.0, 1200.0, 800.0));
    }

    #[test]
    fn the_hidden_card_is_the_column_with_its_inset_and_stays_in_the_window() {
        assert_eq!(
            hidden_card(Size::new(1200.0, 800.0), M),
            Rect::new(8.0, 8.0, 256.0, 784.0)
        );
        assert_eq!(
            hidden_card(Size::new(200.0, 100.0), M),
            Rect::new(8.0, 8.0, 192.0, 84.0)
        );
        // The chrome beneath a hidden 240 column is 8 + 240 + reach wide.
        let chrome = compute(
            Size::new(1200.0, 800.0),
            Mode::Sidebar,
            Metrics {
                sidebar_hidden: true,
                ..M
            },
            true,
        )
        .chrome;
        let card = hidden_card(Size::new(1200.0, 800.0), M);
        assert_eq!(hidden_card_edge(chrome.width), card.x + card.width);
        let tiny = hidden_card(Size::new(4.0, 4.0), M);
        assert_eq!((tiny.width, tiny.height), (0.0, 0.0));
    }

    #[test]
    fn a_title_band_lowers_the_page_and_leaves_the_sidebar_full_height() {
        let m = Metrics { caption: 32.0, ..M };
        let l = compute(Size::new(1200.0, 800.0), Mode::Sidebar, m, true);
        assert_eq!(l.chrome, Rect::new(0.0, 0.0, 248.0, 800.0));
        assert_eq!(l.content, Some(Rect::new(256.0, 40.0, 936.0, 752.0)));
    }

    #[test]
    fn native_overlay_controls_reserve_no_page_space() {
        let l = compute(
            Size::new(1200.0, 800.0),
            Mode::Sidebar,
            Metrics::default(),
            true,
        );
        assert_eq!(l.content, Some(Rect::new(256.0, 8.0, 936.0, 784.0)));
    }

    #[test]
    fn sidebar_with_content_tiles_without_overlap() {
        let l = compute(Size::new(1200.0, 800.0), Mode::Sidebar, M, true);
        assert_eq!(l.chrome, Rect::new(0.0, 0.0, 248.0, 800.0));
        let content = l.content.unwrap();
        assert_eq!(content, Rect::new(256.0, 8.0, 936.0, 784.0));
        // chrome right edge + gap == content left edge: no overlap.
        assert_eq!(l.chrome.x + l.chrome.width + M.gap, content.x);
    }

    #[test]
    fn empty_tab_lets_chrome_fill_the_window() {
        let l = compute(Size::new(1200.0, 800.0), Mode::Sidebar, M, false);
        assert_eq!(l.chrome, Rect::new(0.0, 0.0, 1200.0, 800.0));
        assert!(l.content.is_none());
    }

    #[test]
    fn the_chrome_origin_is_the_same_in_every_shape() {
        let window = Size::new(1200.0, 800.0);
        let with_page = compute(window, Mode::Sidebar, M, true).chrome;
        let without = compute(window, Mode::Sidebar, M, false).chrome;
        assert_eq!((with_page.x, with_page.y), (without.x, without.y));
    }

    #[test]
    fn work_pane_rect_is_fitted_into_the_window_or_refused() {
        let window = Size::new(1200.0, 800.0);
        assert_eq!(
            clamp_work_pane_rect(window, Rect::new(100.0, 80.0, 700.0, 500.0)),
            Some(Rect::new(100.0, 80.0, 700.0, 500.0))
        );
        assert_eq!(
            clamp_work_pane_rect(window, Rect::new(900.0, 700.0, 100.0, 100.0)),
            Some(Rect::new(720.0, 480.0, 480.0, 320.0))
        );
        assert_eq!(
            clamp_work_pane_rect(window, Rect::new(-50.0, -50.0, 5000.0, 5000.0)),
            Some(Rect::new(0.0, 0.0, 1200.0, 800.0))
        );
        assert_eq!(
            clamp_work_pane_rect(window, Rect::new(f64::NAN, 0.0, 600.0, 400.0)),
            None
        );
        assert_eq!(
            clamp_work_pane_rect(Size::new(400.0, 300.0), Rect::new(0.0, 0.0, 600.0, 400.0)),
            None
        );
    }

    #[test]
    fn degenerate_window_clamps_to_nonnegative() {
        let l = compute(Size::new(10.0, 10.0), Mode::Sidebar, M, true);
        let content = l.content.unwrap();
        assert!(content.width >= 0.0 && content.height >= 0.0);
        assert!(l.chrome.height >= 0.0);
    }

    #[test]
    fn the_top_chrome_clamp_admits_the_band_and_rejects_nonsense() {
        assert_eq!(
            clamp_top_chrome_height(MIN_TOP_CHROME_HEIGHT),
            MIN_TOP_CHROME_HEIGHT
        );
        assert_eq!(
            clamp_top_chrome_height(MAX_TOP_CHROME_HEIGHT),
            MAX_TOP_CHROME_HEIGHT
        );
        assert_eq!(clamp_top_chrome_height(0.0), MIN_TOP_CHROME_HEIGHT);
        assert_eq!(clamp_top_chrome_height(10_000.0), MAX_TOP_CHROME_HEIGHT);
        assert_eq!(clamp_top_chrome_height(f64::NAN), MIN_TOP_CHROME_HEIGHT);
        assert_eq!(clamp_top_chrome_height(104.0), 104.0);
    }

    const TOP: Metrics = Metrics {
        chrome_top_height: 104.0,
        ..M
    };

    #[test]
    fn top_bar_bands_the_top_and_tiles_the_content_below_it() {
        let l = compute(Size::new(1200.0, 800.0), Mode::TopBar, TOP, true);
        assert_eq!(l.chrome, Rect::new(0.0, 0.0, 1200.0, 104.0));
        let content = l.content.unwrap();
        assert_eq!(content, Rect::new(8.0, 110.0, 1184.0, 682.0));
        // chrome bottom + gap == content top: no overlap.
        assert_eq!(l.chrome.y + l.chrome.height + TOP_CHROME_GAP, content.y);
        // The content keeps the window's padding on its other three sides.
        assert_eq!(content.x, TOP.padding);
        assert_eq!(content.y + content.height + TOP.padding, 800.0);
    }

    #[test]
    fn top_bar_without_a_page_lets_chrome_fill_the_window() {
        let l = compute(Size::new(1200.0, 800.0), Mode::TopBar, TOP, false);
        assert_eq!(l.chrome, Rect::new(0.0, 0.0, 1200.0, 800.0));
        assert!(l.content.is_none());
    }

    #[test]
    fn a_degenerate_window_clamps_the_top_bar_to_nonnegative() {
        let l = compute(Size::new(10.0, 10.0), Mode::TopBar, TOP, true);
        let content = l.content.unwrap();
        assert!(content.width >= 0.0 && content.height >= 0.0);
        assert!(l.chrome.height >= 0.0 && l.chrome.height <= 10.0);
    }

    #[test]
    fn the_top_bar_card_stands_below_the_band() {
        let card = peek_card(Size::new(1200.0, 800.0), Mode::TopBar, TOP);
        assert_eq!(card, Rect::new(8.0, 110.0, 256.0, 682.0));
        // Both layouts keep the navigation row above the card.
        assert_eq!(
            peek_card(Size::new(1200.0, 800.0), Mode::Sidebar, TOP),
            card
        );
        assert_eq!(
            peek_card(Size::new(1200.0, 800.0), Mode::Sidebar, M),
            hidden_card(Size::new(1200.0, 800.0), M)
        );
    }
}
