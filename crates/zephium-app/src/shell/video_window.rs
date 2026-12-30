//! The video window: which tab's video is in it, whether the page in front
//! has one to move there, and what the window's own buttons ask for. Opened
//! by the person it stays until they close it.

use super::*;
use zephium_core::item::TabContent;
use zephium_core::ports::engine::VideoWindowEvent;

/// Where the person left the window: x, y, width and height on the screen.
const PLACE: &str = "video-window.place";

#[derive(Default)]
pub(super) struct VideoWindow {
    /// The tab whose video is in the window.
    open: Option<ItemId>,
    /// The page looked through for a video, and whether it has one.
    watched: Option<ItemId>,
    offered: bool,
    place: Option<[i32; 4]>,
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
            VideoWindowEvent::Opened => self.hold_video(Some(id)),
            VideoWindowEvent::Placed(place) => {
                self.video_window.place = Some(place);
                let private = self
                    .profile_of_item(id)
                    .is_none_or(|profile| self.incognito_profile(profile));
                if !private {
                    if let Ok(place) = serde_json::to_string(&place) {
                        let _ = self.store.set_app_setting(PLACE.into(), place);
                    }
                }
            }
            VideoWindowEvent::Settings => {
                self.emit(Projection::RaiseWindow);
                self.emit(Projection::UiCommand("settings.section.tabs".into()));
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
        let sites = &mut self.tab_preferences.video_window_sites_off;
        if sites.contains(&site) {
            return;
        }
        sites.insert(0, site);
        sites.truncate(zephium_core::preferences::MAX_VIDEO_WINDOW_SITES);
        let sites = sites.join("\n");
        // A private tab's site is left out until Rich ends, and kept nowhere.
        if self
            .profile_of_item(id)
            .is_some_and(|profile| !self.incognito_profile(profile))
        {
            let _ = self.operation_set_app_setting(
                zephium_core::preferences::VIDEO_WINDOW_SITES.into(),
                sites,
            );
        }
    }

    /// The address bar's button: moves the video out, or back to its page.
    pub(super) fn operation_toggle_video_window(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let native = match self.video_view(id) {
            Some(zephium_ipc::TabVideoView::Window) => self.engine.close_video_window(id, false),
            Some(zephium_ipc::TabVideoView::Offered) => {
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
