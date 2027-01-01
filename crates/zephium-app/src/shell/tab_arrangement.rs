//! Batch arrangement and one-shot undo. These commands own only the tab tree.
use super::*;
use crate::api::TabArrangementAction;
use std::collections::{HashMap, HashSet};
use zephium_core::{item::TabContent, items::TabArrangement};

pub(super) struct UndoTabArrangement {
    scope: (WindowId, ProfileId, SpaceId),
    sections: Vec<(TabArrangement, TabArrangement)>,
}

impl Shell {
    pub(super) fn tab_arrangement_can_undo(&self) -> bool {
        let Some(undo) = self.undo_tab_arrangement.as_ref() else {
            return false;
        };
        self.windows
            .current()
            .is_some_and(|window| undo.scope == (window.id, window.profile, window.space))
            && !undo.sections.is_empty()
            && undo
                .sections
                .iter()
                .all(|(before, after)| self.items.can_restore_tab_arrangement(before, after))
    }

    pub(super) fn operation_undo_tab_arrangement(&mut self) -> OperationDisposition {
        if !self.tab_arrangement_can_undo() {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let undo = self
            .undo_tab_arrangement
            .take()
            .expect("availability checked");
        for (before, after) in undo.sections {
            // Validate every independent section before moving anything.
            let restored = self.items.restore_tab_arrangement(&before, &after);
            debug_assert!(restored, "independent section changed while undoing");
        }
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_tab_arrangement(
        &mut self,
        tabs: Vec<ItemId>,
        action: TabArrangementAction,
    ) -> OperationDisposition {
        let Some(window) = self.windows.current() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let scope = (window.id, window.profile, window.space);
        let invalid =
            || operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        if tabs.is_empty()
            || (tabs.len() == 1 && !matches!(action, TabArrangementAction::Group { .. }))
            || tabs.len() >= zephium_core::session::MAX_SESSION_ITEMS
        {
            return invalid();
        }
        let mut unique = HashSet::with_capacity(tabs.len());
        let Some(placements) = tabs
            .iter()
            .map(|id| {
                let item = self.items.get(*id)?;
                (unique.insert(*id)
                    && self.item_in_focused_scope(*id)
                    && matches!(item.placement, Placement::Space { .. })
                    && item.tab().is_some_and(|tab| tab.content == TabContent::Web))
                .then_some(item.placement)
            })
            .collect::<Option<Vec<_>>>()
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        let mut seen = HashSet::new();
        let Some(before) = placements
            .iter()
            .copied()
            .filter(|place| seen.insert(*place))
            .map(|place| {
                self.items
                    .tab_arrangement(place)
                    .map(|before| (place, before))
            })
            .collect::<Option<Vec<_>>>()
        else {
            return invalid();
        };
        let mut changed = false;
        match action {
            TabArrangementAction::Group { name, color } => {
                let folder = ItemId::generate();
                if before.len() != 1
                    || before[0].1.len() >= zephium_core::session::MAX_SESSION_ITEMS
                    || !self.items.group_tabs(folder, &name, &tabs)
                {
                    return invalid();
                }
                if color.is_some() {
                    self.items.set_folder_color(folder, color);
                }
                changed = true;
            }
            TabArrangementAction::BySite => {
                let mut lookup = HashMap::new();
                let mut groups = Vec::<(Placement, String, Vec<ItemId>)>::new();
                for (id, place) in tabs.iter().copied().zip(placements) {
                    let Some(site) = self
                        .items
                        .tab(id)
                        .and_then(|tab| tab.url.as_ref())
                        .filter(|url| matches!(url.scheme(), "http" | "https"))
                        .and_then(|url| url.host_str())
                        .map(super::browsing_data::site_of_host)
                    else {
                        continue;
                    };
                    let at = *lookup.entry((place, site.clone())).or_insert_with(|| {
                        let at = groups.len();
                        groups.push((place, site, Vec::new()));
                        at
                    });
                    groups[at].2.push(id);
                }
                for (place, baseline) in &before {
                    let folders = groups
                        .iter()
                        .filter(|(p, _, ids)| p == place && ids.len() >= 2)
                        .count();
                    if baseline.len() + folders > zephium_core::session::MAX_SESSION_ITEMS {
                        return invalid();
                    }
                }
                for (_, site, ids) in groups.into_iter().filter(|(_, _, ids)| ids.len() >= 2) {
                    changed |= self.items.group_tabs(ItemId::generate(), &site, &ids);
                }
            }
            TabArrangementAction::ByTitle | TabArrangementAction::RecentFirst => {
                let mut ordered = tabs;
                if action == TabArrangementAction::ByTitle {
                    ordered.sort_by_cached_key(|id| {
                        self.items
                            .tab(*id)
                            .map(|tab| {
                                tab.custom_title
                                    .as_deref()
                                    .unwrap_or(self.shown_title(*id, tab))
                                    .to_lowercase()
                            })
                            .unwrap_or_default()
                    });
                } else {
                    ordered.sort_by_key(|id| {
                        std::cmp::Reverse(self.items.tab(*id).and_then(|tab| tab.last_active_ms))
                    });
                }
                changed = self.items.sort_tab_subset(&ordered);
            }
        }
        if !changed {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let sections = before
            .into_iter()
            .filter_map(|(place, before)| {
                let after = self.items.tab_arrangement(place)?;
                (before != after).then_some((before, after))
            })
            .collect();
        self.undo_tab_arrangement = Some(UndoTabArrangement { scope, sections });
        mutation_result(self.commit(Vec::new()))
    }
}
