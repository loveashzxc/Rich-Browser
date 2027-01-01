//! The sidebar item tree: one aggregate for favorites, pinned tabs, folders
//! and ephemeral (Today) tabs. Mutations return `Effect`s for the engine.

use std::collections::{HashMap, HashSet};

use url::Url;

use crate::ids::ItemId;
use crate::item::{
    sanitize_custom_tab_title, sanitize_page_title, BrowserOwnedTab, FolderAppearance, FolderColor,
    Item, ItemKind, Lifecycle, Placement, TabContent, TabState,
};
use crate::navigation;
use crate::ports::engine::NavigationRequestId;
use crate::spaces::RemovedProfileSpaces;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    CreateView {
        id: ItemId,
        url: String,
    },
    Navigate {
        id: ItemId,
        url: String,
        request: NavigationRequestId,
    },
    Close {
        id: ItemId,
    },
}

/// An arrangement is only the ordered shape of one tree, never live tab data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabArrangement {
    placement: Placement,
    rows: Vec<ArrangementRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ArrangementRow {
    id: ItemId,
    parent: Option<ItemId>,
    folder: Option<(String, bool, FolderAppearance)>,
}

impl TabArrangement {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[derive(Default)]
pub struct Items {
    items: HashMap<ItemId, Item>,
    roots: HashMap<Placement, Vec<ItemId>>,
    children: HashMap<ItemId, Vec<ItemId>>,
    // Runtime-only navigation intents. Session state and chrome projections
    // use TabState::url, which changes only after an authoritative native
    // UrlChanged observation.
    pending_navigations: HashMap<ItemId, PendingNavigation>,
    /// The address a native view was created for, until its first document
    /// commits. A first load that fails has no page to show, so this is what
    /// chrome names and offers again, also for restored tabs.
    opening: HashMap<ItemId, Url>,
    next_navigation_request: u64,
}

#[derive(Clone, Debug)]
struct PendingNavigation {
    request: NavigationRequestId,
    /// The address asked for, when known, so a failure can name it.
    url: Option<Url>,
}

impl Items {
    pub fn get(&self, id: ItemId) -> Option<&Item> {
        self.items.get(&id)
    }

    pub fn tab(&self, id: ItemId) -> Option<&TabState> {
        self.items.get(&id).and_then(Item::tab)
    }

    /// Legacy QA Settings tabs are decoded so durable snapshots remain
    /// canonical, then retired by the Shell before its first projection.
    pub fn retired_settings_tab_ids(&self) -> Vec<ItemId> {
        let mut ids = self
            .items
            .iter()
            .filter_map(|(id, item)| {
                item.tab()
                    .is_some_and(|tab| {
                        tab.content == TabContent::BrowserOwned(BrowserOwnedTab::Settings)
                    })
                    .then_some(*id)
            })
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }

    fn tab_mut(&mut self, id: ItemId) -> Option<&mut TabState> {
        self.items.get_mut(&id).and_then(Item::tab_mut)
    }

    pub fn set_media_capture(
        &mut self,
        id: ItemId,
        capture: Option<(
            crate::ports::engine::NavigationPresentationId,
            crate::ports::engine::MediaCaptureState,
        )>,
    ) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        if tab.capture == capture {
            return false;
        }
        tab.capture = capture;
        true
    }

    /// Applies the engine's report of sound; true when the speaker changed.
    pub fn observe_audio(&mut self, id: ItemId, audible: bool, now: std::time::Instant) -> bool {
        self.tab_mut(id)
            .filter(|tab| tab.view)
            .is_some_and(|tab| tab.audio.observe(audible, now))
    }

    /// Hides the speaker of a tab quiet past its hold; true when it did.
    pub fn settle_audio(&mut self, id: ItemId, now: std::time::Instant) -> bool {
        self.tab_mut(id).is_some_and(|tab| tab.audio.settle(now))
    }

    /// The tab's native view or its process is gone, and its sound with it.
    pub fn silence_audio(&mut self, id: ItemId) -> bool {
        self.tab_mut(id).is_some_and(|tab| tab.audio.silence())
    }

    /// Records the tab's own volume for a web tab; true when it changed.
    pub fn set_volume(&mut self, id: ItemId, percent: u8) -> bool {
        let Some(tab) = self
            .tab_mut(id)
            .filter(|tab| tab.content == TabContent::Web)
        else {
            return false;
        };
        let changed = tab.audio.volume() != percent.min(100);
        tab.audio.set_volume(percent);
        changed
    }

    /// The engine's answer to a lowered volume; true when what is shown changed.
    pub fn observe_volume_reach(&mut self, id: ItemId, reached: bool) -> bool {
        self.tab_mut(id)
            .is_some_and(|tab| tab.audio.observe_reach(reached))
    }

    /// Records the person's mute for a web tab; true when it changed.
    pub fn set_muted(&mut self, id: ItemId, muted: bool) -> bool {
        let Some(tab) = self
            .tab_mut(id)
            .filter(|tab| tab.content == TabContent::Web)
        else {
            return false;
        };
        let changed = tab.audio.muted != muted;
        tab.audio.muted = muted;
        changed
    }

    pub(crate) fn can_insert_count(&self, additional: usize) -> bool {
        self.items.len().saturating_add(additional) <= crate::session::MAX_SESSION_ITEMS
    }

    pub fn free_item_slots(&self) -> usize {
        crate::session::MAX_SESSION_ITEMS.saturating_sub(self.items.len())
    }

    /// Appends a complete imported folder after validating every member. No
    /// active view is installed, and a failed import never leaves loose tabs.
    pub fn insert_sleeping_tab_folder(
        &mut self,
        folder: ItemId,
        placement: Placement,
        name: &str,
        tabs: Vec<(ItemId, Url, String)>,
    ) -> bool {
        let Some(name) = Self::folder_name(name) else {
            return false;
        };
        if !matches!(placement, Placement::Space { .. })
            || tabs.is_empty()
            || !self.can_insert_count(tabs.len().saturating_add(1))
            || self.items.contains_key(&folder)
        {
            return false;
        }
        let mut ids = HashSet::with_capacity(tabs.len());
        if tabs.iter().any(|(id, url, _)| {
            *id == folder
                || self.items.contains_key(id)
                || !ids.insert(*id)
                || !matches!(url.scheme(), "http" | "https")
                || !navigation::is_allowed(url)
        }) {
            return false;
        }
        // A new root and its one level of children meet all insertion invariants.
        self.roots.entry(placement).or_default().push(folder);
        self.items.insert(
            folder,
            Item {
                id: folder,
                parent: None,
                placement,
                kind: ItemKind::Folder {
                    name,
                    collapsed: true,
                    appearance: FolderAppearance::default(),
                },
            },
        );
        let mut children = Vec::with_capacity(tabs.len());
        for (id, url, title) in tabs {
            children.push(id);
            self.items.insert(
                id,
                Item {
                    id,
                    parent: Some(folder),
                    placement,
                    kind: ItemKind::Tab(TabState {
                        url: Some(url),
                        title: sanitize_page_title(&title),
                        lifecycle: Lifecycle::Hibernated,
                        ..TabState::new()
                    }),
                },
            );
        }
        self.children.insert(folder, children);
        true
    }

    pub fn roots(&self, placement: Placement) -> &[ItemId] {
        self.roots.get(&placement).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn children(&self, id: ItemId) -> &[ItemId] {
        self.children.get(&id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Inserts at the end of its container. Parent (when set) must be an
    /// existing folder with the same placement; otherwise the insert is refused.
    pub fn insert(&mut self, item: Item) -> bool {
        if self.items.len() >= crate::session::MAX_SESSION_ITEMS
            || self.items.contains_key(&item.id)
        {
            return false;
        }
        match item.parent {
            Some(parent) => {
                let ok = self.items.get(&parent).is_some_and(|p| {
                    matches!(p.kind, ItemKind::Folder { .. }) && p.placement == item.placement
                });
                if !ok {
                    return false;
                }
                // Item snapshots are flat, so JSON's recursion limit cannot
                // protect the later recursive projection/persistence walks.
                // Keep the aggregate's invariant bounded at insertion time,
                // including future non-storage callers.
                let mut ancestor = Some(parent);
                let mut depth = 1_usize;
                while let Some(id) = ancestor {
                    if depth > crate::session::MAX_ITEM_TREE_DEPTH {
                        return false;
                    }
                    ancestor = self.items.get(&id).and_then(|item| item.parent);
                    depth += 1;
                }
                self.children.entry(parent).or_default().push(item.id);
            }
            None => self.roots.entry(item.placement).or_default().push(item.id),
        }
        self.items.insert(item.id, item);
        true
    }

    /// A tab in no list: it has a page, but the sidebar, the saved session,
    /// search and every other walk of the lists pass it by until [`attach`].
    ///
    /// [`attach`]: Self::attach
    pub fn insert_detached_tab(&mut self, id: ItemId, placement: Placement) -> bool {
        if !self.insert_tab(id, placement) {
            return false;
        }
        if let Some(list) = self.roots.get_mut(&placement) {
            list.retain(|x| *x != id);
        }
        true
    }

    /// Puts a detached tab into its list, after `after` when that is in it.
    pub fn attach(&mut self, id: ItemId, after: ItemId) {
        let Some(item) = self.items.get(&id).filter(|item| item.parent.is_none()) else {
            return;
        };
        let list = self.roots.entry(item.placement).or_default();
        if list.contains(&id) {
            return;
        }
        let at = list.iter().position(|x| *x == after);
        list.insert(at.map_or(list.len(), |at| at + 1), id);
    }

    pub fn insert_tab(&mut self, id: ItemId, placement: Placement) -> bool {
        self.insert(Item {
            id,
            parent: None,
            placement,
            kind: ItemKind::Tab(TabState::new()),
        })
    }

    /// A tab that knows its page but has not loaded it, exactly as a restored
    /// one: it creates no view, so nothing reaches the network until it is
    /// opened.
    pub fn insert_unloaded_tab(
        &mut self,
        id: ItemId,
        placement: Placement,
        url: Url,
        title: &str,
    ) -> bool {
        if !navigation::is_allowed(&url) {
            return false;
        }
        let mut tab = TabState::new();
        tab.url = Some(url);
        tab.title = sanitize_page_title(title);
        self.insert(Item {
            id,
            parent: None,
            placement,
            kind: ItemKind::Tab(tab),
        })
    }

    /// Inserts a browser-owned page as a real, URL-less tab item. It never
    /// acquires an ordinary native content view.
    pub fn insert_browser_tab(
        &mut self,
        id: ItemId,
        placement: Placement,
        page: BrowserOwnedTab,
    ) -> bool {
        // Settings is a window-scoped browser page. Keep the enum variant only
        // to decode and discard snapshots produced by an earlier QA build.
        // A source tab carries a document, so it has its own constructor.
        if matches!(page, BrowserOwnedTab::Settings | BrowserOwnedTab::Source) {
            return false;
        }
        self.insert(Item {
            id,
            parent: None,
            placement,
            kind: ItemKind::Tab(TabState::browser_owned(page)),
        })
    }

    /// Inserts a tab that shows the source of a page. Any number may exist,
    /// each titled for its page; none is ever persisted.
    pub fn insert_source_tab(&mut self, id: ItemId, placement: Placement, title: &str) -> bool {
        let mut tab = TabState::browser_owned(BrowserOwnedTab::Source);
        tab.title = sanitize_page_title(title);
        self.insert(Item {
            id,
            parent: None,
            placement,
            kind: ItemKind::Tab(tab),
        })
    }

    /// Inserts a transient extension-owned tab marker. The extension broker
    /// must bind a native guest separately; this does not create a webview.
    pub fn insert_extension_tab(&mut self, id: ItemId, placement: Placement) -> bool {
        self.insert(Item {
            id,
            parent: None,
            placement,
            kind: ItemKind::Tab(TabState::extension_owned()),
        })
    }

    /// Reparents one existing tab without recreating its native identity or
    /// cancelling navigation. The caller authorizes the profile/space scope.
    pub fn move_tab_to_root(
        &mut self,
        id: ItemId,
        placement: Placement,
        before: Option<ItemId>,
    ) -> bool {
        let Some(item) = self.items.get(&id).filter(|item| item.tab().is_some()) else {
            return false;
        };
        match item.tab().expect("tab filtered above").content {
            TabContent::Web => {}
            TabContent::BrowserOwned(_) => {
                if !matches!(
                    (item.placement, placement),
                    (
                        Placement::Space { space: current, .. },
                        Placement::Space { space: destination, .. }
                    ) if current == destination
                ) {
                    return false;
                }
            }
            TabContent::ExtensionOwned if item.placement != placement => return false,
            TabContent::ExtensionOwned => {}
        }
        if before == Some(id) {
            return item.placement == placement && item.parent.is_none();
        }
        if before.is_some_and(|target| {
            self.items
                .get(&target)
                .is_none_or(|item| item.parent.is_some() || item.placement != placement)
        }) {
            return false;
        }
        let parent = item.parent;
        let old_placement = item.placement;
        let siblings = match parent {
            Some(parent) => self.children.get_mut(&parent),
            None => self.roots.get_mut(&old_placement),
        };
        if let Some(siblings) = siblings {
            siblings.retain(|item| *item != id);
        }
        let target = self.roots.entry(placement).or_default();
        let index = before
            .and_then(|before| target.iter().position(|item| *item == before))
            .unwrap_or(target.len());
        target.insert(index, id);
        if let Some(item) = self.items.get_mut(&id) {
            item.parent = None;
            item.placement = placement;
        }
        true
    }

    /// Moves a top-level item to `index` among its siblings, or to the end
    /// when that place is gone.
    pub fn move_root_to_index(&mut self, id: ItemId, index: usize) -> bool {
        let Some(item) = self.items.get(&id).filter(|item| item.parent.is_none()) else {
            return false;
        };
        let Some(roots) = self.roots.get_mut(&item.placement) else {
            return false;
        };
        roots.retain(|root| *root != id);
        roots.insert(index.min(roots.len()), id);
        true
    }

    /// Moves a regular tab into a folder in the same space without
    /// replacing its identity or touching the native view.
    pub fn move_tab_to_folder(&mut self, id: ItemId, folder: ItemId) -> bool {
        let Some(item) = self
            .items
            .get(&id)
            .filter(|item| item.tab().is_some_and(|tab| tab.content == TabContent::Web))
        else {
            return false;
        };
        let placement = item.placement;
        let parent = item.parent;
        let Some(target_placement) =
            self.items
                .get(&folder)
                .and_then(|target| match (placement, target.placement) {
                    (
                        Placement::Space { space: from, .. },
                        destination @ Placement::Space { space: to, .. },
                    ) if from == to && matches!(target.kind, ItemKind::Folder { .. }) => {
                        Some(destination)
                    }
                    _ => None,
                })
        else {
            return false;
        };
        let mut ancestor = Some(folder);
        let mut depth = 1;
        while let Some(ancestor_id) = ancestor {
            if depth > crate::session::MAX_ITEM_TREE_DEPTH {
                return false;
            }
            ancestor = self.items.get(&ancestor_id).and_then(|item| item.parent);
            depth += 1;
        }
        if parent == Some(folder) {
            return true;
        }

        self.unlink_from_container(id, parent, placement);
        self.children.entry(folder).or_default().push(id);
        let item = self.items.get_mut(&id).expect("existing tab");
        item.parent = Some(folder);
        item.placement = target_placement;
        true
    }

    /// Groups the already ordered regular tabs from one section. Validate the
    /// entire selection before altering the tree so a stale ID cannot produce
    /// a partly moved selection.
    pub fn group_tabs(&mut self, folder: ItemId, name: &str, tabs: &[ItemId]) -> bool {
        let Some(placement @ Placement::Space { .. }) = tabs
            .first()
            .and_then(|id| self.items.get(id))
            .map(|item| item.placement)
        else {
            return false;
        };
        if tabs.len() >= crate::session::MAX_SESSION_ITEMS {
            return false;
        }
        let mut unique = HashSet::with_capacity(tabs.len());
        let Some(parents) = tabs
            .iter()
            .map(|id| {
                self.items
                    .get(id)
                    .filter(|item| {
                        item.placement == placement
                            && item.tab().is_some_and(|tab| tab.content == TabContent::Web)
                            && unique.insert(*id)
                    })
                    .map(|item| item.parent)
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Some(name) = Self::folder_name(name) else {
            return false;
        };

        let mut leftmost = None;
        for (&id, parent) in tabs.iter().zip(&parents) {
            let mut root = id;
            let mut ancestor = *parent;
            while let Some(id) = ancestor {
                root = id;
                ancestor = self.items.get(&id).and_then(|item| item.parent);
            }
            if let Some(position) = self.roots(placement).iter().position(|id| *id == root) {
                leftmost =
                    Some(leftmost.map_or(position, |previous: usize| previous.min(position)));
            }
        }
        let Some(position) = leftmost else {
            return false;
        };
        if !self.insert(Item {
            id: folder,
            parent: None,
            placement,
            kind: ItemKind::Folder {
                name,
                collapsed: false,
                appearance: FolderAppearance::default(),
            },
        }) {
            return false;
        }
        let siblings = self.roots.get_mut(&placement).expect("folder inserted");
        siblings.pop();
        siblings.insert(position, folder);
        for (&id, parent) in tabs.iter().zip(parents) {
            self.unlink_from_container(id, parent, placement);
            self.items.get_mut(&id).expect("validated tab").parent = Some(folder);
        }
        self.children.insert(folder, tabs.to_vec());
        true
    }

    fn folder_name(input: &str) -> Option<String> {
        let name = crate::session::bounded_name(input.trim(), "");
        (!name.trim().is_empty()).then_some(name)
    }

    pub fn rename_folder(&mut self, id: ItemId, input: &str) -> bool {
        let Some(new_name) = Self::folder_name(input) else {
            return false;
        };
        let Some(ItemKind::Folder { name, .. }) =
            self.items.get_mut(&id).map(|item| &mut item.kind)
        else {
            return false;
        };
        *name = new_name;
        true
    }

    pub fn set_folder_collapsed(&mut self, id: ItemId, value: bool) -> bool {
        let Some(ItemKind::Folder { collapsed, .. }) =
            self.items.get_mut(&id).map(|item| &mut item.kind)
        else {
            return false;
        };
        *collapsed = value;
        true
    }

    pub fn folder_appearance(&self, id: ItemId) -> Option<FolderAppearance> {
        match &self.get(id)?.kind {
            ItemKind::Folder { appearance, .. } => Some(*appearance),
            ItemKind::Tab(_) => None,
        }
    }

    fn folder_appearance_mut(&mut self, id: ItemId) -> Option<&mut FolderAppearance> {
        match &mut self.items.get_mut(&id)?.kind {
            ItemKind::Folder { appearance, .. } => Some(appearance),
            ItemKind::Tab(_) => None,
        }
    }

    pub fn set_folder_color(&mut self, id: ItemId, color: Option<FolderColor>) -> bool {
        let Some(appearance) = self.folder_appearance_mut(id) else {
            return false;
        };
        appearance.color = color;
        true
    }

    pub fn set_folder_title_visible(&mut self, id: ItemId, visible: bool) -> bool {
        let Some(appearance) = self.folder_appearance_mut(id) else {
            return false;
        };
        appearance.show_title = visible;
        true
    }

    pub fn insert_tab_in_folder(&mut self, id: ItemId, folder: ItemId) -> bool {
        let Some(parent) = self.get(folder).filter(|item| {
            matches!(item.placement, Placement::Space { .. })
                && matches!(item.kind, ItemKind::Folder { .. })
        }) else {
            return false;
        };
        let placement = parent.placement;
        if !self.insert(Item {
            id,
            parent: Some(folder),
            placement,
            kind: ItemKind::Tab(TabState::new()),
        }) {
            return false;
        }
        self.set_folder_collapsed(folder, false);
        true
    }

    /// Relocates an intact subtree to a root of the other section in the same space.
    /// No tab views or IDs are recreated, and all descendants keep their order.
    pub fn set_folder_pinned(&mut self, folder: ItemId, pinned: bool) -> bool {
        let Some(item) = self
            .get(folder)
            .filter(|item| matches!(item.kind, ItemKind::Folder { .. }))
        else {
            return false;
        };
        let old = item.placement;
        let Placement::Space { space, .. } = old else {
            return false;
        };
        let placement = Placement::Space {
            space,
            section: if pinned {
                crate::item::SpaceSection::Pinned
            } else {
                crate::item::SpaceSection::Today
            },
        };
        self.relocate_folder(folder, placement)
    }

    /// Moves a root within its profile, keeping its section and subtree.
    /// The caller checks profile ownership and the destination space.
    pub fn move_root_to_space(&mut self, id: ItemId, space: crate::ids::SpaceId) -> bool {
        let Some(item) = self.get(id).filter(|item| item.parent.is_none()) else {
            return false;
        };
        let destination = match item.placement {
            Placement::Space { section, .. } => Placement::Space { space, section },
            Placement::Favorites { .. } => Placement::Favorites { space },
        };
        if item.tab().is_some() {
            self.move_tab_to_root(id, destination, None)
        } else {
            self.relocate_folder(id, destination)
        }
    }

    fn relocate_folder(&mut self, folder: ItemId, placement: Placement) -> bool {
        let Some(item) = self.get(folder) else {
            return false;
        };
        let old = item.placement;
        let parent = item.parent;
        if old == placement {
            return true;
        }
        let mut subtree = Vec::new();
        let mut pending = vec![(folder, parent)];
        let mut seen = HashSet::new();
        while let Some((id, parent)) = pending.pop() {
            if !seen.insert(id)
                || !self
                    .get(id)
                    .is_some_and(|item| {
                        item.parent == parent
                            && item.placement == old
                            && (matches!((old, placement),
                                (Placement::Space { space: a, .. }, Placement::Space { space: b, .. }) if a == b)
                                || item.tab().is_none_or(|tab| tab.content == TabContent::Web))
                    })
            {
                return false;
            }
            subtree.push(id);
            pending.extend(
                self.children(id)
                    .iter()
                    .copied()
                    .map(|child| (child, Some(id))),
            );
        }
        self.unlink_from_container(folder, parent, old);
        self.roots.entry(placement).or_default().push(folder);
        for id in subtree {
            let item = self.items.get_mut(&id).expect("preflighted folder subtree");
            item.placement = placement;
            if id == folder {
                item.parent = None;
            }
        }
        true
    }
    /// Removes only the folder node. Its children keep their existing IDs,
    /// order, and native views, at the folder's position in the same container.
    pub fn dissolve_folder(&mut self, folder: ItemId) -> bool {
        let Some(item) = self
            .items
            .get(&folder)
            .filter(|item| matches!(&item.kind, ItemKind::Folder { .. }))
        else {
            return false;
        };
        let parent = item.parent;
        let siblings = match parent {
            Some(parent) => self.children.get_mut(&parent),
            None => self.roots.get_mut(&item.placement),
        };
        let Some(siblings) = siblings else {
            return false;
        };
        let Some(position) = siblings.iter().position(|id| *id == folder) else {
            return false;
        };
        // Finish borrowing the original container before taking the folder's
        // own child list from the same map.
        siblings.remove(position);
        let children = self.children.remove(&folder).unwrap_or_default();
        let siblings = match parent {
            Some(parent) => self.children.get_mut(&parent),
            None => self.roots.get_mut(&item.placement),
        };
        siblings
            .expect("container retained")
            .splice(position..position, children.iter().copied());
        for child in children {
            self.items.get_mut(&child).expect("folder child").parent = parent;
        }
        self.items.remove(&folder);
        true
    }

    fn unlink_from_container(&mut self, id: ItemId, parent: Option<ItemId>, placement: Placement) {
        let siblings = match parent {
            Some(parent) => self.children.get_mut(&parent),
            None => self.roots.get_mut(&placement),
        };
        if let Some(siblings) = siblings {
            siblings.retain(|candidate| *candidate != id);
        }
    }

    /// Captures the ordering and parent links without copying any tabs or views.
    pub fn tab_arrangement(&self, placement: Placement) -> Option<TabArrangement> {
        if !matches!(placement, Placement::Space { .. }) {
            return None;
        }
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        let mut stack: Vec<_> = self.roots(placement).iter().copied().rev().collect();
        while let Some(id) = stack.pop() {
            if rows.len() >= crate::session::MAX_SESSION_ITEMS || !seen.insert(id) {
                return None;
            }
            let item = self.get(id).filter(|item| item.placement == placement)?;
            let folder = match &item.kind {
                ItemKind::Folder {
                    name,
                    collapsed,
                    appearance,
                } => {
                    stack.extend(self.children(id).iter().copied().rev());
                    Some((name.clone(), *collapsed, *appearance))
                }
                ItemKind::Tab(_) => None,
            };
            rows.push(ArrangementRow {
                id,
                parent: item.parent,
                folder,
            });
        }
        Some(TabArrangement { placement, rows })
    }

    /// Check all affected trees before reverting any of them.
    pub fn can_restore_tab_arrangement(
        &self,
        before: &TabArrangement,
        expected: &TabArrangement,
    ) -> bool {
        if before.placement != expected.placement
            || self.tab_arrangement(before.placement).as_ref() != Some(expected)
        {
            return false;
        }
        let old: HashSet<_> = before.rows.iter().map(|row| row.id).collect();
        let current: HashSet<_> = expected.rows.iter().map(|row| row.id).collect();
        old.is_subset(&current)
            && expected
                .rows
                .iter()
                .all(|row| old.contains(&row.id) || row.folder.is_some())
    }

    /// Reverts ordering and removes only newly created folders. Active pages,
    /// labels, URLs and lifecycle state stay exactly as they are now.
    pub fn restore_tab_arrangement(
        &mut self,
        before: &TabArrangement,
        expected: &TabArrangement,
    ) -> bool {
        if !self.can_restore_tab_arrangement(before, expected) {
            return false;
        }
        let old: HashSet<_> = before.rows.iter().map(|row| row.id).collect();
        for row in &expected.rows {
            self.children.remove(&row.id);
            if !old.contains(&row.id) {
                let item = self.items.remove(&row.id).expect("arrangement folder");
                debug_assert!(matches!(item.kind, ItemKind::Folder { .. }));
            }
        }
        let mut roots = Vec::new();
        for row in &before.rows {
            self.items
                .get_mut(&row.id)
                .expect("arrangement item")
                .parent = row.parent;
            if let Some(parent) = row.parent {
                self.children.entry(parent).or_default().push(row.id);
            } else {
                roots.push(row.id);
            }
        }
        self.roots.insert(before.placement, roots);
        true
    }

    /// Reorders only the supplied tab slots. Unselected siblings and every
    /// folder keep their places, and a tab stays in its own container.
    pub fn sort_tab_subset(&mut self, ordered: &[ItemId]) -> bool {
        if ordered.len() < 2 || ordered.len() > crate::session::MAX_SESSION_ITEMS {
            return false;
        }
        let mut selected = HashSet::with_capacity(ordered.len());
        let mut groups = HashMap::<(Placement, Option<ItemId>), Vec<ItemId>>::new();
        for id in ordered.iter().copied() {
            let Some(item) = self.get(id).filter(|item| {
                matches!(item.placement, Placement::Space { .. })
                    && item.tab().is_some_and(|tab| tab.content == TabContent::Web)
            }) else {
                return false;
            };
            if !selected.insert(id) {
                return false;
            }
            groups
                .entry((item.placement, item.parent))
                .or_default()
                .push(id);
        }
        let mut changed = false;
        for ((placement, parent), group) in groups {
            if group.len() < 2 {
                continue;
            }
            let siblings = match parent {
                Some(parent) => self.children.get_mut(&parent),
                None => self.roots.get_mut(&placement),
            };
            let Some(siblings) = siblings else { continue };
            let mut sorted = group.into_iter();
            for id in siblings.iter_mut().filter(|id| selected.contains(&**id)) {
                let next = sorted.next().expect("ranked sibling in group");
                changed |= *id != next;
                *id = next;
            }
        }
        changed
    }

    /// Removes an item and its whole subtree, closing any live tab views.
    pub fn remove(&mut self, id: ItemId) -> Vec<Effect> {
        let Some(item) = self.items.get(&id) else {
            return Vec::new();
        };
        match item.parent {
            Some(parent) => {
                if let Some(list) = self.children.get_mut(&parent) {
                    list.retain(|x| *x != id);
                }
            }
            None => {
                if let Some(list) = self.roots.get_mut(&item.placement) {
                    list.retain(|x| *x != id);
                }
            }
        }
        let mut effects = Vec::new();
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            stack.extend(self.children.remove(&next).unwrap_or_default());
            self.pending_navigations.remove(&next);
            self.opening.remove(&next);
            if let Some(removed) = self.items.remove(&next) {
                if removed.tab().is_some_and(TabState::has_view) {
                    effects.push(Effect::Close { id: next });
                }
            }
        }
        effects
    }

    /// Removes items whose ownership is directly proven by the exact `Spaces`
    /// aggregate removal proof. A space absent from that proof is never
    /// inferred to belong to the profile. Returns at most `MAX_SESSION_ITEMS`
    /// native close effects.
    pub fn remove_for_profile(&mut self, spaces: &RemovedProfileSpaces) -> Vec<Effect> {
        let removed_spaces: HashSet<_> = spaces.ids().iter().copied().collect();
        let owned: HashSet<ItemId> = self
            .items
            .iter()
            .filter_map(|(id, item)| {
                let owned = match item.placement {
                    Placement::Favorites { space } | Placement::Space { space, .. } => {
                        removed_spaces.contains(&space)
                    }
                };
                owned.then_some(*id)
            })
            .collect();
        if owned.is_empty() {
            return Vec::new();
        }

        let mut ordered: Vec<ItemId> = owned.iter().copied().collect();
        ordered.sort_unstable();
        let effects = ordered
            .iter()
            .filter(|id| {
                self.items
                    .get(id)
                    .and_then(Item::tab)
                    .is_some_and(TabState::has_view)
            })
            .map(|id| Effect::Close { id: *id })
            .collect();

        // Preserve any structurally unexpected child that does not itself
        // carry direct ownership proof. Re-rooting is safer than recursively
        // deleting across an invalid ownership boundary.
        let mut reroot = Vec::new();
        for parent in &ordered {
            if let Some(children) = self.children.remove(parent) {
                for child in children {
                    if owned.contains(&child) {
                        continue;
                    }
                    let Some(item) = self.items.get_mut(&child) else {
                        continue;
                    };
                    if item.parent == Some(*parent) {
                        item.parent = None;
                        reroot.push((item.placement, child));
                    }
                }
            }
        }

        for roots in self.roots.values_mut() {
            roots.retain(|id| !owned.contains(id));
        }
        for children in self.children.values_mut() {
            children.retain(|id| !owned.contains(id));
        }
        for (placement, id) in reroot {
            let roots = self.roots.entry(placement).or_default();
            if !roots.contains(&id) {
                roots.push(id);
            }
        }
        for id in ordered {
            self.pending_navigations.remove(&id);
            self.opening.remove(&id);
            self.items.remove(&id);
        }
        self.roots.retain(|_, roots| !roots.is_empty());
        self.children.retain(|_, children| !children.is_empty());
        effects
    }

    pub fn navigate(&mut self, id: ItemId, input: &str) -> Vec<Effect> {
        let Some(url) = navigation::classify(input) else {
            return Vec::new();
        };
        if !self
            .tab(id)
            .is_some_and(|tab| tab.content == TabContent::Web)
        {
            return Vec::new();
        }
        let request = self.mint_navigation_request();
        self.pending_navigations.insert(
            id,
            PendingNavigation {
                request,
                url: Some(url.clone()),
            },
        );
        let Some(tab) = self.tab_mut(id) else {
            // Keep this path non-panicking even if a future mutation is added
            // between the existence check and this borrow.  A failed admission
            // must not leave a request that can later be attributed to another
            // native view generation.
            self.pending_navigations.remove(&id);
            return Vec::new();
        };
        // An error document still fills the view until the next one commits.
        if !tab.failure_covers_page() {
            tab.failure = None;
        }
        if tab.view {
            vec![Effect::Navigate {
                id,
                url: url.to_string(),
                request,
            }]
        } else {
            tab.view = true;
            let effect = Effect::CreateView {
                id,
                url: url.to_string(),
            };
            self.opening.insert(id, url);
            vec![effect]
        }
    }

    /// Reserves one exact first-navigation intent while a native tabs.create
    /// reply is pending. A later admitted navigation supersedes this marker
    /// even if that later native load fails and removes its own request.
    pub fn reserve_deferred_navigation(&mut self, id: ItemId) -> Option<NavigationRequestId> {
        if !self
            .tab(id)
            .is_some_and(|tab| tab.content == TabContent::Web && !tab.view && tab.url.is_none())
        {
            return None;
        }
        let request = self.mint_navigation_request();
        self.pending_navigations
            .insert(id, PendingNavigation { request, url: None });
        Some(request)
    }

    pub fn pending_navigation_request(&self, id: ItemId) -> Option<NavigationRequestId> {
        self.pending_navigations
            .get(&id)
            .map(|pending| pending.request)
    }

    pub fn pending_navigation_url(&self, id: ItemId) -> Option<&Url> {
        self.pending_navigations.get(&id)?.url.as_ref()
    }

    fn mint_navigation_request(&mut self) -> NavigationRequestId {
        self.next_navigation_request = self.next_navigation_request.wrapping_add(1);
        if self.next_navigation_request == 0 {
            self.next_navigation_request = 1;
        }
        NavigationRequestId(self.next_navigation_request)
    }

    /// Attach a preconfigured native popup without issuing Create/Navigate or
    /// claiming a URL commit. Only later native observations attribute content.
    pub fn adopt_native_view(&mut self, id: ItemId) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        if tab.content != TabContent::Web || tab.view || tab.url.is_some() {
            return false;
        }
        tab.view = true;
        tab.loading = true;
        true
    }

    /// Marks an already broker-authorized native extension guest ready for
    /// presentation. This does not create an ordinary page WebView or URL.
    pub fn adopt_extension_view(&mut self, id: ItemId) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        if tab.content != TabContent::ExtensionOwned || tab.view || tab.url.is_some() {
            return false;
        }
        tab.view = true;
        tab.loading = false;
        true
    }

    pub fn ensure_view(&mut self, id: ItemId) -> Vec<Effect> {
        if let Some(tab) = self.tab_mut(id) {
            if tab.content == TabContent::Web && !tab.view {
                if let Some(url) = tab.url.clone() {
                    tab.view = true;
                    let effect = Effect::CreateView {
                        id,
                        url: url.to_string(),
                    };
                    self.opening.insert(id, url);
                    return vec![effect];
                }
            }
        }
        Vec::new()
    }

    pub fn tab_ids(&self) -> Vec<ItemId> {
        self.items
            .iter()
            .filter_map(|(id, item)| item.tab().map(|_| *id))
            .collect()
    }

    pub fn view_ids(&self) -> Vec<ItemId> {
        self.items
            .iter()
            .filter(|(_, item)| {
                item.tab()
                    .is_some_and(|tab| tab.content == TabContent::Web && tab.has_view())
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Drops the tab's webview but keeps the item; activation recreates it.
    pub fn hibernate(&mut self, id: ItemId) -> Vec<Effect> {
        if !self
            .tab(id)
            .is_some_and(|tab| tab.content == TabContent::Web)
        {
            return Vec::new();
        }
        if self.mark_view_discarded(id) {
            vec![Effect::Close { id }]
        } else {
            Vec::new()
        }
    }

    /// Records an engine-acknowledged native discard without emitting a
    /// second close. Used only after the engine has physically destroyed the
    /// exact view generation and released its same-id reuse gate.
    pub fn mark_view_discarded(&mut self, id: ItemId) -> bool {
        self.pending_navigations.remove(&id);
        self.opening.remove(&id);
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        if !tab.view {
            return false;
        }
        tab.view = false;
        tab.capture = None;
        tab.audio.silence();
        tab.loading = false;
        tab.lifecycle = Lifecycle::Hibernated;
        // The error document went with the view.
        if tab.failure_covers_page() {
            tab.failure = None;
        }
        true
    }

    pub fn set_lifecycle(&mut self, id: ItemId, lifecycle: Lifecycle) {
        if let Some(tab) = self.tab_mut(id) {
            tab.lifecycle = lifecycle;
        }
    }

    pub fn set_last_active(&mut self, id: ItemId, at_ms: u64) {
        if let Some(tab) = self.tab_mut(id) {
            tab.last_active_ms = Some(at_ms);
        }
    }

    /// Roll back the optimistic `view` bit when the native engine cannot
    /// create a controller. The next explicit navigation/activation can then
    /// retry instead of leaving an unrecoverable blank tab.
    /// A tab whose page could not be opened keeps its address and says why,
    /// with the address to try again, instead of an empty pane.
    pub fn view_creation_failed(&mut self, id: ItemId) {
        let pending = self
            .pending_navigations
            .remove(&id)
            .and_then(|pending| pending.url);
        let opening = self.opening.remove(&id);
        if let Some(tab) = self.tab_mut(id) {
            tab.view = false;
            tab.capture = None;
            tab.audio.silence();
            tab.loading = false;
            tab.lifecycle = Lifecycle::Hibernated;
            if tab.content == TabContent::Web && tab.failure.is_none() {
                if let Some(url) = pending.or(opening).or_else(|| tab.url.clone()) {
                    tab.failure = Some(Box::new(crate::item::NavigationFailure {
                        url,
                        reason: crate::ports::engine::NavigationFailureReason::Other,
                        covers_page: false,
                        can_continue: false,
                    }));
                }
            }
            if tab.url.is_none() {
                if let Some(host) = tab
                    .failure
                    .as_ref()
                    .and_then(|failure| failure.url.host_str())
                {
                    tab.title = host.to_owned();
                }
            }
        }
    }

    /// Whether the tab's title changed.
    pub fn set_title(&mut self, id: ItemId, title: String) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        let title = sanitize_page_title(&title);
        if tab.title == title {
            return false;
        }
        tab.title = title;
        true
    }

    /// Shows a local file's name in place of its tab's marker title.
    pub fn set_document_name(&mut self, id: ItemId, name: &str) -> bool {
        let Some(tab) = self
            .tab_mut(id)
            .filter(|tab| tab.content == TabContent::BrowserOwned(BrowserOwnedTab::LocalFile))
        else {
            return false;
        };
        let name = Some(sanitize_page_title(name).into_boxed_str());
        if tab.document_name == name {
            return false;
        }
        tab.document_name = name;
        true
    }

    /// A tab's personal name is independent of every later page title event.
    pub fn set_custom_tab_title(&mut self, id: ItemId, title: Option<&str>) -> bool {
        let Some(tab) = self
            .tab_mut(id)
            .filter(|tab| tab.content == TabContent::Web && tab.url.is_some())
        else {
            return false;
        };
        let next = match title {
            None => None,
            Some(title) => match sanitize_custom_tab_title(title) {
                Some(title) => Some(title.into_boxed_str()),
                None => return false,
            },
        };
        tab.custom_title = next;
        true
    }

    pub fn set_loading(&mut self, id: ItemId, loading: bool) {
        if let Some(tab) = self.tab_mut(id) {
            tab.loading = loading;
        }
    }

    /// A sign-in prompt holds the page's load, so nothing else replaces it
    /// while it waits; a newer sign-in prompt does.
    pub fn set_page_request(&mut self, id: ItemId, request: crate::item::PageRequest) -> bool {
        use crate::item::PageRequest;
        match self.tab_mut(id) {
            Some(tab)
                if tab.content == TabContent::Web
                    && (matches!(request, PageRequest::HttpAuth(_))
                        || !matches!(
                            tab.page_request.as_deref(),
                            Some(PageRequest::HttpAuth(_))
                        )) =>
            {
                tab.page_request = Some(Box::new(request));
                tab.page_request_serial = tab.page_request_serial.wrapping_add(1);
                true
            }
            _ => false,
        }
    }

    pub fn take_page_request(&mut self, id: ItemId) -> Option<crate::item::PageRequest> {
        self.tab_mut(id)?
            .page_request
            .take()
            .map(|request| *request)
    }

    /// A new tab from this page did open, so an earlier refusal is moot.
    pub fn clear_blocked_popup(&mut self, id: ItemId) -> bool {
        match self.tab_mut(id) {
            Some(tab)
                if matches!(
                    tab.page_request.as_deref(),
                    Some(crate::item::PageRequest::Popup { .. })
                ) =>
            {
                tab.page_request = None;
                true
            }
            _ => false,
        }
    }
    /// Whether `url` is the blank page a refused first page is built on,
    /// which never replaces the explanation.
    pub fn is_refused_stand_in(&self, id: ItemId, url: &Url) -> bool {
        url.as_str() == "about:blank"
            // A blank page the person asked for is theirs, and commits.
            && self
                .pending_navigations
                .get(&id)
                .is_none_or(|pending| pending.url.as_ref() != Some(url))
            && self
                .tab(id)
                .and_then(|tab| tab.failure.as_deref())
                .is_some_and(|failure| {
                    matches!(
                        failure.reason,
                        crate::ports::engine::NavigationFailureReason::Blocked(_)
                    )
                })
    }

    pub fn set_committed_url(&mut self, id: ItemId, url: Url) -> bool {
        if self.is_refused_stand_in(id, &url) {
            return false;
        }
        if let Some(tab) = self.tab_mut(id) {
            if tab.content != TabContent::Web {
                return false;
            }
            tab.url = Some(url);
            tab.page_request = None;
            tab.failure = None;
            self.pending_navigations.remove(&id);
            self.opening.remove(&id);
            true
        } else {
            false
        }
    }

    /// A tab whose only page was refused before it loaded keeps neither its
    /// address nor its title, as a new tab would.
    pub fn forget_unloaded_page(&mut self, id: ItemId) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        tab.url = None;
        tab.title = TabState::new().title;
        true
    }

    /// Drops the tab's failure, so the page under it, if any, shows again.
    pub fn clear_navigation_failure(&mut self, id: ItemId) -> bool {
        self.tab_mut(id)
            .is_some_and(|tab| tab.failure.take().is_some())
    }

    /// Clears only the still-current intent. A delayed failure from an older
    /// native request cannot cancel a newer navigation.
    pub fn navigation_failed(&mut self, id: ItemId, request: NavigationRequestId) -> bool {
        let current = self
            .pending_navigations
            .get(&id)
            .is_some_and(|pending| pending.request == request);
        if current {
            self.pending_navigations.remove(&id);
        }
        current
    }

    /// Remembers why the address the person asked for, or the one a view was
    /// opened for, did not load, so chrome can say so and offer it again. A
    /// page's own navigation away from a shown document is left alone, unless
    /// the engine replaced that document (`replaced_page`): then the failure
    /// covers the view whoever started the navigation. `failed` is the
    /// address the engine itself names, when it names one.
    pub fn record_navigation_failure(
        &mut self,
        id: ItemId,
        reason: crate::ports::engine::NavigationFailureReason,
        failed: Option<Url>,
        replaced_page: bool,
    ) -> bool {
        let asked = self
            .pending_navigations
            .get(&id)
            .and_then(|pending| pending.url.clone())
            .or_else(|| self.opening.get(&id).cloned());
        // A refused page requested nothing, and a tab's first one may be
        // refused before its view is counted; it covers either way.
        let refused = matches!(
            reason,
            crate::ports::engine::NavigationFailureReason::Blocked(_)
        );
        let covers_page =
            replaced_page && (refused || self.tab(id).is_some_and(TabState::has_view));
        if asked.is_none() && !covers_page {
            return false;
        }
        let Some(url) = failed.or(asked) else {
            return false;
        };
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        tab.failure = Some(Box::new(crate::item::NavigationFailure {
            url,
            reason,
            covers_page,
            can_continue: false,
        }));
        true
    }

    /// A failure of `url` the tab no longer waits on, such as an https try
    /// whose http load could not be sent: it shows as any failed load does.
    pub fn record_failure_at(
        &mut self,
        id: ItemId,
        reason: crate::ports::engine::NavigationFailureReason,
        url: Url,
    ) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        tab.failure = Some(Box::new(crate::item::NavigationFailure {
            url,
            reason,
            covers_page: false,
            can_continue: false,
        }));
        true
    }

    /// A page the lists refused covers the tab. A refusal is dropped when the
    /// person has since asked for something else: it must name the pending
    /// request, or, unattributed, the very address that request is for.
    pub fn record_refusal(
        &mut self,
        id: ItemId,
        reason: crate::ports::engine::NavigationBlockReason,
        url: Url,
        request: Option<NavigationRequestId>,
        can_continue: bool,
    ) -> bool {
        if let Some(pending) = self.pending_navigations.get(&id) {
            let current = match request {
                Some(request) => request == pending.request,
                // A view's first load reaches the engine without a request,
                // so a refusal where it redirects names none and is still it.
                None => {
                    pending.url.as_ref() == Some(&url)
                        || (pending.url.is_some() && self.opening.get(&id) == pending.url.as_ref())
                }
            };
            if !current {
                return false;
            }
        }
        if !self.record_navigation_failure(
            id,
            crate::ports::engine::NavigationFailureReason::Blocked(reason),
            Some(url),
            true,
        ) {
            return false;
        }
        // The refused navigation is over; nothing else waits on it.
        self.pending_navigations.remove(&id);
        if let Some(failure) = self.tab_mut(id).and_then(|tab| tab.failure.as_mut()) {
            failure.can_continue = can_continue;
        }
        true
    }

    #[cfg(test)]
    fn pending_navigation(&self, id: ItemId) -> Option<NavigationRequestId> {
        self.pending_navigation_request(id)
    }

    pub fn set_committed_url_str(&mut self, id: ItemId, url: &str) -> bool {
        if let Ok(parsed) = Url::parse(url) {
            if !navigation::is_browser_target(&parsed) {
                return false;
            }
            return self.set_committed_url(id, parsed);
        }
        false
    }

    pub fn set_zoom(&mut self, id: ItemId, zoom: f64) {
        if let Some(tab) = self.tab_mut(id) {
            tab.zoom = zoom;
        }
    }

    pub fn set_nav_flags(&mut self, id: ItemId, can_go_back: bool, can_go_forward: bool) {
        if let Some(tab) = self.tab_mut(id) {
            tab.can_go_back = can_go_back;
            tab.can_go_forward = can_go_forward;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ProfileId, SpaceId};
    use crate::item::SpaceSection;
    use crate::spaces::{Space, Spaces};
    use proptest::prelude::*;

    fn id(n: u128) -> ItemId {
        ItemId::from(n)
    }

    fn today() -> Placement {
        Placement::Space {
            space: SpaceId::from(1),
            section: SpaceSection::Today,
        }
    }

    #[test]
    fn drag_into_pinned_folder_preserves_view_and_refuses_another_space() {
        let mut items = Items::default();
        let own = folder(&mut items, 88);
        let tab = id(89);
        let first = id(90);
        let last = id(91);
        assert!(items.insert_tab(tab, today()));
        assert!(items.insert_tab(first, today()));
        assert!(items.insert_tab(last, today()));
        items.navigate(tab, "https://live.example");
        assert!(items.tab(tab).unwrap().has_view());
        assert!(items.set_folder_pinned(own, true));

        assert!(items.move_tab_to_folder(tab, own));
        assert_eq!(items.children(own), &[tab]);
        assert_eq!(
            items.get(tab).unwrap().placement,
            items.get(own).unwrap().placement
        );
        assert!(items.tab(tab).unwrap().has_view());

        let other = id(92);
        assert!(items.insert(Item {
            id: other,
            parent: None,
            placement: Placement::Space {
                space: SpaceId::from(2),
                section: SpaceSection::Today
            },
            kind: ItemKind::Folder {
                name: "Elsewhere".into(),
                collapsed: true,
                appearance: Default::default()
            },
        }));
        assert!(!items.move_tab_to_folder(tab, other));
        assert_eq!(items.children(own), &[tab]);
        assert!(items.move_tab_to_root(tab, today(), Some(last)));
        assert_eq!(items.roots(today()), &[first, tab, last]);
        assert!(items.tab(tab).unwrap().has_view());
    }
    #[test]
    fn extension_guest_requires_explicit_adoption_and_closes_without_lru_admission() {
        let mut items = Items::default();
        let id = ItemId::from(90);
        assert!(items.insert_extension_tab(id, today()));
        assert!(items.ensure_view(id).is_empty());
        assert!(items.navigate(id, "https://example.test/").is_empty());
        assert!(!items.adopt_native_view(id));
        assert!(items.adopt_extension_view(id));
        assert!(items.tab(id).unwrap().has_view());
        assert!(items.view_ids().is_empty());
        assert!(items.hibernate(id).is_empty());
        assert_eq!(items.remove(id), vec![Effect::Close { id }]);
    }

    fn folder(items: &mut Items, fid: u128) -> ItemId {
        let fid = id(fid);
        assert!(items.insert(Item {
            id: fid,
            parent: None,
            placement: today(),
            kind: ItemKind::Folder {
                name: "F".into(),
                collapsed: false,
                appearance: FolderAppearance::default(),
            },
        }));
        fid
    }

    #[test]
    fn profile_removal_requires_direct_ownership_and_preserves_unknown_spaces() {
        let target = ProfileId::from(1);
        let other = ProfileId::from(2);
        let target_space = SpaceId::from(10);
        let other_space = SpaceId::from(11);
        let unknown_space = SpaceId::from(99);
        let mut spaces = Spaces::default();
        for (id, profile) in [(target_space, target), (other_space, other)] {
            assert!(spaces.insert(Space {
                id,
                profile,
                name: "Space".into(),
                look: Default::default(),
            }));
        }

        let target_favorite = id(1);
        let target_tab = id(2);
        let other_tab = id(3);
        let unknown_tab = id(4);
        let target_folder = id(5);
        let structurally_foreign_child = id(6);
        let mut items = Items::default();
        assert!(items.insert_tab(
            target_favorite,
            Placement::Favorites {
                space: target_space
            },
        ));
        assert!(items.insert_tab(
            target_tab,
            Placement::Space {
                space: target_space,
                section: SpaceSection::Today,
            },
        ));
        assert!(items.insert_tab(
            other_tab,
            Placement::Space {
                space: other_space,
                section: SpaceSection::Today,
            },
        ));
        assert!(items.insert_tab(
            unknown_tab,
            Placement::Space {
                space: unknown_space,
                section: SpaceSection::Today,
            },
        ));
        assert!(items.insert(Item {
            id: target_folder,
            parent: None,
            placement: Placement::Favorites {
                space: target_space,
            },
            kind: ItemKind::Folder {
                name: "F".into(),
                collapsed: false,
                appearance: FolderAppearance::default(),
            },
        }));
        assert!(items.insert_tab(
            structurally_foreign_child,
            Placement::Favorites { space: other_space },
        ));

        for tab in [target_favorite, target_tab, other_tab, unknown_tab] {
            assert!(!items.navigate(tab, "https://example.com").is_empty());
        }

        // Model a damaged internal parent edge. Direct placement ownership,
        // not ancestry, must decide whether the child is deleted.
        items
            .roots
            .get_mut(&Placement::Favorites { space: other_space })
            .unwrap()
            .retain(|id| *id != structurally_foreign_child);
        items
            .items
            .get_mut(&structurally_foreign_child)
            .unwrap()
            .parent = Some(target_folder);
        items
            .children
            .entry(target_folder)
            .or_default()
            .push(structurally_foreign_child);

        let proof = spaces.remove_for_profile(target);
        let effects = items.remove_for_profile(&proof);
        assert_eq!(
            effects,
            vec![
                Effect::Close {
                    id: target_favorite,
                },
                Effect::Close { id: target_tab },
            ]
        );
        for removed in [target_favorite, target_tab, target_folder] {
            assert!(items.get(removed).is_none());
        }
        for preserved in [other_tab, unknown_tab, structurally_foreign_child] {
            assert!(items.get(preserved).is_some());
        }
        assert_eq!(items.get(structurally_foreign_child).unwrap().parent, None);
        assert_eq!(
            items.roots(Placement::Favorites { space: other_space }),
            &[structurally_foreign_child]
        );
    }

    #[test]
    fn item_tree_depth_is_bounded_before_recursive_consumers_see_it() {
        let mut items = Items::default();
        let mut parent = folder(&mut items, 1);
        for depth in 1..=crate::session::MAX_ITEM_TREE_DEPTH {
            let child = id(depth as u128 + 1);
            assert!(items.insert(Item {
                id: child,
                parent: Some(parent),
                placement: today(),
                kind: ItemKind::Folder {
                    name: "F".into(),
                    collapsed: false,
                    appearance: FolderAppearance::default(),
                },
            }));
            parent = child;
        }

        assert!(!items.insert(Item {
            id: id(10_000),
            parent: Some(parent),
            placement: today(),
            kind: ItemKind::Tab(TabState::new()),
        }));
        assert_eq!(items.items.len(), crate::session::MAX_ITEM_TREE_DEPTH + 1);
    }

    #[test]
    fn a_restored_page_that_fails_to_load_keeps_its_address_and_reason() {
        use crate::ports::engine::NavigationFailureReason as Reason;
        let mut items = Items::default();
        let url = Url::parse("http://localhost:5173/app").unwrap();
        assert!(items.insert_unloaded_tab(id(1), today(), url.clone(), "Dev app"));
        assert_eq!(items.ensure_view(id(1)).len(), 1);

        assert!(items.record_navigation_failure(id(1), Reason::Unreachable, None, false));
        items.view_creation_failed(id(1));

        let tab = items.tab(id(1)).unwrap();
        assert!(!tab.has_view());
        assert_eq!(tab.title, "Dev app");
        assert_eq!(tab.url.as_ref(), Some(&url));
        let failure = tab.failure.as_deref().unwrap();
        assert_eq!((&failure.url, failure.reason), (&url, Reason::Unreachable));
    }

    #[test]
    fn a_page_navigation_after_commit_is_not_a_tab_failure() {
        use crate::ports::engine::NavigationFailureReason as Reason;
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        items.navigate(id(1), "example.com");
        assert!(items.set_committed_url_str(id(1), "https://example.com/"));

        assert!(!items.record_navigation_failure(id(1), Reason::Offline, None, false));
        assert!(items.tab(id(1)).unwrap().failure.is_none());
    }

    #[test]
    fn a_replaced_page_is_covered_by_its_failure_until_a_document_commits() {
        use crate::ports::engine::NavigationFailureReason as Reason;
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        items.navigate(id(1), "example.com");
        assert!(items.set_committed_url_str(id(1), "https://example.com/"));
        let failed = Url::parse("https://example.com/down").unwrap();

        // A link the page followed: no address was asked for, yet the page
        // it left is gone.
        assert!(items.record_navigation_failure(
            id(1),
            Reason::Unreachable,
            Some(failed.clone()),
            true
        ));
        let tab = items.tab(id(1)).unwrap();
        let failure = tab.failure.as_deref().unwrap();
        assert_eq!((&failure.url, failure.covers_page), (&failed, true));
        assert!(tab.has_view() && !tab.shows_page());
        assert_eq!(tab.url.as_ref().unwrap().as_str(), "https://example.com/");

        // Retrying keeps the error document covered while it loads.
        assert_eq!(items.navigate(id(1), failed.as_str()).len(), 1);
        assert!(!items.tab(id(1)).unwrap().shows_page());

        assert!(items.set_committed_url(id(1), failed.clone()));
        let tab = items.tab(id(1)).unwrap();
        assert!(tab.failure.is_none() && tab.shows_page());
    }

    #[test]
    fn a_covering_failure_needs_a_view_and_goes_with_it() {
        use crate::ports::engine::NavigationFailureReason as Reason;
        let failed = Url::parse("https://example.com/down").unwrap();
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        assert!(!items.record_navigation_failure(
            id(1),
            Reason::Offline,
            Some(failed.clone()),
            true
        ));

        items.navigate(id(1), "example.com");
        assert!(items.set_committed_url_str(id(1), "https://example.com/"));
        assert!(items.record_navigation_failure(id(1), Reason::Offline, Some(failed), true));
        assert!(items.mark_view_discarded(id(1)));
        let tab = items.tab(id(1)).unwrap();
        assert!(
            tab.failure.is_none(),
            "the error document went with the view"
        );
        assert!(!tab.shows_page());
    }

    #[test]
    fn navigate_creates_view_then_navigates() {
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        assert!(!items.tab(id(1)).unwrap().has_view());

        let fx = items.navigate(id(1), "example.com");
        assert_eq!(
            fx,
            vec![Effect::CreateView {
                id: id(1),
                url: "https://example.com/".into()
            }]
        );
        assert!(items.tab(id(1)).unwrap().has_view());
        assert!(items.tab(id(1)).unwrap().url.is_none());
        assert!(!items.tab(id(1)).unwrap().loading);
        assert_eq!(
            items.pending_navigation(id(1)),
            Some(NavigationRequestId(1))
        );

        items.set_committed_url_str(id(1), "https://example.com/");
        assert_eq!(
            items.tab(id(1)).unwrap().url.as_ref().map(Url::as_str),
            Some("https://example.com/")
        );
        assert_eq!(items.pending_navigation(id(1)), None);

        let fx = items.navigate(id(1), "github.com");
        assert_eq!(
            fx,
            vec![Effect::Navigate {
                id: id(1),
                url: "https://github.com/".into(),
                request: NavigationRequestId(2),
            }]
        );
        // An intent is never exposed as the page currently displayed.
        assert_eq!(
            items.tab(id(1)).unwrap().url.as_ref().map(Url::as_str),
            Some("https://example.com/")
        );
        assert_eq!(
            items.pending_navigation(id(1)),
            Some(NavigationRequestId(2))
        );
    }

    #[test]
    fn an_unloaded_tab_knows_its_page_without_a_view() {
        let mut items = Items::default();
        let kept = Placement::Favorites {
            space: SpaceId::from(1),
        };
        let url = Url::parse("https://app.slack.com/client").unwrap();
        assert!(items.insert_unloaded_tab(id(1), kept, url, "Slack\u{202e}"));
        let tab = items.tab(id(1)).unwrap();
        assert!(!tab.has_view());
        assert_eq!(tab.title, "Slack");
        assert_eq!(
            tab.url.as_ref().map(Url::as_str),
            Some("https://app.slack.com/client")
        );
        assert_eq!(items.roots(kept), &[id(1)]);
        assert!(matches!(
            items.ensure_view(id(1)).as_slice(),
            [Effect::CreateView { url, .. }] if url == "https://app.slack.com/client"
        ));

        let script = Url::parse("javascript:alert(1)").unwrap();
        assert!(!items.insert_unloaded_tab(id(2), kept, script, "x"));
        assert!(items.tab(id(2)).is_none());
    }

    #[test]
    fn acknowledged_native_discard_preserves_metadata_without_a_second_close() {
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        assert!(matches!(
            items.navigate(id(1), "https://example.com/path").as_slice(),
            [Effect::CreateView { .. }]
        ));
        assert!(items.set_committed_url_str(id(1), "https://example.com/path"));
        items.set_title(id(1), "Kept title".into());

        assert!(items.mark_view_discarded(id(1)));
        let tab = items.tab(id(1)).unwrap();
        assert!(!tab.has_view());
        assert_eq!(tab.lifecycle, Lifecycle::Hibernated);
        assert_eq!(tab.title, "Kept title");
        assert_eq!(
            tab.url.as_ref().map(Url::as_str),
            Some("https://example.com/path")
        );
        assert!(!items.mark_view_discarded(id(1)));
        assert!(matches!(
            items.ensure_view(id(1)).as_slice(),
            [Effect::CreateView { url, .. }] if url == "https://example.com/path"
        ));
    }

    #[test]
    fn only_current_navigation_failure_clears_pending_intent() {
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        items.navigate(id(1), "first.example");
        let fx = items.navigate(id(1), "second.example");
        let Effect::Navigate { request, .. } = fx[0] else {
            panic!("existing view navigation expected");
        };

        assert!(!items.navigation_failed(id(1), NavigationRequestId(1)));
        assert_eq!(items.pending_navigation(id(1)), Some(request));
        assert!(items.navigation_failed(id(1), request));
        assert_eq!(items.pending_navigation(id(1)), None);
        assert!(items.tab(id(1)).unwrap().url.is_none());
    }

    #[test]
    fn a_refused_first_page_s_blank_stand_in_is_expected_and_never_commits() {
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        let blank = Url::parse("about:blank").unwrap();
        // Before any refusal a blank page is an ordinary commit.
        assert!(!items.is_refused_stand_in(id(1), &blank));
        assert!(items.record_navigation_failure(
            id(1),
            crate::ports::engine::NavigationFailureReason::Blocked(
                crate::ports::engine::NavigationBlockReason::Badware,
            ),
            Some(Url::parse("https://scam.example/").unwrap()),
            true,
        ));
        assert!(items.is_refused_stand_in(id(1), &blank));
        assert!(!items.set_committed_url(id(1), blank.clone()));
        assert!(items.tab(id(1)).unwrap().failure.is_some());
        // A blank page the person asks for themselves commits over it.
        items.navigate(id(1), "about:blank");
        assert!(!items.is_refused_stand_in(id(1), &blank));
        assert!(items.set_committed_url(id(1), blank));
        assert!(items.record_navigation_failure(
            id(1),
            crate::ports::engine::NavigationFailureReason::Blocked(
                crate::ports::engine::NavigationBlockReason::Badware,
            ),
            Some(Url::parse("https://scam.example/").unwrap()),
            true,
        ));
        // A real page the person then opens commits as usual.
        let page = Url::parse("https://news.example/").unwrap();
        assert!(!items.is_refused_stand_in(id(1), &page));
        assert!(items.set_committed_url(id(1), page));
    }

    #[test]
    fn insert_refuses_duplicate_and_bad_parent() {
        let mut items = Items::default();
        assert!(items.insert_tab(id(1), today()));
        assert!(!items.insert_tab(id(1), today()));

        // parent must exist and be a folder
        assert!(!items.insert(Item {
            id: id(2),
            parent: Some(id(1)),
            placement: today(),
            kind: ItemKind::Tab(TabState::new()),
        }));
        assert!(!items.insert(Item {
            id: id(3),
            parent: Some(id(99)),
            placement: today(),
            kind: ItemKind::Tab(TabState::new()),
        }));
    }

    #[test]
    fn selected_tab_arrangement_undo_preserves_titles_and_refuses_new_tree_edits() {
        let mut items = Items::default();
        for n in [10, 11, 12, 13] {
            assert!(items.insert_tab(id(n), today()));
            assert!(items.set_committed_url_str(id(n), "https://example.test/"));
        }
        let existing = folder(&mut items, 50);
        assert!(items.move_tab_to_folder(id(12), existing));
        let before = items.tab_arrangement(today()).unwrap();
        assert!(items.group_tabs(id(60), "Selected", &[id(10), id(12)]));
        let after = items.tab_arrangement(today()).unwrap();
        assert!(items.set_title(id(12), "Changed after group".into()));
        assert!(items.restore_tab_arrangement(&before, &after));
        assert_eq!(items.tab_arrangement(today()).unwrap(), before);
        assert_eq!(items.tab(id(12)).unwrap().title, "Changed after group");
        assert!(items.get(id(60)).is_none());

        assert!(items.group_tabs(id(61), "Second group", &[id(10), id(12)]));
        let after = items.tab_arrangement(today()).unwrap();
        assert!(items.insert_tab(id(14), today()));
        let later = items.tab_arrangement(today()).unwrap();
        assert!(!items.restore_tab_arrangement(&before, &after));
        assert_eq!(items.tab_arrangement(today()).unwrap(), later);
    }

    #[test]
    fn selected_tab_sort_keeps_other_tabs_and_folders_in_their_slots() {
        let mut items = Items::default();
        for n in [10, 11, 12, 13, 14, 15, 16] {
            assert!(items.insert_tab(id(n), today()));
        }
        let keep = folder(&mut items, 50);
        for n in [14, 15, 16] {
            assert!(items.move_tab_to_folder(id(n), keep));
        }
        assert!(items.sort_tab_subset(&[id(12), id(16), id(10), id(14)]));
        assert_eq!(
            items.roots(today()),
            &[id(12), id(11), id(10), id(13), keep]
        );
        assert_eq!(items.children(keep), &[id(16), id(15), id(14)]);
        let after = items.tab_arrangement(today()).unwrap();
        assert!(!items.sort_tab_subset(&[id(10), id(10)]));
        assert!(!items.sort_tab_subset(&[id(10), id(90)]));
        assert_eq!(items.tab_arrangement(today()).unwrap(), after);
    }

    #[test]
    fn putting_an_open_tab_in_a_folder_keeps_its_live_view() {
        let mut items = Items::default();
        let f = folder(&mut items, 10);
        let live = id(11);
        assert!(items.insert_tab(live, today()));
        assert!(!items.navigate(live, "https://example.test/").is_empty());
        assert!(items.tab(live).unwrap().has_view());

        assert!(items.move_tab_to_folder(live, f));
        assert_eq!(items.roots(today()), &[f]);
        assert_eq!(items.children(f), &[live]);
        assert!(items.tab(live).unwrap().has_view());
        check_invariants(&items);
    }

    #[test]
    fn grouping_refuses_a_tab_from_a_different_space_without_partial_moves() {
        let mut items = Items::default();
        let local = id(11);
        let other = id(12);
        let elsewhere = Placement::Space {
            space: SpaceId::from(2),
            section: SpaceSection::Today,
        };
        assert!(items.insert_tab(local, today()));
        assert!(items.insert_tab(other, elsewhere));

        assert!(!items.group_tabs(id(10), "Research", &[local, other]));
        assert!(items.get(id(10)).is_none());
        assert_eq!(items.roots(today()), &[local]);
        assert_eq!(items.roots(elsewhere), &[other]);
        check_invariants(&items);
    }

    #[test]
    fn dissolving_a_folder_promotes_its_children_in_place() {
        let mut items = Items::default();
        let (first, left, right, last) = (id(1), id(2), id(3), id(4));
        for tab in [first, left, right, last] {
            assert!(items.insert_tab(tab, today()));
        }
        let group = id(10);

        assert!(items.group_tabs(group, "Research", &[left, right]));
        assert_eq!(items.roots(today()), &[first, group, last]);
        assert_eq!(items.children(group), &[left, right]);
        assert!(items.dissolve_folder(group));
        assert_eq!(items.roots(today()), &[first, left, right, last]);
        assert!(items.get(group).is_none());
        check_invariants(&items);
    }

    #[test]
    fn remove_folder_removes_subtree_and_closes_views() {
        let mut items = Items::default();
        let f = folder(&mut items, 10);
        assert!(items.insert(Item {
            id: id(11),
            parent: Some(f),
            placement: today(),
            kind: ItemKind::Tab(TabState::new()),
        }));
        items.navigate(id(11), "example.com");
        assert!(items.insert_tab(id(12), today()));

        let fx = items.remove(f);
        assert_eq!(fx, vec![Effect::Close { id: id(11) }]);
        assert!(items.get(f).is_none());
        assert!(items.get(id(11)).is_none());
        assert_eq!(items.roots(today()), &[id(12)]);
    }

    fn check_invariants(items: &Items) {
        let mut seen = std::collections::HashSet::new();
        for (placement, list) in &items.roots {
            for rid in list {
                assert!(seen.insert(*rid), "id listed twice");
                let item = items.get(*rid).expect("root exists");
                assert_eq!(item.parent, None);
                assert_eq!(item.placement, *placement);
            }
        }
        for (parent, list) in &items.children {
            let p = items.get(*parent).expect("parent exists");
            assert!(matches!(p.kind, ItemKind::Folder { .. }));
            for cid in list {
                assert!(seen.insert(*cid), "id listed twice");
                let c = items.get(*cid).expect("child exists");
                assert_eq!(c.parent, Some(*parent));
                assert_eq!(c.placement, p.placement);
            }
        }
        assert_eq!(
            seen.len(),
            items.items.len(),
            "every item is listed exactly once"
        );
    }

    #[derive(Clone, Debug)]
    enum Op {
        InsertTab(u128),
        InsertFolder(u128),
        InsertChild(u128, usize),
        Remove(usize),
        Navigate(usize, String),
    }

    fn ops() -> impl Strategy<Value = Op> {
        prop_oneof![
            (1u128..200).prop_map(Op::InsertTab),
            (1u128..200).prop_map(Op::InsertFolder),
            ((1u128..200), any::<usize>()).prop_map(|(n, i)| Op::InsertChild(n, i)),
            any::<usize>().prop_map(Op::Remove),
            (any::<usize>(), "\\PC*").prop_map(|(i, s)| Op::Navigate(i, s)),
        ]
    }

    proptest! {
        #[test]
        fn invariants_hold_under_random_ops(seq in proptest::collection::vec(ops(), 0..60)) {
            let mut items = Items::default();
            let mut ids: Vec<ItemId> = Vec::new();
            let pick = |ids: &Vec<ItemId>, i: usize| ids.get(i % ids.len().max(1)).copied();
            for op in seq {
                match op {
                    Op::InsertTab(n) => {
                        if items.insert_tab(id(n), today()) {
                            ids.push(id(n));
                        }
                    }
                    Op::InsertFolder(n) => {
                        let item = Item {
                            id: id(n),
                            parent: None,
                            placement: today(),
                            kind: ItemKind::Folder { name: "F".into(), collapsed: false, appearance: Default::default() },
                        };
                        if items.insert(item) {
                            ids.push(id(n));
                        }
                    }
                    Op::InsertChild(n, i) => {
                        if let Some(parent) = pick(&ids, i) {
                            let item = Item {
                                id: id(n),
                                parent: Some(parent),
                                placement: today(),
                                kind: ItemKind::Tab(TabState::new()),
                            };
                            if items.insert(item) {
                                ids.push(id(n));
                            }
                        }
                    }
                    Op::Remove(i) => {
                        if let Some(target) = pick(&ids, i) {
                            items.remove(target);
                            ids.retain(|x| items.get(*x).is_some());
                        }
                    }
                    Op::Navigate(i, s) => {
                        if let Some(target) = pick(&ids, i) {
                            items.navigate(target, &s);
                        }
                    }
                }
                check_invariants(&items);
            }
        }
    }
}
