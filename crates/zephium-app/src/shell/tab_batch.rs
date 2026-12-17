//! Operations for the exact tab selection captured by the native menu.
use super::*;
use crate::api::{SpaceCommand, TabBatchAction};
use std::collections::{HashMap, HashSet};
use zephium_core::item::TabContent;

impl Shell {
    pub(super) fn operation_tab_batch(
        &mut self,
        tabs: Vec<ItemId>,
        action: TabBatchAction,
    ) -> OperationDisposition {
        let rejected =
            || operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        let unchanged =
            || operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        let Some(window) = self.windows.focused() else {
            return rejected();
        };
        let (space, active) = (window.space, window.active);
        let mut selected = HashSet::with_capacity(tabs.len());
        if tabs.len() < 2
            || tabs.len() >= zephium_core::session::MAX_SESSION_ITEMS
            || !tabs.iter().all(|id| {
                selected.insert(*id)
                    && self.item_in_focused_scope(*id)
                    && self.items.get(*id).is_some_and(|item| {
                        matches!(item.placement, Placement::Space { .. })
                            && item.tab().is_some_and(|tab| tab.content == TabContent::Web)
                    })
            })
        {
            return rejected();
        }
        if action == TabBatchAction::OpenSplit {
            let [first, second] = tabs.as_slice() else {
                return rejected();
            };
            return self.operation_split_selected(*first, *second);
        }
        if let TabBatchAction::Sleep { idle_only } = action {
            return if self.request_manual_tab_sleep(&tabs, idle_only) {
                operation_result(
                    OperationOutcome::Deferred,
                    OperationReason::DiscardCompletionPending,
                )
            } else {
                unchanged()
            };
        }

        let today: HashSet<_> = self.today_tabs(space).into_iter().collect();
        if matches!(
            action,
            TabBatchAction::Close | TabBatchAction::CloseOther | TabBatchAction::CloseDuplicates
        ) {
            let mut closing: Vec<_> = match action {
                TabBatchAction::Close => tabs
                    .iter()
                    .copied()
                    .filter(|id| today.contains(id))
                    .collect(),
                TabBatchAction::CloseOther => self
                    .today_tabs(space)
                    .into_iter()
                    .filter(|id| !selected.contains(id))
                    .collect(),
                TabBatchAction::CloseDuplicates => {
                    let mut keys = HashMap::<String, ItemId>::new();
                    let mut closing = Vec::new();
                    for id in tabs.iter().copied() {
                        let Some(url) = self.items.tab(id).and_then(|tab| tab.url.as_ref()) else {
                            continue;
                        };
                        let first = keys.entry(url.to_string()).or_insert(id);
                        if *first == id {
                            continue;
                        }
                        // Preserve the current tab and every pinned tab.
                        let keep = Some(id) == active || !today.contains(&id);
                        if keep && Some(*first) != active && today.contains(first) {
                            closing.push(*first);
                            *first = id;
                        } else if !keep {
                            closing.push(id);
                        }
                    }
                    closing
                }
                _ => unreachable!("selected close"),
            };
            if closing.is_empty() {
                return unchanged();
            }
            let mut native = NativeWork::default();
            if action == TabBatchAction::CloseOther
                && active.is_some_and(|id| closing.contains(&id))
            {
                let effects = self.focus_tab(tabs[0]);
                native.merge(self.commit(effects));
            }
            closing.sort_by_key(|id| Some(*id) == active);
            for id in closing {
                native.merge(self.close(id));
            }
            return mutation_result(native);
        }

        let mut outcome = unchanged();
        for id in tabs {
            let step = match action {
                TabBatchAction::Pin => self.operation_set_tab_pinned(id, true, None),
                TabBatchAction::Bookmark => self.operation_bookmark_page(Some(id)),
                TabBatchAction::MoveTo(space) => {
                    self.operation_space(SpaceCommand::MoveTab { tab: id, space })
                }
                TabBatchAction::Reload => self.operation_reload(id),
                TabBatchAction::Duplicate => self.operation_tab_action(id, TabAction::Duplicate),
                TabBatchAction::Mute => self.operation_set_tab_muted(id, true),
                _ => unreachable!("selected operation"),
            };
            let weight = |status| match status {
                OperationOutcome::NoOp => 0,
                OperationOutcome::Applied => 1,
                OperationOutcome::Deferred => 2,
                OperationOutcome::Rejected => 3,
                OperationOutcome::NativeAdmissionFailed => 4,
            };
            if weight(step.outcome) > weight(outcome.outcome) {
                outcome = step;
            }
        }
        outcome
    }

    fn operation_split_selected(&mut self, first: ItemId, second: ItemId) -> OperationDisposition {
        let unavailable = || {
            operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            )
        };
        if self.active_browser_page().is_some()
            || self
                .windows
                .focused()
                .is_none_or(|win| win.splits.is_some())
            || [first, second]
                .iter()
                .any(|id| self.items.tab(*id).is_none_or(|tab| tab.url.is_none()))
        {
            return unavailable();
        }
        let mut tree = Pane::leaf(first);
        if !tree.split(first, second, Axis::Row, false) {
            return unavailable();
        }
        let effects = self.items.ensure_view(first);
        let mut native = self.apply(effects);
        let effects = self.items.ensure_view(second);
        native.merge(self.apply(effects));
        if [first, second]
            .iter()
            .any(|id| self.items.tab(*id).is_none_or(|tab| !tab.has_view()))
        {
            return mutation_result(native);
        }
        self.windows.focused_mut().expect("checked window").splits = Some(tree);
        let effects = self.focus_tab(first);
        native.merge(self.commit(effects));
        mutation_result(native)
    }
}
