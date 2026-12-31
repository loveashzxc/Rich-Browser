//! Element fullscreen of ordinary tabs: native transitions come in through
//! the ledger, the shell hears one owner at a time, and every layout that
//! stops showing the owner asks it to leave.

use zephium_core::ids::{ItemId, WindowId};
use zephium_core::ports::engine::EngineEvent;

use super::permits::EventPermit;
use super::EngineHost;
use crate::fullscreen::{FullscreenEffect, NativeFullscreen};

impl EngineHost {
    /// A native fullscreen callback for one exact view generation. The state
    /// is read again here, so a coalesced callback still lands the latest.
    pub(super) fn native_fullscreen_changed(&mut self, id: ItemId, permit: &EventPermit) {
        let Some(view) = self
            .views
            .get(&id)
            .filter(|view| view.event_permit.same_generation(permit))
        else {
            return;
        };
        let state = crate::platform::imp::fullscreen_state(&view.view);

        let effects = self.fullscreen.observe(id, state);
        #[cfg(target_os = "windows")]
        self.sync_stage_fullscreen();
        self.apply_fullscreen_effects(effects);
        if state == NativeFullscreen::Inactive {
            #[cfg(target_os = "windows")]
            self.open_video_after_fullscreen(id);
        }
    }

    pub(crate) fn exit_fullscreen(&mut self, id: ItemId) {
        let effects = self.fullscreen.exit(id);
        self.apply_fullscreen_effects(effects);
    }

    /// The owner leaves fullscreen once `window`'s applied layout stops
    /// showing it: a tab switch, a browser page, a hidden window.
    pub(super) fn fullscreen_layout_applied(&mut self, window: WindowId, shown: &[ItemId]) {
        let Some(stage) = self.stages.get(&window) else {
            return;
        };
        let effects = self.fullscreen.layout(|id| stage.has_view(id), shown);
        self.apply_fullscreen_effects(effects);
    }

    pub(super) fn fullscreen_document_committed(&mut self, id: ItemId) {
        let effects = self.fullscreen.committed(id);
        self.apply_fullscreen_effects(effects);
    }

    pub(super) fn forget_fullscreen(&mut self, id: ItemId) {
        self.fullscreen.forget(id);
        #[cfg(target_os = "windows")]
        self.sync_stage_fullscreen();
    }

    fn apply_fullscreen_effects(&mut self, effects: Vec<FullscreenEffect>) {
        for effect in effects {
            match effect {
                FullscreenEffect::Report { id, active } => {
                    if let Some(view) = self.views.get(&id) {
                        view.event_permit
                            .emit(&self.sink, EngineEvent::FullscreenChanged { id, active });
                    }
                }
                FullscreenEffect::Exit(id) => {
                    if let Some(view) = self.views.get(&id) {
                        crate::platform::imp::exit_fullscreen(&view.view);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn sync_stage_fullscreen(&self) {
        let owner = self.fullscreen.owner();
        self.page_menu_host.set_fullscreen(owner.is_some());
        for stage in self.stages.values() {
            stage.set_fullscreen(owner.filter(|id| stage.has_view(*id)));
        }
    }
}
