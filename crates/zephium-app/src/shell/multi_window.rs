//! Several main windows. A Today tab lives in exactly one of them; kept and
//! pinned tabs show in every window and their page sits in one at a time. A
//! window exists here only once its native window does.

use std::collections::HashSet;

use zephium_core::item::ItemKind;
use zephium_core::session::PersistedWindow;
use zephium_core::split::Pane;
use zephium_core::windows::Window;
use zephium_ipc::WindowEntry;

use super::*;

pub(super) const MAX_WINDOWS: usize = zephium_core::session::MAX_SESSION_WINDOWS;

/// The last move between windows, kept to undo it if a page will not follow.
pub(super) struct Move {
    item: ItemId,
    from: WindowId,
    to: WindowId,
    /// Roots moved into another space, with their previous positions.
    origins: Vec<(ItemId, SpaceId, usize)>,
    /// Only these panes travel back if the drop made a new split.
    split: Option<Pane>,
    /// The tabs taken out of a folder to go, each with the folder.
    lifted: Vec<(ItemId, ItemId)>,
    /// The pages the engine has yet to report under `to`.
    awaiting: Vec<ItemId>,
    /// `from` was left without a tab and goes once they have.
    closes: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Transfer {
    Show,
    Drop,
    Undo,
}

/// A window asked for and not yet built natively.
pub(super) struct PendingWindow {
    profile: ProfileId,
    space: SpaceId,
    mode: layout::Mode,
    size: Size,
    metrics: layout::Metrics,
    /// The tab to move there once it exists; a new tab otherwise.
    tab: Option<ItemId>,
    /// The window of the last run this one brings back.
    pub(super) saved: Option<PersistedWindow>,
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

    /// Says what windows there are, when that has changed.
    pub(super) fn announce_windows(&self) {
        let list: Vec<WindowEntry> = self
            .windows
            .iter()
            .map(|window| (window, self.listed_tabs(window.id)))
            .map(|(window, listed)| WindowEntry {
                id: window.id,
                title: window
                    .active
                    .and_then(|id| Some((id, self.items.tab(id)?)))
                    .map_or_else(String::new, |(id, tab)| {
                        tab.custom_title
                            .as_deref()
                            .unwrap_or(self.shown_title(id, tab))
                            .to_owned()
                    }),
                profile: window.profile,
                private: self.private_window() == Some(window.id),
                tabs: listed.len()
                    + usize::from(window.active.is_some_and(|id| !listed.contains(&id))),
            })
            .collect();
        if *self.announced_windows.borrow() != list {
            self.announced_windows.borrow_mut().clone_from(&list);
            (self.emit_port)(Projection::Windows(list));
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
    pub(super) fn today_root(&self, id: ItemId) -> Option<ItemId> {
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
        if let Some(item) = tab {
            let Some((source, original)) = self.movable_from(item) else {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
            };
            space = original;
            // What is already all a window holds is in a window of its own.
            if self.empties(source, &self.travelling(item, source)) {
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
                saved: None,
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
            saved,
        } = pending;
        // The profile or space can have gone while the window was built.
        if self
            .spaces
            .get(space)
            .is_none_or(|space| space.profile != profile)
        {
            self.window_frames.remove(&id);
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
        let previous_front = self.windows.front().map(|window| window.id);
        self.windows
            .open(id, WindowKind::Main, profile, space, size);
        if let Some(window) = self.windows.get_mut(id) {
            window.mode = mode;
            window.metrics = metrics;
        }
        if let Some(saved) = saved {
            if let Some(previous) = previous_front {
                self.windows.set_front(previous);
            }
            self.reopen_window(id, saved);
            return;
        }
        let moved = tab.filter(|item| {
            // It can have closed, or changed windows, while this one was
            // being built.
            self.kind_of(*item)
                .is_some_and(|(owner, place)| owner == profile && place == space)
        });
        if let Some(item) = moved {
            if let Some(source) = self.holder(item) {
                let _ = self.move_between(item, source, id, Transfer::Show);
                return;
            }
        }
        let Some(acting) = self.windows.act_for(id) else {
            return;
        };
        let effects = self.open_tab();
        let _ = self.commit(effects);
        self.emit(Projection::RaiseWindow);
        self.windows.restore(acting);
    }

    pub(super) fn operation_move_to_window(
        &mut self,
        item: ItemId,
        to: WindowId,
        place: Option<Option<ItemId>>,
    ) -> OperationDisposition {
        let rejected = operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        let Some((source, original)) = self.movable_from(item) else {
            return rejected;
        };
        // A private page never leaves its private window, nor a profile.
        let Some(target) = self.windows.get(to) else {
            return rejected;
        };
        if self.private_window() == Some(to)
            || self
                .windows
                .current()
                .is_none_or(|w| w.profile != target.profile)
        {
            return rejected;
        }
        if source == to {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let (space, transfer) = if place.is_some() {
            (target.space, Transfer::Drop)
        } else {
            (original, Transfer::Show)
        };
        let Some(moved) = self.move_between(item, source, to, transfer) else {
            return rejected;
        };
        // Its place in the list it was let go over, if one was aimed at.
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        if let Some(before) = place {
            if self.today_root(item) == Some(item) && self.reorder_today(item, today, before) {
                let _ = self.commit(Vec::new());
            }
        }
        moved
    }

    /// Puts a Today tab or folder before `before` among the roots, or last.
    fn reorder_today(&mut self, item: ItemId, today: Placement, before: Option<ItemId>) -> bool {
        if self.items.tab(item).is_some() {
            return self.items.move_tab_to_root(item, today, before);
        }
        let at = self
            .items
            .roots(today)
            .iter()
            .filter(|root| **root != item)
            .position(|root| Some(*root) == before);
        self.items
            .move_root_to_index(item, at.unwrap_or(usize::MAX))
    }

    /// A tab let go over the current window's page. Arriving from another
    /// window it moves here first, without covering the pane it was aimed at.
    pub(super) fn operation_drop_into(
        &mut self,
        item: ItemId,
        x: f64,
        y: f64,
        unheard: bool,
    ) -> OperationDisposition {
        let Some(window) = self.windows.current().map(|window| window.id) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let _ = self.engine.set_drop_indicator(window, None);
        let elsewhere = self.holder(item) != Some(window);
        // A folder never splits a page.
        let drop = self
            .resolve_drop(x, y)
            .filter(|_| self.items.tab(item).is_some());
        let Some(drop) = drop else {
            if unheard && elsewhere && !self.over_page(x, y) {
                return self.operation_move_to_window(item, window, Some(None));
            }
            return self.operation_new_window(Some(item));
        };
        if elsewhere {
            let Some((source, _)) = self.movable_from(item) else {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
            };
            let Some(moved) = self.move_between(item, source, window, Transfer::Drop) else {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
            };
            if moved.outcome == OperationOutcome::Rejected || self.items.tab(item).is_none() {
                return moved;
            }
            let _ = self.operation_activate(drop.tab);
        }
        let result = self.apply_drop(drop.tab, item, drop.edge);
        if elsewhere && result.outcome == OperationOutcome::Rejected {
            if let Some(from) = self
                .last_move
                .as_ref()
                .filter(|last| last.item == item)
                .map(|last| last.from)
            {
                self.view_move_refused(item, from);
            }
        }
        result
    }

    /// A page would not change windows natively and is still in `stayed_in`:
    /// what was moved with it goes back.
    pub(super) fn view_move_refused(&mut self, id: ItemId, stayed_in: WindowId) {
        let Some(holder) = self.holder(id) else {
            return;
        };
        if holder == stayed_in || self.windows.get(stayed_in).is_none() {
            return;
        }
        let undone = self.last_move.as_ref().is_some_and(|last| {
            last.from == stayed_in && last.to == holder && last.awaiting.contains(&id)
        });
        let undo = undone.then(|| self.last_move.take()).flatten();
        let item = undo.as_ref().map_or(id, |last| last.item);
        if let Some(last) = &undo {
            if let Some(window) = self.windows.get_mut(holder) {
                if window
                    .splits
                    .as_ref()
                    .is_some_and(|tree| tree.contains(item))
                {
                    window.splits = match &last.split {
                        Some(split) => Some(split.clone()),
                        None => window
                            .splits
                            .take()
                            .and_then(|tree| tree.remove(item))
                            .filter(|tree| matches!(tree, Pane::Branch { .. })),
                    };
                }
            }
            self.restore_roots(&last.origins);
        }
        // The page is already under the window it goes back to, so nothing
        // waits on the engine.
        let _ = self.move_between(item, holder, stayed_in, Transfer::Undo);
        self.last_move = None;
        if let Some(undo) = undo {
            for (tab, folder) in undo.lifted {
                let _ = self.items.move_tab_to_folder(tab, folder);
            }
            let _ = self.commit(Vec::new());
        }
    }

    /// The engine put a page under the window a move took it to, or that
    /// page is gone and will never get there.
    pub(super) fn view_moved(&mut self, id: ItemId) {
        let Some(last) = self.last_move.as_mut() else {
            return;
        };
        last.awaiting.retain(|tab| *tab != id);
        if last.awaiting.is_empty() {
            self.finish_move();
        }
    }

    /// Stops waiting for pages closed or put to sleep while on their way.
    pub(super) fn settle_move(&mut self) {
        let Some(last) = self.last_move.as_mut() else {
            return;
        };
        let items = &self.items;
        last.awaiting
            .retain(|id| items.tab(*id).is_some_and(TabState::has_view));
        if last.awaiting.is_empty() {
            self.finish_move();
        }
    }

    /// The move stands: it is no longer undone as one, and the window it left
    /// with nothing goes.
    fn finish_move(&mut self) {
        let Some(last) = self.last_move.take().filter(|last| last.closes) else {
            return;
        };
        // A tab opened there meanwhile keeps it.
        if !self.listed_tabs(last.from).is_empty() || !self.front_panes(last.from).is_empty() {
            return;
        }
        if let Some(acting) = self.windows.act_for(last.from) {
            self.leave_window(false, Some(last.to));
            self.windows.restore(acting);
        }
    }

    fn private_window(&self) -> Option<WindowId> {
        self.private.as_ref().map(|session| session.window())
    }

    /// The profile and space of a tab, or of a folder of Today tabs.
    fn kind_of(&self, item: ItemId) -> Option<(ProfileId, SpaceId)> {
        let entry = self.items.get(item)?;
        let space = match entry.placement {
            Placement::Favorites { space } => space,
            Placement::Space { space, section } => {
                // A kept folder shows in every window; there is nothing to move.
                if entry.tab().is_none() && section != SpaceSection::Today {
                    return None;
                }
                space
            }
        };
        Some((self.spaces.get(space)?.profile, space))
    }

    /// The window a tab or folder would leave, if the window asking may move it.
    fn movable_from(&self, item: ItemId) -> Option<(WindowId, SpaceId)> {
        let window = self.windows.current()?;
        let (profile, space) = self.kind_of(item)?;
        if self.private_window() == Some(window.id)
            || window.profile != profile
            || self.profile_deletion_quarantines(profile)
        {
            return None;
        }
        let source = self.holder(item)?;
        (self.private_window() != Some(source)).then_some((source, space))
    }

    /// Where `item` is now: the window showing it, else the one it lives in.
    fn holder(&self, item: ItemId) -> Option<WindowId> {
        self.windows
            .showing(item)
            .or_else(|| {
                self.today_root(item)
                    .and_then(|root| self.windows.claimed(root))
            })
            .or_else(|| self.windows.current().map(|window| window.id))
    }

    /// What goes with `item`: a folder's tabs, or the split it is a pane of.
    fn travelling(&self, item: ItemId, source: WindowId) -> Vec<ItemId> {
        if self.items.tab(item).is_none() {
            let mut tabs = Vec::new();
            let mut pending = vec![item];
            while let Some(id) = pending.pop() {
                if self.items.tab(id).is_some() {
                    tabs.push(id);
                }
                pending.extend(self.items.children(id).iter().rev().copied());
            }
            return tabs;
        }
        self.windows
            .get(source)
            .and_then(|window| window.splits.as_ref())
            .filter(|tree| tree.contains(item))
            .map_or_else(|| vec![item], Pane::tabs)
    }

    /// Every Today tab `window` lists in the space it shows, folders' too.
    fn listed_tabs(&self, window: WindowId) -> Vec<ItemId> {
        let Some(space) = self.windows.get(window).map(|window| window.space) else {
            return Vec::new();
        };
        let Some(acting) = self.windows.act_for(window) else {
            return Vec::new();
        };
        let mut pending: Vec<ItemId> = self
            .items
            .roots(Placement::Space {
                space,
                section: SpaceSection::Today,
            })
            .iter()
            .copied()
            .filter(|root| self.root_here(*root))
            .collect();
        self.windows.restore(acting);
        let mut tabs = Vec::new();
        while let Some(id) = pending.pop() {
            if self.items.tab(id).is_some() {
                tabs.push(id);
            }
            pending.extend_from_slice(self.items.children(id));
        }
        tabs
    }

    /// The tab in front of `window`, or the panes of the split it is in.
    pub(super) fn front_panes(&self, window: WindowId) -> Vec<ItemId> {
        let Some(window) = self.windows.get(window) else {
            return Vec::new();
        };
        let Some(active) = window.active else {
            return Vec::new();
        };
        window
            .splits
            .as_ref()
            .filter(|tree| tree.contains(active))
            .map_or_else(|| vec![active], Pane::tabs)
    }

    /// Whether `source` would be left with nothing without `tabs`: no Today
    /// tab, and no page in front that stays, kept or pinned ones included.
    fn empties(&self, source: WindowId, tabs: &[ItemId]) -> bool {
        let listed = self.listed_tabs(source);
        !listed.is_empty()
            && listed
                .iter()
                .chain(&self.front_panes(source))
                .all(|id| tabs.contains(id))
    }

    fn restore_roots(&mut self, origins: &[(ItemId, SpaceId, usize)]) {
        for &(root, space, index) in origins.iter().rev() {
            if self.spaces.get(space).is_some() && self.items.move_root_to_space(root, space) {
                self.items.move_root_to_index(root, index);
            }
        }
    }

    /// Takes `item` and what goes with it from `from` and shows it in `to`.
    /// No page is touched: the layout that follows moves the native views.
    /// A window left empty stays until the engine confirms the move.
    fn move_between(
        &mut self,
        item: ItemId,
        from: WindowId,
        to: WindowId,
        transfer: Transfer,
    ) -> Option<OperationDisposition> {
        let (_, original) = self.kind_of(item)?;
        // An earlier move is no longer waited for.
        self.finish_move();
        let space = if transfer == Transfer::Drop {
            self.windows.get(to)?.space
        } else {
            original
        };
        let tabs = self.travelling(item, from);
        let source = self.windows.get(from)?;
        let split = source
            .splits
            .clone()
            .filter(|tree| tabs.iter().any(|id| tree.contains(*id)));
        let shown = source.active.filter(|id| tabs.contains(id));
        let front = self
            .items
            .tab(item)
            .map(|_| item)
            .or(shown)
            .or_else(|| tabs.first().copied())?;
        let closes = self.empties(from, &tabs);

        let acting = self.windows.act_for(from)?;
        let (profile, leaving) = (
            self.windows.current().map(|window| window.profile),
            self.windows.current().map(|window| window.space),
        );
        let at = profile
            .zip(leaving)
            .filter(|_| shown.is_some())
            .and_then(|(profile, space)| {
                let pool = self.successor_pool(profile, space);
                pool.iter().position(|id| tabs.contains(id))
            });
        // A prompt or a fullscreen page does not follow its tab across.
        if self
            .find_targets
            .get(&from)
            .is_some_and(|tab| tabs.contains(tab))
        {
            self.find_in_page(None);
        }
        for tab in &tabs {
            self.cancel_page_permission_for_item(*tab);
        }
        if self
            .content_fullscreen()
            .is_some_and(|item| tabs.contains(&item))
        {
            self.end_content_fullscreen();
        }
        // A tab leaving a folder that stays behind leaves the folder too.
        let mut lifted = Vec::new();
        for tab in &tabs {
            let Some(folder) = self.items.get(*tab).and_then(|entry| entry.parent) else {
                continue;
            };
            if folder == item
                || (original == space && self.today_root(*tab).is_none())
                || (self.today_root(*tab).is_some()
                    && self
                        .items
                        .children(folder)
                        .iter()
                        .all(|member| tabs.contains(member)))
            {
                continue;
            }
            let placement = self.items.get(*tab).expect("folder member").placement;
            if self.items.move_tab_to_root(*tab, placement, None) {
                lifted.push((*tab, folder));
            }
        }
        let mut origins = Vec::new();
        if space != original {
            for tab in &tabs {
                let root = self.today_root(*tab).unwrap_or(*tab);
                if self
                    .kind_of(root)
                    .is_some_and(|(_, current)| current == space)
                {
                    continue;
                }
                let index = self.items.get(root).and_then(|entry| {
                    self.items
                        .roots(entry.placement)
                        .iter()
                        .position(|id| *id == root)
                });
                if let Some(index) = index {
                    if self.items.move_root_to_space(root, space) {
                        origins.push((root, original, index));
                        continue;
                    }
                }
                self.restore_roots(&origins);
                for (tab, folder) in lifted {
                    self.items.move_tab_to_folder(tab, folder);
                }
                self.windows.restore(acting);
                return None;
            }
        }
        for tab in tabs.iter().copied().chain([item]) {
            if let Some(root) = self.today_root(tab) {
                self.windows.move_item(root, to);
                self.windows.move_item(tab, to);
            }
        }
        if let Some(window) = self.windows.get_mut(from) {
            if split.is_some() {
                window.splits = None;
            }
            if shown.is_some() {
                window.active = None;
            }
        }
        let effects = match profile.zip(leaving) {
            Some((profile, space)) if shown.is_some() && !closes => {
                self.take_over(profile, space, at, None)
            }
            _ => Vec::new(),
        };
        let _ = self.commit(effects);
        self.windows.restore(acting);

        let acting = self.windows.act_for(to)?;
        let mut effects = Vec::new();
        let mut blank = None;
        if self
            .windows
            .current()
            .is_some_and(|window| window.space != space)
        {
            (effects, blank) = self.show_space_at(space, front);
        }
        if let Some(window) = self.windows.current_mut() {
            if split.is_some() {
                window.splits.clone_from(&split);
            }
        }
        let _ = self.commit(effects);
        if let Some(blank) = blank {
            self.close_in_any_space(blank);
        }
        let shown = self.operation_activate(front);
        self.emit(Projection::RaiseWindow);
        let on_screen = self
            .windows
            .current()
            .and_then(|window| window.splits.as_ref())
            .filter(|tree| tree.contains(front))
            .map_or_else(|| vec![front], Pane::tabs);
        self.windows.restore(acting);

        let awaiting: Vec<ItemId> = on_screen
            .into_iter()
            .filter(|id| {
                transfer != Transfer::Undo && self.items.tab(*id).is_some_and(TabState::has_view)
            })
            .collect();
        let wait = !awaiting.is_empty();
        self.last_move = Some(Move {
            item,
            from,
            to,
            origins,
            split,
            lifted,
            awaiting,
            closes,
        });
        if !wait {
            self.finish_move();
        }
        Some(shown)
    }

    /// The person closed the window this command came from. The browser stays
    /// while another window does; the last one is the desktop's to close.
    pub(super) fn close_window(&mut self) {
        self.leave_window(true, None);
    }

    /// Asks for the windows the last run had beside the first.
    pub(super) fn restore_windows(&mut self, saved: Vec<PersistedWindow>) {
        for saved in saved.into_iter().take(MAX_WINDOWS - 1) {
            let Some(profile) = self.spaces.get(saved.space).map(|space| space.profile) else {
                continue;
            };
            let id = self.windows.reserve();
            if let Some(frame) = saved.frame.clone() {
                self.window_frames.insert(id, frame.clone());
                (self.emit_port)(Projection::PlaceWindow { window: id, frame });
            }
            self.pending_windows.insert(
                id,
                PendingWindow {
                    profile,
                    space: saved.space,
                    mode: self.pending_mode,
                    size: self.pending_size,
                    metrics: self.pending_metrics,
                    tab: None,
                    saved: Some(saved),
                },
            );
            (self.emit_port)(Projection::OpenWindow(id));
        }
    }

    fn reopen_window(&mut self, id: WindowId, saved: PersistedWindow) {
        let Some((profile, space)) = self
            .windows
            .get(id)
            .map(|window| (window.profile, window.space))
        else {
            return;
        };
        let _ = self.start_blocker_profile(profile);
        let visible: HashSet<_> = self
            .windows
            .iter()
            .flat_map(|window| self.front_panes(window.id))
            .filter_map(|tab| self.today_root(tab))
            .collect();
        for &root in &saved.tabs {
            // One a person already took up in another window stays there.
            if self.today_root(root) == Some(root) && !visible.contains(&root) {
                self.windows.move_item(root, id);
            }
        }
        // Folders' members follow their folder.
        self.claim_tabs_for(FIRST_WINDOW);
        let Some(acting) = self.windows.act_for(id) else {
            return;
        };
        let active = saved.active.filter(|tab| {
            self.item_in_scope(*tab, profile, space) && self.tab_elsewhere(*tab).is_none()
        });
        let active = active.or_else(|| {
            self.today_tabs(space).into_iter().find(|tab| {
                self.today_root(*tab)
                    .is_some_and(|root| self.windows.claimed(root) == Some(id))
            })
        });
        let splits = saved.splits.filter(|tree| {
            tree.tabs().len() <= MAX_VISIBLE_PANES
                && self.pane_in_scope(tree, profile, space)
                && tree
                    .tabs()
                    .iter()
                    .all(|tab| self.tab_elsewhere(*tab).is_none())
        });
        let mut effects = Vec::new();
        if let Some(tree) = splits {
            for leaf in tree.tabs() {
                effects.extend(self.items.ensure_view(leaf));
                self.touch(leaf);
            }
            if let Some(window) = self.windows.get_mut(id) {
                window.splits = Some(tree);
            }
        }
        match active {
            Some(tab) => effects.extend(self.focus_tab(tab)),
            None => effects.extend(self.open_tab()),
        }
        let _ = self.commit(effects);
        self.windows.restore(acting);
    }

    /// The windows beside the first as they are now, those still on their way
    /// back included.
    pub(super) fn persisted_windows(&self) -> Vec<PersistedWindow> {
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
        self.windows
            .iter()
            .filter(|window| window.id != FIRST_WINDOW)
            .filter_map(|window| {
                let (space, active, splits) = self.persisted_scope_of(window.id);
                Some(PersistedWindow {
                    space: space?,
                    tabs: roots
                        .iter()
                        .copied()
                        .filter(|root| self.windows.claimed(*root) == Some(window.id))
                        .collect(),
                    frame: self.window_frames.get(&window.id).cloned(),
                    splits: splits.cloned(),
                    active,
                })
            })
            .chain(
                self.pending_windows
                    .values()
                    .filter_map(|pending| pending.saved.clone()),
            )
            .collect()
    }

    /// What a failed window had by then stays open in the first window.
    pub(super) fn window_failed(&mut self, id: WindowId) {
        if id == FIRST_WINDOW {
            return;
        }
        if self.pending_windows.remove(&id).is_some() {
            self.window_frames.remove(&id);
            self.schedule_persist();
            return;
        }
        let Some(acting) = self.windows.act_for(id) else {
            return;
        };
        self.windows.hand_over(id, FIRST_WINDOW);
        self.leave_window(false, Some(FIRST_WINDOW));
        self.windows.restore(acting);
    }

    /// `into` is the window to take the leaving one's place, when it matters.
    fn leave_window(&mut self, close_tabs: bool, into: Option<WindowId>) {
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
        let last = self
            .windows
            .iter()
            .map(|window| window.id)
            .filter(|id| *id != closing)
            .last();
        let Some(staying) = into.or(last) else {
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
        self.find_targets.remove(&FIRST_WINDOW);
        if let Some(tab) = self.find_targets.remove(&from) {
            self.find_targets.insert(FIRST_WINDOW, tab);
        }
        if self.modal_windows.contains(&from) {
            self.modal_windows.insert(FIRST_WINDOW);
        }
        if let Some(session) = self.private.as_mut() {
            session.moved_from(from, FIRST_WINDOW);
        }
    }

    fn forget_window(&mut self, id: WindowId) {
        self.hidden_windows.remove(&id);
        self.forget_covered_window(id);
        self.modal_windows.remove(&id);
        self.browser_page.remove(&id);
        self.window_frames.remove(&id);
        self.find_targets.remove(&id);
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
