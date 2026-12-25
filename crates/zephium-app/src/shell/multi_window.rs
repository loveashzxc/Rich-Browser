//! Several main windows. A Today tab lives in exactly one of them; kept and
//! pinned tabs show in every window and their page sits in one at a time. A
//! window exists here only once its native window does.

use std::collections::HashSet;

use zephium_core::item::ItemKind;
use zephium_core::windows::Window;

use super::*;

pub(super) const MAX_WINDOWS: usize = 10;

/// A window asked for and not yet built natively.
pub(super) struct PendingWindow {
    profile: ProfileId,
    space: SpaceId,
    mode: layout::Mode,
    size: Size,
    metrics: layout::Metrics,
    /// The tab to move there once it exists; a new tab otherwise.
    tab: Option<ItemId>,
}

impl Shell {
    /// Sends to privileged chrome, naming the window when it is not the first.
    pub(super) fn emit(&self, projection: Projection) {
        match self.windows.current().map(|window| window.id) {
            Some(window) if window != FIRST_WINDOW => (self.emit_port)(Projection::ForWindow {
                window,
                projection: Box::new(projection),
            }),
            _ => (self.emit_port)(projection),
        }
    }

    /// Work is shown by the first window only, whichever is in front.
    pub(super) fn first_window_shows(&self, profile: &str) -> bool {
        self.windows.get(FIRST_WINDOW).is_some_and(|window| {
            window.profile.to_string() == profile
                && !self.profile_deletion_quarantines(window.profile)
        })
    }

    /// Runs `each` once per window, as if that window had sent the command.
    pub(super) fn in_every_window(&self, mut each: impl FnMut(&Self)) {
        if self.windows.len() < 2 {
            return each(self);
        }
        let ids: Vec<_> = self.windows.iter().map(|window| window.id).collect();
        for id in ids {
            if let Some(acting) = self.windows.act_for(id) {
                each(self);
                self.windows.restore(acting);
            }
        }
    }

    pub(super) fn current_window_id(&self) -> WindowId {
        self.windows
            .current()
            .map_or(FIRST_WINDOW, |window| window.id)
    }

    pub(super) fn window_visible(&self) -> bool {
        !self.hidden_windows.contains(&self.current_window_id())
    }

    pub(super) fn set_current_window_visible(&mut self, visible: bool) -> bool {
        let id = self.current_window_id();
        if visible {
            self.hidden_windows.remove(&id)
        } else {
            self.hidden_windows.insert(id)
        }
    }

    pub(super) fn chrome_modal(&self) -> bool {
        self.modal_windows.contains(&self.current_window_id())
    }

    pub(super) fn set_current_window_modal(&mut self, open: bool) -> bool {
        let id = self.current_window_id();
        if open {
            self.modal_windows.insert(id)
        } else {
            self.modal_windows.remove(&id)
        }
    }

    /// The Today root `id` sits under, itself included. None for a kept or
    /// pinned tab, which belongs to no window.
    fn today_root(&self, id: ItemId) -> Option<ItemId> {
        let mut item = self.items.get(id)?;
        let mut root = id;
        while let Some(parent) = item.parent {
            root = parent;
            item = self.items.get(parent)?;
        }
        matches!(
            item.placement,
            Placement::Space {
                section: SpaceSection::Today,
                ..
            }
        )
        .then_some(root)
    }

    /// The other window that keeps `id` from this one: it shows the tab, or
    /// the tab is one of its own.
    pub(super) fn tab_elsewhere(&self, id: ItemId) -> Option<WindowId> {
        if self.windows.len() < 2 {
            return None;
        }
        let current = self.windows.current()?.id;
        let shows = self.windows.iter().find(|window| {
            window.id != current
                && (window.active == Some(id)
                    || window.splits.as_ref().is_some_and(|tree| {
                        tree.contains(id)
                            && window.active.is_some_and(|active| tree.contains(active))
                    }))
        });
        if let Some(window) = shows {
            return Some(window.id);
        }
        let owner = self.windows.claimed(self.today_root(id)?)?;
        (owner != current).then_some(owner)
    }

    /// Whether this window's sidebar holds the Today root `id`.
    pub(super) fn root_here(&self, id: ItemId) -> bool {
        self.windows.len() < 2
            || self
                .windows
                .claimed(id)
                .is_none_or(|owner| Some(owner) == self.windows.current().map(|window| window.id))
    }

    /// Gives every Today tab that has no window yet to `window`, folders'
    /// members following their folder.
    fn claim_tabs_for(&mut self, window: WindowId) {
        let mut present = HashSet::new();
        let roots: Vec<ItemId> = self
            .spaces
            .iter()
            .flat_map(|space| {
                self.items
                    .roots(Placement::Space {
                        space: space.id,
                        section: SpaceSection::Today,
                    })
                    .iter()
                    .copied()
            })
            .collect();
        for root in roots {
            let owner = self.windows.claim(root, window);
            let mut pending = vec![root];
            while let Some(id) = pending.pop() {
                present.insert(id);
                self.windows.move_item(id, owner);
                pending.extend_from_slice(self.items.children(id));
            }
        }
        self.windows.retain_claims(|id| present.contains(&id));
    }

    /// A tab made while this window was acting is this window's.
    pub(super) fn claim_new_tabs(&mut self) {
        if self.windows.len() < 2 {
            return;
        }
        if let Some(window) = self.windows.current().map(|window| window.id) {
            self.claim_tabs_for(window);
        }
    }

    pub(super) fn operation_new_window(&mut self, tab: Option<ItemId>) -> OperationDisposition {
        let Some(window) = self.windows.current() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let (mode, size, metrics) = (window.mode, window.size, window.metrics);
        let (mut profile, mut space) = (window.profile, window.space);
        if let Some(tab) = tab {
            // A private page never leaves its private window.
            if self.private_shown()
                || !self.item_in_focused_scope(tab)
                || self.items.tab(tab).is_none()
                || self.tab_elsewhere(tab).is_some()
            {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
            }
            // A window's only tab is already in a window of its own.
            if self.today_tabs(space) == [tab] {
                return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
            }
        } else if let Some(session) = self.private.as_ref().filter(|_| self.private_shown()) {
            (profile, space) = session.regular_scope();
        }
        if self.windows.len() + self.pending_windows.len() >= MAX_WINDOWS {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        }
        let id = self.windows.reserve();
        self.pending_windows.insert(
            id,
            PendingWindow {
                profile,
                space,
                mode,
                size,
                metrics,
                tab,
            },
        );
        (self.emit_port)(Projection::OpenWindow(id));
        operation_result(
            OperationOutcome::Deferred,
            OperationReason::NativeWorkPending,
        )
    }

    /// The native window asked for exists and its page stage is attached.
    pub(super) fn window_ready(&mut self, id: WindowId) {
        let Some(pending) = self.pending_windows.remove(&id) else {
            return;
        };
        let PendingWindow {
            profile,
            space,
            mode,
            size,
            metrics,
            tab,
        } = pending;
        // The profile or space can have gone while the window was built.
        if self
            .spaces
            .get(space)
            .is_none_or(|space| space.profile != profile)
        {
            (self.emit_port)(Projection::CloseWindow(id));
            return;
        }
        // Everything open so far stays where it is.
        if self.windows.len() == 1 {
            let first = self.windows.iter().next().map(|window| window.id);
            if let Some(first) = first {
                self.claim_tabs_for(first);
            }
        }
        self.windows
            .open(id, WindowKind::Main, profile, space, size);
        if let Some(window) = self.windows.get_mut(id) {
            window.mode = mode;
            window.metrics = metrics;
        }
        let tab = tab.filter(|tab| {
            self.items.tab(*tab).is_some() && self.item_in_scope(*tab, profile, space)
        });
        // Taken from where it is now: another window can have come forward,
        // or taken the tab, while this one was being built.
        let source = tab.and_then(|tab| {
            let windows = &self.windows;
            windows.showing(tab).or_else(|| windows.claimed(tab))
        });
        if let (Some(tab), Some(source)) = (tab, source) {
            self.take_tab_from(source, tab, id);
        }
        let Some(acting) = self.windows.act_for(id) else {
            return;
        };
        let effects = match tab {
            Some(tab) => self.focus_tab(tab),
            None => self.open_tab(),
        };
        let _ = self.commit(effects);
        self.emit(Projection::RaiseWindow);
        self.windows.restore(acting);
    }

    /// Takes `tab` out of `source` so that `to` can show it; the source window
    /// moves on to a neighbour. The page itself is not touched.
    fn take_tab_from(&mut self, source: WindowId, tab: ItemId, to: WindowId) {
        let Some(acting) = self.windows.act_for(source) else {
            return;
        };
        let mut effects = Vec::new();
        if let Some(window) = self.windows.get_mut(source) {
            let was_active = window.active == Some(tab);
            if let Some(tree) = window.splits.take() {
                window.splits = tree.remove(tab);
            }
            if was_active {
                window.active = None;
            }
            let (profile, space) = (window.profile, window.space);
            let at = was_active
                .then(|| {
                    self.successor_pool(profile, space)
                        .iter()
                        .position(|id| *id == tab)
                })
                .flatten();
            if self.today_root(tab) == Some(tab) {
                self.windows.move_item(tab, to);
            }
            if was_active {
                effects = self.take_over(profile, space, at);
            }
        }
        let _ = self.commit(effects);
        self.windows.restore(acting);
    }

    /// The person closed the window this command came from. The browser stays
    /// while another window does; the last one is the desktop's to close.
    pub(super) fn close_window(&mut self) {
        self.leave_window(true);
    }

    /// A window asked for did not come up. What it had by then stays open and
    /// returns to the first window.
    pub(super) fn window_failed(&mut self, id: WindowId) {
        if self.pending_windows.remove(&id).is_some() || id == FIRST_WINDOW {
            return;
        }
        let Some(acting) = self.windows.act_for(id) else {
            return;
        };
        self.leave_window(false);
        self.windows.restore(acting);
    }

    fn leave_window(&mut self, close_tabs: bool) {
        if self.windows.len() < 2 {
            return;
        }
        let Some(closing) = self.windows.current().map(|window| window.id) else {
            return;
        };
        if self
            .private
            .as_ref()
            .is_some_and(|session| session.window() == closing)
        {
            let _ = self.end_private_session();
        }
        if close_tabs {
            self.close_window_tabs(closing);
        }
        let Some(staying) = self
            .windows
            .iter()
            .map(|window| window.id)
            .filter(|id| *id != closing)
            .last()
        else {
            return;
        };
        // The first window's native window is the browser's own: it takes the
        // other one's place and content, and that other one closes instead.
        let gone = if closing == FIRST_WINDOW {
            self.first_window_takes_over(staying);
            staying
        } else {
            closing
        };
        // The window going cannot be the one in front or acting. What acted
        // before is restored when the command ends.
        let remaining = if closing == FIRST_WINDOW {
            FIRST_WINDOW
        } else {
            staying
        };
        self.windows.set_front(remaining);
        let _ = self.windows.act_for(remaining);
        self.windows.remove(gone);
        self.forget_window(gone);
        if self.windows.len() == 1 {
            self.windows.retain_claims(|_| false);
        }
        let _ = self.commit(Vec::new());
        // After the layout, so pages have left the window that is going.
        (self.emit_port)(if closing == FIRST_WINDOW {
            Projection::AdoptWindow(gone)
        } else {
            Projection::CloseWindow(gone)
        });
    }

    /// Closes what the closing window shows of its own. Tabs of its other
    /// spaces stay open and move to a remaining window.
    fn close_window_tabs(&mut self, closing: WindowId) {
        let Some(space) = self.windows.get_mut(closing).map(|window| {
            // With nothing in front, no successor is chosen as tabs close.
            window.active = None;
            window.splits = None;
            window.space
        }) else {
            return;
        };
        let roots: Vec<ItemId> = self
            .items
            .roots(Placement::Space {
                space,
                section: SpaceSection::Today,
            })
            .iter()
            .copied()
            .filter(|id| self.windows.claimed(*id) == Some(closing))
            .collect();
        for root in roots {
            match self.items.get(root).map(|item| &item.kind) {
                Some(ItemKind::Folder { .. }) => {
                    let _ = self.close_tab_folder(root);
                }
                Some(ItemKind::Tab(_)) => {
                    let remember = !self.is_lone_new_tab(root);
                    let _ = self.close_with_history(root, remember);
                }
                None => {}
            }
        }
    }

    fn first_window_takes_over(&mut self, from: WindowId) {
        let Some(source) = self.windows.get_mut(from).map(|window| window.clone()) else {
            return;
        };
        if let Some(first) = self.windows.get_mut(FIRST_WINDOW) {
            *first = Window {
                id: FIRST_WINDOW,
                sidebar_peek: false,
                ..source
            };
        }
        self.windows.hand_over(from, FIRST_WINDOW);
        if self.modal_windows.contains(&from) {
            self.modal_windows.insert(FIRST_WINDOW);
        }
        if let Some(session) = self.private.as_mut() {
            session.moved_from(from, FIRST_WINDOW);
        }
    }

    fn forget_window(&mut self, id: WindowId) {
        self.hidden_windows.remove(&id);
        self.modal_windows.remove(&id);
        self.browser_page.remove(&id);
        if self.host_fullscreen.get() == Some(id) {
            self.host_fullscreen.set(None);
        }
        self.forget_offered_to(id);
    }

    /// Activating a tab another window keeps brings that window forward
    /// instead of pulling the page from under it.
    pub(super) fn activate_where_it_is(&mut self, id: ItemId) -> Option<OperationDisposition> {
        let other = self.tab_elsewhere(id)?;
        self.windows.set_front(other);
        let acting = self.windows.act_for(other)?;
        self.emit(Projection::RaiseWindow);
        let result = self.operation_activate(id);
        self.windows.restore(acting);
        Some(result)
    }

    /// Drops a page taken over by this window from splits set aside elsewhere.
    pub(super) fn release_from_other_windows(&mut self, id: ItemId) {
        if self.windows.len() < 2 {
            return;
        }
        let Some(current) = self.windows.current().map(|window| window.id) else {
            return;
        };
        for window in self
            .windows
            .iter_mut()
            .filter(|window| window.id != current)
        {
            if window.splits.as_ref().is_some_and(|tree| tree.contains(id)) {
                window.splits = window.splits.take().and_then(|tree| tree.remove(id));
            }
        }
    }
}
