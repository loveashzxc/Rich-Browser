use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(target_os = "windows")]
use raw_window_handle::RawWindowHandle;

use zephium_core::geometry::Rect;
use zephium_core::ids::{ItemId, WindowId};
use zephium_core::ports::engine::{EngineEvent, StageMotion};
use zephium_core::split::Pane;
#[cfg(target_os = "windows")]
use zephium_core::windows::FIRST_WINDOW;

#[cfg(target_os = "windows")]
use super::dispatch::seal_ingress;

#[cfg(target_os = "windows")]
use super::dispatch::with_renderer_exit;
use super::EngineHost;
#[cfg(target_os = "windows")]
use super::{ObservedView, ParentHandle};

#[cfg(target_os = "windows")]
use {
    crate::platform::imp::Stage,
    windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetParent},
};

const GAP: f64 = 8.0;

fn should_seed_stage_readiness(
    inserted: bool,
    presentable: bool,
    presentation_permitted: bool,
) -> bool {
    // Existing stage children retain readiness across geometry-only layouts.
    // Re-seeding them would synchronously rerun a full GTK/macOS stage pass
    // once per visible split leaf during every resize. A newly attached child
    // alone needs to inherit an already-presentable document's retained fact.
    inserted && presentable && presentation_permitted
}

impl EngineHost {
    /// A latest-value layout can occupy an earlier main-loop queue position
    /// than a native view construction that was accepted later. Reconcile the
    /// newly-owned view against every stage's retained authoritative tree so
    /// it cannot remain absent from the exact layout until an unrelated future
    /// resize. On WebKitGTK this handoff also owns the first offscreen map.
    pub(super) fn finish_new_view_insertion(&mut self, id: ItemId, event_token: &Arc<AtomicBool>) {
        // A hidden page gets a throttled grace before `set_dormant` suspends it.

        let reconciled = self.reconcile_new_view_with_stages(id);

        // Stage attachment enters native UI code and may pump callbacks. A
        // close accepted during that re-entry owns the logical item now; tear
        // down this just-inserted generation without publishing a failure for
        // its already-retired token.
        if !event_token.load(Ordering::Acquire) {
            self.close(id);
            return;
        }

        let extension_surface_bound = true;

        if reconciled && extension_surface_bound {
            return;
        }

        eprintln!("engine: native view could not catch up to retained browser routing state");
        self.close(id);
        self.sink
            .emit_for(event_token.clone(), EngineEvent::ViewCreationFailed { id });
    }

    #[cfg(target_os = "windows")]
    fn reconcile_new_view_with_stages(&self, id: ItemId) -> bool {
        let expected = self
            .stages
            .iter()
            .filter(|(_, stage)| stage.contains_item(id))
            .map(|(window, stage)| (*window, stage.clone()))
            .collect::<Vec<_>>();
        if expected.is_empty() {
            // The controller and its child HWND were constructed hidden.
            return true;
        }
        let Some(view) = self.views.get(&id) else {
            return false;
        };
        view.download_surface_intent
            .store(!expected.is_empty(), Ordering::Release);
        let Some(generation) = view.event_permit.active_token() else {
            return false;
        };
        let presentable = view.presentable && view.presentation_permit.load(Ordering::Acquire);
        let presentation_permit = view.presentation_permit.clone();
        let mut reconciled = true;
        let several = self.stages.len() > 1;
        for (window, stage) in expected {
            // A page built after its layout arrived was made under the main
            // window; a mini window's stage takes it under its own first.
            if !stage.has_view(id) && self.move_view_to_stage(window, id, view, &stage) {
                stage.insert_view(id, view, generation.clone(), presentation_permit.clone());
                if several {
                    self.sink
                        .emit_for(generation.clone(), EngineEvent::ViewMoved { id });
                }
            }
            if !stage.has_view(id) {
                reconciled = false;
                continue;
            }
            if presentable && !stage.set_ready(id) {
                reconciled = false;
            }
        }
        reconciled
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn reconcile_new_view_with_stages(&self, id: ItemId) -> bool {
        let expected = self
            .stages
            .values()
            .filter(|stage| stage.contains_item(id))
            .cloned()
            .collect::<Vec<_>>();
        let Some(view) = self.views.get(&id) else {
            return false;
        };
        if expected.is_empty() {
            // Guarded WebKitGTK construction stays unmapped. Preserve that
            // fail-closed state when the retained layout has already moved on;
            // a later stage insertion performs the first offscreen map.
            crate::platform::imp::Stage::exclude_unstaged(view);
            return true;
        }
        let presentable = view.presentable && view.presentation_permit.load(Ordering::Acquire);
        let presentation_permit = view.presentation_permit.clone();
        let mut reconciled = true;
        for stage in expected {
            if !stage.has_view(id) {
                stage.insert_view(id, view, presentation_permit.clone());
            }
            if !stage.has_view(id) {
                reconciled = false;
                continue;
            }
            if presentable && !stage.set_ready(id) {
                reconciled = false;
            }
        }
        if !reconciled {
            crate::platform::imp::Stage::exclude_unstaged(view);
        }
        reconciled
    }

    pub(crate) fn set_content(
        &mut self,
        window: WindowId,
        tree: Option<Pane>,
        region: Option<Rect>,
        active: Option<ItemId>,
        motion: Option<StageMotion>,
    ) -> bool {
        #[cfg(target_os = "windows")]
        let shown = match region {
            Some(_) => tree.as_ref().map(Pane::tabs).unwrap_or_default(),
            None => Vec::new(),
        };
        let applied = self.apply_content(window, tree, region, active, motion);
        #[cfg(target_os = "windows")]
        {
            self.fullscreen_layout_applied(window, &shown);
            self.page_menu_layout_applied(&shown);
        }
        applied
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn raise_chrome(&mut self, window: WindowId, raised: bool, card: Rect, slide: bool) {
        if let Some(stage) = self.stages.get(&window) {
            #[cfg(target_os = "windows")]
            stage.raise_chrome(raised, card, slide);
        }
    }

    /// A band panel cut over the content, beside the card's own cut where
    /// both stand. macOS stacks the whole chrome view, so there the panel's
    /// presence is the raise, as a peek's is.
    #[cfg(target_os = "windows")]
    pub(crate) fn overlay_chrome(
        &mut self,
        window: WindowId,
        rect: Option<Rect>,
        see_through: bool,
        radius: f64,
    ) {
        if let Some(stage) = self.stages.get(&window) {
            #[cfg(target_os = "windows")]
            stage.overlay_panel(rect, see_through, radius);
        }
    }

    pub(crate) fn overlay_menu(
        &mut self,
        window: WindowId,
        rect: Option<Rect>,
        see_through: bool,
        radius: f64,
    ) {
        if let Some(stage) = self.stages.get(&window) {
            #[cfg(target_os = "windows")]
            stage.overlay_menu(rect, see_through, radius);
        }
    }

    fn apply_content(
        &mut self,
        window: WindowId,
        tree: Option<Pane>,
        region: Option<Rect>,
        active: Option<ItemId>,
        _motion: Option<StageMotion>,
    ) -> bool {
        let Some(stage) = self.ensure_stage(window) else {
            return false;
        };
        let tabs = match region {
            Some(_) => tree.as_ref().map(Pane::tabs).unwrap_or_default(),
            None => Vec::new(),
        };
        #[cfg(target_os = "windows")]
        for (id, view) in &self.views {
            if stage.has_view(*id) || tabs.contains(id) {
                view.download_surface_intent
                    .store(region.is_some() && tabs.contains(id), Ordering::Release);
            }
        }
        // Pages no window can take and none still holds.
        let mut lost = Vec::new();
        for id in &tabs {
            let Some(view) = self.views.get(id) else {
                // The outer lifecycle gate distinguishes an inactive item
                // from a live reservation whose native construction has not
                // run yet. Retain the authoritative tree; insertion will
                // attach and synchronize that exact generation.
                continue;
            };
            let mut inserted = false;
            if !stage.has_view(*id) {
                #[cfg(target_os = "windows")]
                {
                    let Some(generation) = view.event_permit.active_token() else {
                        return false;
                    };
                    // A page moving between windows, as a mini window's page
                    // does when it opens in the main window, leaves its old
                    // stage and moves under this stage's window first, so no
                    // two stages ever claim one native view.
                    if !self.move_view_to_stage(window, *id, view, &stage) {
                        // The page stays where it is, and the shell is told
                        // to put its tab back. A page no window holds has
                        // nothing to go back to: that one is built again.
                        match self.window_holding(view) {
                            Some(stayed_in) => self.sink.emit_for(
                                generation,
                                EngineEvent::ViewMoveRefused { id: *id, stayed_in },
                            ),
                            None => lost.push((*id, generation)),
                        }
                        continue;
                    }
                    let moved = generation.clone();
                    if !stage.insert_view(*id, view, generation, view.presentation_permit.clone()) {
                        return false;
                    }
                    if self.stages.len() > 1 {
                        self.sink
                            .emit_for(moved, EngineEvent::ViewMoved { id: *id });
                    }
                    inserted = true;
                }
                #[cfg(all(unix, not(target_os = "macos")))]
                if !stage.insert_view(*id, view, view.presentation_permit.clone()) {
                    return false;
                } else {
                    inserted = true;
                }
            }
            if should_seed_stage_readiness(
                inserted,
                view.presentable,
                view.presentation_permit.load(Ordering::Acquire),
            ) && !stage.set_ready(*id)
            {
                return false;
            }
        }
        #[cfg(target_os = "windows")]
        self.give_up_on(lost);
        // one native pass: frame, tree and visibility land atomically, so a
        // switch can never flash the previous pane
        #[cfg(target_os = "windows")]
        if let Some(motion) = _motion {
            stage.hint_motion(motion);
        }
        #[cfg(target_os = "windows")]
        if !stage.apply(region, tree, &tabs, active) {
            return false;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = active;
            if !stage.apply(region, tree, &tabs) {
                return false;
            }
        }
        // Off-screen views keep their memory: the low-memory hint only paged
        // it out to be paged back in on return, and freed no commit. Actual
        // suspension waits for the shell's idle verdict; becoming visible
        // resumes a suspended view natively.
        #[cfg(target_os = "windows")]
        {
            let mut woken = Vec::new();
            for id in self.views.keys() {
                // A layout belongs to one window; resource policy belongs to
                // the whole host. Updating window A must not mark a visible
                // view in window B hidden or make it eligible for suspension.
                let off = !self.stages.values().any(|stage| stage.wants_visible(*id));
                if off == self.hidden.contains(id) {
                    continue;
                }
                if off {
                    self.hidden.insert(*id);
                } else {
                    self.hidden.remove(id);
                    self.dormant.remove(id);
                    self.desired_dormant.remove(id);
                    // Keep the in-flight slot until its exact callback settles.
                    // A rapid show/hide must not issue overlapping TrySuspend
                    // operations against the same native view.
                    self.suspend_failed.remove(id);
                    self.suspend_retries.remove(id);
                    woken.push(*id);
                }
            }
            for id in woken {
                self.cancel_suspend_guard(id);
                self.refresh_missed_styles(id);
                self.resume_store_button_poll(id);
            }
        }
        self.refresh_visible_generic_styles();
        true
    }

    pub(crate) fn set_drop_indicator(
        &mut self,
        window: WindowId,
        preview: Option<zephium_core::ports::engine::DropPreview>,
    ) {
        if let Some(stage) = self.ensure_stage(window) {
            stage.set_drop_indicator(preview);
        }
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn set_resize_guide(&mut self, window: WindowId, zone: Option<Rect>) {
        if let Some(stage) = self.ensure_stage(window) {
            stage.set_resize_guide(zone);
        }
    }

    #[cfg(target_os = "windows")]
    fn ensure_stage(&mut self, window: WindowId) -> Option<Stage> {
        if let Some(stage) = self.stages.get(&window) {
            return Some(stage.clone());
        }
        let parent = if window == FIRST_WINDOW {
            win32_parent(&self.parent)?
        } else {
            *self.parents.get(&window)?
        };
        let native_terminal_failure = self.native_terminal_failure.clone();
        let stage = Stage::new(parent, GAP, move |id, generation| {
            let admitted = with_renderer_exit(id, move |host| {
                host.on_stage_placement_failure(id, &generation)
            });
            if !admitted {
                seal_ingress();
                native_terminal_failure(
                    "terminal Windows stage failure was not admitted by the engine host",
                );
            }
        });
        self.stages.insert(window, stage.clone());
        Some(stage)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn ensure_stage(&mut self, window: WindowId) -> Option<crate::platform::imp::Stage> {
        if let Some(stage) = self.stages.get(&window) {
            return Some(stage.clone());
        }
        let fixed = crate::platform::imp::container()?;
        let stage = crate::platform::imp::Stage::new(fixed, GAP);
        self.stages.insert(window, stage.clone());
        Some(stage)
    }
}

fn win32_parent(parent: &ParentHandle) -> Option<HWND> {
    let RawWindowHandle::Win32(h) = parent.0 else {
        return None;
    };
    Some(HWND(h.hwnd.get() as *mut _))
}

#[cfg(target_os = "windows")]
impl EngineHost {
    /// Records the native window a later browser window's pages belong under.
    pub(crate) fn attach_window(&mut self, window: WindowId, parent: isize) {
        if window != FIRST_WINDOW {
            self.parents.insert(window, HWND(parent as *mut _));
        }
    }

    /// Lets go of a closing window before it is destroyed: a page still in it
    /// goes back under the first window, hidden until a layout places it.
    pub(crate) fn detach_window(&mut self, window: WindowId) {
        use wry::WebViewExtWindows;
        if window == FIRST_WINDOW {
            return;
        }
        if let Some(parent) = self.parents.remove(&window) {
            crate::platform::imp::forget_window_caption_offset(parent.0 as isize);
        }
        let Some(stage) = self.stages.remove(&window) else {
            return;
        };
        let Some(first) = win32_parent(&self.parent) else {
            return;
        };
        let mut lost = Vec::new();
        for (id, view) in &self.views {
            if !stage.has_view(*id) {
                continue;
            }
            stage.remove_view(*id);
            let _ = view.set_visible(false);
            match view.reparent(first.0 as isize) {
                Ok(()) => view.owner_window.store(first.0 as isize, Ordering::Release),
                Err(error) => {
                    eprintln!("engine: a page could not leave its window: {error}");
                    lost.extend(view.event_permit.active_token().map(|token| (*id, token)));
                }
            }
        }
        self.give_up_on(lost);
    }

    /// Closes pages that no window can hold; the shell builds each again.
    fn give_up_on(&mut self, lost: Vec<(ItemId, Arc<AtomicBool>)>) {
        for (id, token) in lost {
            self.close(id);
            self.sink
                .emit_for(token, EngineEvent::ViewCreationFailed { id });
        }
    }

    /// The window a page's container is under. The controller's own parent is
    /// that container, never a browser window.
    fn native_window(view: &ObservedView) -> Option<HWND> {
        use wry::WebViewExtWindows;
        let mut container = HWND::default();
        // SAFETY: the controller belongs to this live view and this runs on
        // its UI thread.
        unsafe { view.controller().ParentWindow(&mut container) }.ok()?;
        // SAFETY: plain query of a window of this thread.
        unsafe { GetParent(container) }.ok()
    }

    /// The window a page is natively under.
    pub(super) fn window_holding(&self, view: &ObservedView) -> Option<WindowId> {
        let parent = Self::native_window(view)?;
        self.stages
            .iter()
            .find(|(_, stage)| stage.parent_window() == Some(parent))
            .map(|(window, _)| *window)
    }

    /// Takes `id` off every other window's stage and puts its native window
    /// under `stage`'s window. False when the move was refused natively; the
    /// page then stays where it was and the layout is not applied.
    fn move_view_to_stage(
        &self,
        window: WindowId,
        id: ItemId,
        view: &ObservedView,
        stage: &Stage,
    ) -> bool {
        use wry::WebViewExtWindows;
        let Some(parent) = stage.parent_window() else {
            return false;
        };
        // Other windows let go of the page only once it is under this one, so
        // a refused move leaves it where it was.
        let leave = || {
            for (other, previous) in &self.stages {
                if *other != window && previous.has_view(id) {
                    previous.remove_view(id);
                }
            }
        };
        // A page already under this window, as every main-window tab is,
        // is left alone: only a page crossing windows is reparented.
        if Self::native_window(view) == Some(parent) {
            leave();
            view.owner_window
                .store(parent.0 as isize, Ordering::Release);
            return true;
        }
        match view.reparent(parent.0 as isize) {
            Ok(()) => {
                leave();
                view.owner_window
                    .store(parent.0 as isize, Ordering::Release);
                true
            }
            Err(error) => {
                eprintln!("engine: a page could not move to its window: {error}");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
