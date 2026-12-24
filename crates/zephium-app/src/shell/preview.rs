//! A quick look at a link: a tab of its own that is shown over the page
//! which asked, instead of being switched to. Chrome closes it as it closes
//! any tab, and keeps it by switching to it.

use super::*;
use zephium_core::geometry::Rect;

/// The look's share of the page area, and the header chrome draws above it.
const WIDTH: f64 = 0.82;
const HEIGHT: f64 = 0.88;
const HEADER: f64 = 44.0;
/// A page too busy to be pictured must not hold the look back.
const PICTURE_WAIT: std::time::Duration = std::time::Duration::from_millis(300);

#[derive(Clone)]
pub(super) struct Preview {
    window: WindowId,
    pub(super) tab: ItemId,
    pub(super) opener: ItemId,
    /// The page under the look as it was when the look was asked for.
    pub(super) backdrop: Option<String>,
    /// Set while it closes, which runs this same maintenance again.
    closing: bool,
}

/// A look waiting for the picture of the page it will cover.
pub(super) struct PendingLook {
    request: u64,
    opener: ItemId,
    url: String,
    deadline: std::time::Instant,
}

impl Shell {
    pub(super) fn open_preview(&mut self, opener: ItemId, url: &str) {
        let web = url.starts_with("https://") || url.starts_with("http://");
        if !web || !navigation::is_allowed_str(url) || !self.may_look_from(opener) {
            return;
        }
        // The page is pictured while it is still on the screen.
        let shown = self
            .items
            .tab(opener)
            .and_then(|tab| tab.url.as_ref())
            .map(ToString::to_string);
        let (Some(queue), Some(shown)) = (self.self_queue.clone(), shown) else {
            self.show_preview(opener, url, None);
            return;
        };
        self.preview_requests += 1;
        let request = self.preview_requests;
        let deadline = std::time::Instant::now() + PICTURE_WAIT;
        self.pending_look = Some(PendingLook {
            request,
            opener,
            url: url.to_owned(),
            deadline,
        });
        queue.schedule_dormancy(deadline);
        self.engine.capture_tab_preview(
            opener,
            shown,
            Box::new(move |bytes| {
                let _ = queue.try_push(Command::PreviewBackdrop { request, bytes });
            }),
        );
    }

    pub(super) fn preview_backdrop(&mut self, request: u64, bytes: Option<Vec<u8>>) {
        let Some(look) = self.pending_look.take_if(|look| look.request == request) else {
            return;
        };
        let backdrop = bytes.map(|bytes| {
            use base64::Engine as _;
            format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            )
        });
        self.show_preview(look.opener, &look.url, backdrop);
    }

    /// Opens a look whose picture did not come in time, without one.
    pub(super) fn expire_pending_look(&mut self, now: std::time::Instant) {
        if let Some(look) = self.pending_look.take_if(|look| look.deadline <= now) {
            self.show_preview(look.opener, &look.url, None);
        } else if let (Some(queue), Some(look)) = (&self.self_queue, &self.pending_look) {
            // The timer holds one deadline and forgets it once it fires: an
            // early wake for another owner must not lose this one.
            queue.schedule_dormancy(look.deadline);
        }
    }

    fn may_look_from(&self, opener: ItemId) -> bool {
        self.preview.is_none()
            && self.active_browser_page().is_none()
            && self
                .windows
                .focused()
                .is_some_and(|window| window.active == Some(opener))
    }

    fn show_preview(&mut self, opener: ItemId, url: &str, backdrop: Option<String>) {
        if !self.may_look_from(opener) {
            return;
        }
        let Some((window, space)) = self.windows.focused().map(|w| (w.id, w.space)) else {
            return;
        };
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let tab = ItemId::generate();
        if !self.items.insert_detached_tab(tab, today) {
            return;
        }
        self.preview = Some(Preview {
            window,
            tab,
            opener,
            backdrop,
            closing: false,
        });
        let effects = self.items.navigate(tab, url);
        self.commit(effects);
        self.engine.set_preview_view(Some(tab));
        let _ = self.relayout();
    }

    /// A look has no address field to put a question under, so what its page
    /// asks of the person is refused.
    pub(super) fn is_preview(&self, id: ItemId) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|preview| preview.tab == id)
    }

    /// Switching to the look keeps the same live page, as a tab of the list.
    pub(super) fn keep_preview(&mut self, id: ItemId) {
        if !self.is_preview(id) {
            return;
        }
        if let Some(preview) = self.preview.take() {
            self.engine.set_preview_view(None);
            self.items.attach(preview.tab, preview.opener);
        }
    }

    /// Escape in the look's own page.
    pub(super) fn close_preview(&mut self, tab: ItemId) {
        if self.is_preview(tab) {
            let _ = self.operation_close(tab);
        }
    }

    /// Where the look's page goes, in window coordinates, and what chrome
    /// needs to draw around it.
    pub(super) fn preview_rect(&self) -> Option<(ItemId, Rect, zephium_ipc::PreviewLayout)> {
        let preview = self.preview.as_ref()?;
        let window = self
            .windows
            .focused()
            .filter(|window| window.id == preview.window)?;
        if window.active != Some(preview.opener) {
            return None;
        }
        let tab = self.items.tab(preview.tab)?;
        let area = self.content_region();
        let (width, height) = (area.width * WIDTH, area.height * HEIGHT);
        let rect = Rect::new(
            area.x + (area.width - width) / 2.0,
            area.y + (area.height - height) / 2.0 + HEADER,
            width,
            (height - HEADER).max(0.0),
        );
        let layout = zephium_ipc::PreviewLayout {
            tab: preview.tab.to_string(),
            url: tab
                .url
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            backdrop: preview.backdrop.clone(),
            page_x: area.x,
            page_y: area.y,
            page_width: area.width,
            page_height: area.height,
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        };
        Some((preview.tab, rect, layout))
    }

    /// Ends the look once the page under it is no longer in front, or the
    /// look itself was closed.
    pub(super) fn settle_preview(&mut self) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        let (window, opener, tab) = (preview.window, preview.opener, preview.tab);
        let held = self
            .windows
            .focused()
            .is_some_and(|w| w.id == window && w.active == Some(opener))
            && self.items.tab(tab).is_some()
            && self.active_browser_page().is_none();
        if held || preview.closing {
            return;
        }
        if let Some(preview) = self.preview.as_mut() {
            preview.closing = true;
        }
        // Still the look while it closes: it may be of another space by now,
        // and nothing of it is remembered.
        self.close_with_history(tab, false);
        self.preview = None;
        self.engine.set_preview_view(None);
        let _ = self.relayout();
    }
}
