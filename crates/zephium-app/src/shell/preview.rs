//! A quick look at a link: a tab of its own that is shown over the page
//! which asked, instead of being switched to. Chrome closes it as it closes
//! any tab, and keeps it by switching to it.

use super::*;
use zephium_core::geometry::Rect;

/// The look's share of the page area, and the header chrome draws above it.
const WIDTH: f64 = 0.82;
const HEIGHT: f64 = 0.88;
const HEADER: f64 = 44.0;

#[derive(Clone, Copy)]
pub(super) struct Preview {
    window: WindowId,
    pub(super) tab: ItemId,
    pub(super) opener: ItemId,
}

impl Shell {
    pub(super) fn open_preview(&mut self, opener: ItemId, url: &str) {
        let Some((window, space)) = self
            .windows
            .focused()
            .filter(|window| window.active == Some(opener))
            .map(|window| (window.id, window.space))
        else {
            return;
        };
        let web = url.starts_with("https://") || url.starts_with("http://");
        if !web
            || !navigation::is_allowed_str(url)
            || self.preview.is_some()
            || self.active_browser_page().is_some()
        {
            return;
        }
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let tab = ItemId::generate();
        if !self.items.insert_tab(tab, today) {
            return;
        }
        self.preview = Some(Preview {
            window,
            tab,
            opener,
        });
        let effects = self.items.navigate(tab, url);
        self.commit(effects);
        self.engine.set_preview_view(Some(tab));
        let _ = self.relayout();
    }

    /// A look has no address field to put a question under and no tab in the
    /// strip to open beside, so whatever its page asks for is refused.
    pub(super) fn is_preview(&self, id: ItemId) -> bool {
        self.preview.is_some_and(|preview| preview.tab == id)
    }

    /// Escape in the look's own page.
    pub(super) fn close_preview(&mut self, tab: ItemId) {
        if self.preview.is_some_and(|preview| preview.tab == tab) {
            let _ = self.operation_close(tab);
        }
    }

    /// Where the look's page goes, in window coordinates.
    pub(super) fn preview_rect(&self) -> Option<(ItemId, Rect)> {
        let preview = self.preview?;
        let window = self
            .windows
            .focused()
            .filter(|window| window.id == preview.window)?;
        self.items.tab(preview.tab)?.shows_page().then_some(())?;
        let area = self.content_region();
        let (width, height) = (area.width * WIDTH, area.height * HEIGHT);
        (window.active == Some(preview.opener)).then_some((
            preview.tab,
            Rect::new(
                area.x + (area.width - width) / 2.0,
                area.y + (area.height - height) / 2.0 + HEADER,
                width,
                (height - HEADER).max(0.0),
            ),
        ))
    }

    /// Ends the look once the page under it is no longer in front. Switching
    /// to the look's tab keeps it; anything else closes it.
    pub(super) fn settle_preview(&mut self) {
        let Some(preview) = self.preview else {
            return;
        };
        let front = self
            .windows
            .focused()
            .filter(|window| window.id == preview.window)
            .and_then(|window| window.active);
        let kept = front == Some(preview.tab);
        let held = front == Some(preview.opener)
            && self.items.tab(preview.tab).is_some()
            && self.active_browser_page().is_none();
        if held {
            return;
        }
        self.preview = None;
        self.engine.set_preview_view(None);
        if !kept {
            let _ = self.close(preview.tab);
        }
        let _ = self.relayout();
    }
}
