//! The video window: which tab's video is in it, whether the page in front
//! has one to move there, and what the window's own buttons ask for. Opened
//! by the person it stays until they close it; opened because the tab playing
//! it went out of sight, it goes back once the tab is seen again.

use std::collections::HashSet;

use super::*;
use zephium_core::item::TabContent;
use zephium_core::ports::engine::VideoWindowEvent;

/// Where the person left the window: x, y, width and height on the screen.
const PLACE: &str = "video-window.place";

#[derive(Default)]
pub(super) struct VideoWindow {
    /// The tab whose video is in the window.
    open: Option<ItemId>,
    /// The tab asked for last whose window is not there yet.
    asked: Option<ItemId>,
    /// Nobody asked for the window: it goes when its tab is seen again.
    by_itself: bool,
    /// Tabs on screen after the last command, and windows other programs hide.
    seen: HashSet<ItemId>,
    covered: HashSet<WindowId>,
    /// The page looked through for a video, and whether it has one.
    watched: Option<ItemId>,
    offered: bool,
    place: Option<[i32; 4]>,
    /// Sites turned off in private tabs: never written, gone with the session.
    pub(super) private_off: HashSet<String>,
}

impl VideoWindow {
    pub(super) fn load(store: &dyn zephium_core::ports::store::Store) -> Self {
        let place = store
            .app_setting(PLACE)
            .and_then(|value| serde_json::from_str(&value).ok());
        Self {
            place,
            ..Self::default()
        }
    }

    pub(super) fn holds(&self, id: ItemId) -> bool {
        self.open == Some(id)
    }
}

impl Shell {
    pub(super) fn video_view(&self, id: ItemId) -> Option<zephium_ipc::TabVideoView> {
        if self.video_window.holds(id) {
            return Some(zephium_ipc::TabVideoView::Window);
        }
        (self.video_window.watched == Some(id) && self.video_window.offered)
            .then_some(zephium_ipc::TabVideoView::Offered)
    }

    /// The page in front is the one whose video the address bar offers.
    pub(super) fn follow_video_offer(&mut self) {
        let shown = self
            .windows
            .front()
            .filter(|window| !self.hidden_windows.contains(&window.id))
            .and_then(|window| window.active)
            .filter(|id| {
                self.items
                    .tab(*id)
                    .is_some_and(|tab| tab.content == TabContent::Web && tab.has_view())
            });
        if shown == self.video_window.watched {
            return;
        }
        let before = std::mem::replace(&mut self.video_window.watched, shown);
        let offered = std::mem::take(&mut self.video_window.offered);
        self.engine.watch_videos(shown);
        if let Some(before) = before.filter(|_| offered) {
            self.project_tab(before);
        }
    }

    /// Other programs' windows hide this one, or no longer do.
    pub(super) fn set_current_window_covered(&mut self, covered: bool) {
        let id = self.current_window_id();
        if covered {
            self.video_window.covered.insert(id);
        } else {
            self.video_window.covered.remove(&id);
        }
    }

    pub(super) fn forget_covered_window(&mut self, id: WindowId) {
        self.video_window.covered.remove(&id);
    }

    /// The video a person is watching goes with them when its tab leaves the
    /// screen, and returns to its page with the tab.
    pub(super) fn follow_seen_videos(&mut self) {
        let seen: HashSet<_> = self
            .windows
            .iter()
            .map(|window| window.id)
            .filter(|id| !self.hidden_windows.contains(id))
            .filter(|id| !self.video_window.covered.contains(id))
            .flat_map(|id| self.front_panes(id))
            .collect();
        let before = std::mem::replace(&mut self.video_window.seen, seen);
        if self.video_window.by_itself {
            let asked = self.video_window.asked;
            if let Some(id) = self
                .video_window
                .open
                .or(asked)
                .filter(|id| self.video_window.seen.contains(id))
            {
                self.video_window.asked = None;
                // Asked once; one still on its way out, again when it is there.
                self.video_window.by_itself = self.video_window.open.is_none();
                let _ = self.engine.close_video_window(id, false);
            }
        }
        if self.video_window.open.is_some() || self.video_window.asked.is_some() {
            return;
        }
        let left = before
            .into_iter()
            .filter(|id| !self.video_window.seen.contains(id))
            .filter(|id| self.video_goes_along(*id))
            .max_by_key(|id| self.items.tab(*id).is_some_and(|tab| tab.audio.shown()));
        if let Some(id) = left {
            if self
                .engine
                .open_video_window(id, true, self.video_window.place)
                == NativeDispatch::Scheduled
            {
                self.video_window.asked = Some(id);
                self.video_window.by_itself = true;
            }
        }
    }

    /// The engine does not report every player's sound, so a tab whose video
    /// was offered is asked too: its page moves only a video that is heard.
    fn video_goes_along(&self, id: ItemId) -> bool {
        self.tab_preferences.automatic_pip
            && self.items.tab(id).is_some_and(|tab| {
                tab.content == TabContent::Web
                    && tab.has_view()
                    && (tab.audio.shown()
                        || (self.video_window.watched == Some(id) && self.video_window.offered))
                    && !tab.audio.muted
                    && !tab
                        .url
                        .as_ref()
                        .and_then(zephium_core::preferences::video_window_site)
                        .is_some_and(|site| {
                            self.tab_preferences.video_window_sites_off.contains(&site)
                                || (self.video_window.private_off.contains(&site)
                                    && self.private_tab(id))
                        })
            })
    }

    fn private_tab(&self, id: ItemId) -> bool {
        self.profile_of_item(id)
            .is_none_or(|profile| self.incognito_profile(profile))
    }

    /// The person goes to another profile, or in or out of private browsing:
    /// no video of the side being left stays over the other.
    pub(super) fn close_video_of_scope(&mut self) {
        self.video_window.seen.clear();
        // A request the engine still holds is dropped without a word.
        let asked = self.video_window.asked.take();
        if let Some(id) = self.video_window.open.or(asked) {
            let _ = self.engine.close_video_window(id, false);
        }
    }

    /// The setting was turned off: a window nobody asked for goes.
    pub(super) fn close_video_opened_by_itself(&mut self) {
        if self.video_window.by_itself {
            self.close_video_of_scope();
        }
    }

    /// The page has another document: its videos are looked for afresh.
    pub(super) fn renew_video_offer(&self, id: ItemId) {
        if self.video_window.watched == Some(id) {
            self.engine.watch_videos(Some(id));
        }
    }

    pub(super) fn on_video_offered(&mut self, id: ItemId, offered: bool) {
        if self.video_window.watched == Some(id) && self.video_window.offered != offered {
            self.video_window.offered = offered;
            self.project_tab(id);
        }
    }

    pub(super) fn on_video_window(&mut self, id: ItemId, event: VideoWindowEvent) {
        let live = self.items.tab(id).is_some_and(|tab| tab.has_view());
        match event {
            VideoWindowEvent::Opened if !live => {
                let _ = self.engine.close_video_window(id, true);
            }
            VideoWindowEvent::Opened => {
                self.video_window.asked = None;
                self.hold_video(Some(id));
                // Seen again before its window was there.
                self.follow_seen_videos();
            }
            VideoWindowEvent::Placed(place) => {
                self.video_window.place = Some(place);
                if !self.private_tab(id) {
                    if let Ok(place) = serde_json::to_string(&place) {
                        let _ = self.store.set_app_setting(PLACE.into(), place);
                    }
                }
            }
            VideoWindowEvent::Settings => {
                self.emit(Projection::RaiseWindow);
                self.emit(Projection::UiCommand("settings.section.tabs".into()));
                let _ = self.operation_show_browser_page(Some(crate::BrowserPage::Settings));
            }
            VideoWindowEvent::Closed | VideoWindowEvent::Returned | VideoWindowEvent::SiteOff => {
                self.forget_video_window(id);
                if event == VideoWindowEvent::Returned {
                    self.return_to_media(id);
                }
                if event == VideoWindowEvent::SiteOff {
                    self.turn_video_window_off_for(id);
                }
            }
        }
    }

    fn hold_video(&mut self, id: Option<ItemId>) {
        let before = std::mem::replace(&mut self.video_window.open, id);
        if before != id {
            for id in [before, id].into_iter().flatten() {
                self.project_tab(id);
            }
        }
    }

    /// The video is back in its page, or its page is gone.
    pub(super) fn forget_video_window(&mut self, id: ItemId) {
        if self.video_window.asked == Some(id) {
            self.video_window.asked = None;
        }
        if self.video_window.holds(id) {
            self.hold_video(None);
        }
    }

    fn turn_video_window_off_for(&mut self, id: ItemId) {
        let Some(site) = self
            .items
            .tab(id)
            .and_then(|tab| tab.url.as_ref())
            .and_then(zephium_core::preferences::video_window_site)
        else {
            return;
        };
        if self.private_tab(id) {
            self.video_window.private_off.insert(site);
            return;
        }
        let sites = &mut self.tab_preferences.video_window_sites_off;
        if sites.contains(&site) {
            return;
        }
        sites.insert(0, site);
        sites.truncate(zephium_core::preferences::MAX_VIDEO_WINDOW_SITES);
        let sites = sites.join("\n");
        let _ = self
            .operation_set_app_setting(zephium_core::preferences::VIDEO_WINDOW_SITES.into(), sites);
    }

    /// The media player's button, for the tab it shows. None where the engine
    /// has no such window and moves the video by its own means.
    pub(super) fn move_media_to_window(&mut self, id: ItemId) -> Option<NativeDispatch> {
        if self.video_window.holds(id) {
            return Some(self.engine.close_video_window(id, false));
        }
        let native = self
            .engine
            .open_video_window(id, false, self.video_window.place);
        if native == NativeDispatch::Unsupported {
            return None;
        }
        self.video_window.asked = None;
        self.video_window.by_itself = false;
        Some(native)
    }

    /// The address bar's button: moves the video out, or back to its page.
    pub(super) fn operation_toggle_video_window(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let native = match self.video_view(id) {
            Some(zephium_ipc::TabVideoView::Window) => self.engine.close_video_window(id, false),
            Some(zephium_ipc::TabVideoView::Offered) => {
                self.video_window.asked = None;
                self.video_window.by_itself = false;
                self.engine
                    .open_video_window(id, false, self.video_window.place)
            }
            None => {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput)
            }
        };
        if native == NativeDispatch::Scheduled {
            operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
        } else {
            operation_result(
                OperationOutcome::NativeAdmissionFailed,
                OperationReason::NativeDispatchRejected,
            )
        }
    }

    /// Nobody is at the screen: videos wait where they are. Music without a
    /// picture plays on.
    pub(super) fn pause_videos(&mut self) {
        self.engine.pause_video_window();
        for id in self.items.view_ids() {
            if self
                .media
                .get(id)
                .is_some_and(|media| media.playing && media.can_pip)
            {
                let _ = self
                    .engine
                    .media_action(id, zephium_core::ports::engine::MediaAction::Pause);
            }
        }
    }
}
