//! Persistable snapshot of profiles, spaces, the item tree, focus and splits.
//! Restore validates every reference and drops anything dangling: store data
//! is semi-trusted input.

use std::collections::HashSet;

use url::Url;

use crate::ids::{ClosedSessionId, ItemId, ProfileId, SpaceId};
use crate::item::{
    sanitize_custom_tab_title, sanitize_page_title, BrowserOwnedTab, FolderAppearance, Item,
    ItemKind, Placement, SpaceSection, TabContent, TabState,
};
use crate::items::Items;
use crate::navigation;
use crate::profiles::{Profile, ProfileKind, Profiles};
use crate::spaces::{Space, SpaceLook, Spaces};
use crate::split::Pane;

pub const MAX_SESSION_PROFILES: usize = 64;
pub const MAX_SESSION_SPACES: usize = 512;
pub const MAX_SESSION_ITEMS: usize = 1024;
pub const MAX_RECENTLY_CLOSED_TABS: usize = 32;
pub const MAX_SESSION_NAME_CHARS: usize = 256;
pub const MAX_ITEM_TREE_DEPTH: usize = 64;
pub const MAX_SPLIT_DEPTH: usize = 64;
/// Persisted wall-clock times stay within JavaScript's exact integer range.
pub const MAX_EXACT_MS: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SessionState {
    pub profiles: Vec<PersistedProfile>,
    pub spaces: Vec<PersistedSpace>,
    /// DFS order: parents precede children.
    pub items: Vec<PersistedItem>,
    pub active_space: Option<SpaceId>,
    pub active_item: Option<ItemId>,
    pub splits: Option<Pane>,
    #[serde(default)]
    pub recently_closed: Vec<PersistedClosedTab>,
    /// The windows beside the first one. The store keeps them apart from the
    /// snapshot, which earlier versions read and refuse to read with more in it.
    #[serde(default, skip_serializing)]
    pub windows: Vec<PersistedWindow>,
}

/// Browser windows at once, the first one included.
pub const MAX_SESSION_WINDOWS: usize = 10;
pub const MAX_WINDOW_FRAME_BYTES: usize = 512;

/// A window beside the first, as it was left.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistedWindow {
    pub space: SpaceId,
    /// Today's tabs and folders that live in it.
    pub tabs: Vec<ItemId>,
    #[serde(default)]
    pub active: Option<ItemId>,
    #[serde(default)]
    pub splits: Option<Pane>,
    /// Where it stood, as the desktop wrote it.
    #[serde(default)]
    pub frame: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistedProfile {
    pub id: ProfileId,
    pub name: String,
    pub kind: ProfileKind,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistedSpace {
    pub id: SpaceId,
    pub profile: ProfileId,
    pub name: String,
    /// Absent on snapshots from before spaces had looks.
    #[serde(default, skip_serializing_if = "SpaceLook::is_default")]
    pub look: SpaceLook,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistedItem {
    pub id: ItemId,
    pub parent: Option<ItemId>,
    pub placement: Placement,
    pub kind: PersistedKind,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PersistedKind {
    Folder {
        name: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        collapsed: bool,
        #[serde(default, skip_serializing_if = "FolderAppearance::is_default")]
        appearance: FolderAppearance,
    },
    Tab {
        url: String,
        title: String,
        zoom: f64,
        /// Absent on legacy snapshots and for tabs never in front.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_active_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_title: Option<String>,
    },
    /// Browser-owned pages have no navigable URL or native content view.
    BrowserTab { page: BrowserOwnedTab },
}

/// Bounded browser-owned state for restoring a recently closed regular tab.
/// A fresh [`ItemId`] is allocated on restore, so stale native/item authority
/// can never be resurrected with the presentation record.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistedClosedTab {
    pub profile: ProfileId,
    pub space: SpaceId,
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<String>,
    pub zoom: f64,
    /// Absent on legacy snapshots. Never manufacture historical metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<ClosedSessionId>,
    /// Real Unix close time, bounded to JavaScript's exact integer range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at_ms: Option<u64>,
    /// Grouped browser data belongs to UI history, not to the extension sessions API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<ArchivedTabFolder>,
    /// Where the tab stood among its space's open tabs, for putting it back.
    /// Kept for this run only: a snapshot that names it could not be read
    /// back by the release before, so a restart restores to the end.
    #[serde(skip)]
    pub position: Option<u32>,
}

/// Recently closed folders contain only ordinary browsing tabs. Their tree
/// uses indices, never live item IDs; each restored item gets a fresh ID.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedTabFolder {
    pub section: crate::item::SpaceSection,
    pub nodes: Vec<ArchivedFolderNode>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedFolderNode {
    pub parent: Option<u16>,
    pub kind: ArchivedFolderKind,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ArchivedFolderKind {
    Folder {
        name: String,
        collapsed: bool,
        #[serde(default, skip_serializing_if = "FolderAppearance::is_default")]
        appearance: FolderAppearance,
    },
    Tab {
        url: Option<String>,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_title: Option<String>,
        zoom: f64,
    },
}

/// A closed folder should not crowd out open pages in the session snapshot.
pub const MAX_ARCHIVED_FOLDER_BYTES: usize = 1024 * 1024;
pub const MAX_RECENT_FOLDER_BYTES: usize = 2 * MAX_ARCHIVED_FOLDER_BYTES;

impl ArchivedTabFolder {
    pub fn encoded_weight(&self) -> usize {
        self.nodes.iter().fold(0usize, |total, node| {
            let text = match &node.kind {
                ArchivedFolderKind::Folder { name, .. } => name.len(),
                ArchivedFolderKind::Tab {
                    url,
                    title,
                    custom_title,
                    ..
                } => title
                    .len()
                    .saturating_add(url.as_ref().map_or(0, String::len))
                    .saturating_add(custom_title.as_ref().map_or(0, String::len)),
            };
            total
                .saturating_add(128)
                .saturating_add(text.saturating_mul(2))
        })
    }

    pub fn canonicalized(&self) -> Option<Self> {
        if self.nodes.is_empty()
            || self.nodes.len() > MAX_SESSION_ITEMS
            || self.encoded_weight() > MAX_ARCHIVED_FOLDER_BYTES
        {
            return None;
        }
        let mut depths: Vec<usize> = Vec::with_capacity(self.nodes.len());
        let mut nodes: Vec<ArchivedFolderNode> = Vec::with_capacity(self.nodes.len());
        for (index, node) in self.nodes.iter().enumerate() {
            let depth = match node.parent {
                None if index == 0 && matches!(&node.kind, ArchivedFolderKind::Folder { .. }) => 0,
                Some(parent) => {
                    let parent = usize::from(parent);
                    if !matches!(&nodes.get(parent)?.kind, ArchivedFolderKind::Folder { .. }) {
                        return None;
                    }
                    depths[parent] + 1
                }
                _ => return None,
            };
            if depth > MAX_ITEM_TREE_DEPTH {
                return None;
            }
            let kind = match &node.kind {
                ArchivedFolderKind::Folder {
                    name,
                    collapsed,
                    appearance,
                } => ArchivedFolderKind::Folder {
                    name: bounded_name(name, "Folder"),
                    collapsed: *collapsed,
                    appearance: *appearance,
                },
                ArchivedFolderKind::Tab {
                    url,
                    title,
                    custom_title,
                    zoom,
                } => {
                    let url = match url {
                        Some(value) => {
                            let url = Url::parse(value)
                                .ok()
                                .filter(navigation::is_browser_target)?;
                            Some(url.to_string())
                        }
                        None => None,
                    };
                    ArchivedFolderKind::Tab {
                        custom_title: url
                            .as_ref()
                            .and(custom_title.as_deref())
                            .and_then(sanitize_custom_tab_title),
                        url,
                        title: sanitize_page_title(title),
                        zoom: if zoom.is_finite() {
                            zoom.clamp(0.3, 3.0)
                        } else {
                            1.0
                        },
                    }
                }
            };
            depths.push(depth);
            nodes.push(ArchivedFolderNode {
                parent: node.parent,
                kind,
            });
        }
        let checked = Self {
            section: self.section,
            nodes,
        };
        (checked.encoded_weight() <= MAX_ARCHIVED_FOLDER_BYTES).then_some(checked)
    }

    pub fn name(&self) -> Option<&str> {
        match &self.nodes.first()?.kind {
            ArchivedFolderKind::Folder { name, .. } => Some(name),
            ArchivedFolderKind::Tab { .. } => None,
        }
    }

    pub fn first_url(&self) -> Option<&str> {
        self.nodes.iter().find_map(|node| match &node.kind {
            ArchivedFolderKind::Tab { url, .. } => url.as_deref(),
            _ => None,
        })
    }
}

/// Captures a same-section folder without involving native views or a profile.
pub fn capture_closed_folder(items: &Items, folder: ItemId) -> Option<ArchivedTabFolder> {
    let placement @ Placement::Space { section, .. } = items.get(folder)?.placement else {
        return None;
    };
    let mut pending = vec![(folder, None)];
    let mut nodes = Vec::new();
    let mut weight = 0usize;
    while let Some((id, parent)) = pending.pop() {
        if nodes.len() == MAX_SESSION_ITEMS {
            return None;
        }
        let item = items.get(id).filter(|item| item.placement == placement)?;
        let (kind, text) = match &item.kind {
            ItemKind::Folder {
                name,
                collapsed,
                appearance,
            } => (
                ArchivedFolderKind::Folder {
                    name: name.clone(),
                    collapsed: *collapsed,
                    appearance: *appearance,
                },
                name.len(),
            ),
            ItemKind::Tab(tab) if tab.content == TabContent::Web => (
                ArchivedFolderKind::Tab {
                    url: tab.url.as_ref().map(ToString::to_string),
                    title: tab.title.clone(),
                    custom_title: tab.custom_title.as_deref().map(str::to_owned),
                    zoom: tab.zoom,
                },
                tab.title
                    .len()
                    .saturating_add(tab.url.as_ref().map_or(0, |url| url.as_str().len()))
                    .saturating_add(tab.custom_title.as_deref().map_or(0, str::len)),
            ),
            ItemKind::Tab(_) => return None,
        };
        weight = weight
            .saturating_add(128)
            .saturating_add(text.saturating_mul(2));
        if weight > MAX_ARCHIVED_FOLDER_BYTES {
            return None;
        }
        let index = u16::try_from(nodes.len()).ok()?;
        nodes.push(ArchivedFolderNode { parent, kind });
        pending.extend(
            items
                .children(id)
                .iter()
                .rev()
                .map(|child| (*child, Some(index))),
        );
    }
    ArchivedTabFolder { section, nodes }.canonicalized()
}

/// Recreates the captured tree without opening a native view. The shell
/// chooses the destination space and wakes at most one restored tab.
pub fn reopen_closed_folder(
    items: &mut Items,
    archive: &ArchivedTabFolder,
    placement: Placement,
    mut allocate: impl FnMut() -> ItemId,
) -> Option<(ItemId, Option<ItemId>)> {
    if !matches!(placement, Placement::Space { section, .. } if section == archive.section) {
        return None;
    }
    let archive = archive.canonicalized()?;
    if !items.can_insert_count(archive.nodes.len()) {
        return None;
    }
    let mut used = HashSet::new();
    let ids = (0..archive.nodes.len())
        .map(|_| {
            let id = allocate();
            (items.get(id).is_none() && used.insert(id)).then_some(id)
        })
        .collect::<Option<Vec<_>>>()?;
    let root = ids[0];
    let mut first = None;
    for (index, node) in archive.nodes.into_iter().enumerate() {
        let id = ids[index];
        let kind = match node.kind {
            ArchivedFolderKind::Folder {
                name,
                collapsed,
                appearance,
            } => ItemKind::Folder {
                name,
                collapsed,
                appearance,
            },
            ArchivedFolderKind::Tab {
                url,
                title,
                custom_title,
                zoom,
            } => {
                let mut tab = TabState::new();
                tab.url = url.and_then(|url| Url::parse(&url).ok());
                tab.title = title;
                tab.custom_title = custom_title.map(String::into_boxed_str);
                tab.zoom = zoom;
                first.get_or_insert(id);
                ItemKind::Tab(tab)
            }
        };
        if !items.insert(Item {
            id,
            parent: node.parent.map(|parent| ids[usize::from(parent)]),
            placement,
            kind,
        }) {
            // All IDs in this tentative tree are fresh and have no native view.
            let _ = items.remove(root);
            return None;
        }
    }
    Some((root, first))
}

pub fn snapshot(
    profiles: &Profiles,
    spaces: &Spaces,
    items: &Items,
    active_space: Option<SpaceId>,
    active_item: Option<ItemId>,
    splits: Option<&Pane>,
) -> SessionState {
    snapshot_with_recently_closed(
        profiles,
        spaces,
        items,
        active_space,
        active_item,
        splits,
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
pub fn snapshot_with_recently_closed(
    profiles: &Profiles,
    spaces: &Spaces,
    items: &Items,
    active_space: Option<SpaceId>,
    active_item: Option<ItemId>,
    splits: Option<&Pane>,
    recently_closed: &[PersistedClosedTab],
) -> SessionState {
    let mut state = SessionState::default();

    for profile in profiles.iter().filter(|p| p.kind != ProfileKind::Incognito) {
        state.profiles.push(PersistedProfile {
            id: profile.id,
            name: profile.name.clone(),
            kind: profile.kind,
        });
    }
    for space in spaces.iter() {
        if !state.profiles.iter().any(|p| p.id == space.profile) {
            continue;
        }
        state.spaces.push(PersistedSpace {
            id: space.id,
            profile: space.profile,
            name: space.name.clone(),
            look: space.look.clone(),
        });
        for placement in space_placements(space.id) {
            collect(items, placement, &mut state.items);
        }
    }

    let active_space = active_space.filter(|s| state.spaces.iter().any(|x| x.id == *s));
    let persisted = |id: ItemId| state.items.iter().any(|i| i.id == id);
    let in_active_scope = |id: ItemId| {
        active_space.is_some_and(|space| item_in_space_scope(items, spaces, id, space))
    };
    state.active_space = active_space;
    state.active_item = active_item.filter(|id| persisted(*id) && in_active_scope(*id));
    state.splits = splits
        .filter(|tree| {
            active_space.is_some_and(|space| {
                valid_split_tree(tree, items, spaces, space)
                    && tree.tabs().iter().all(|id| persisted(*id))
            })
        })
        .cloned();
    state.recently_closed =
        canonical_recently_closed(recently_closed, |entry| {
            state.profiles.iter().any(|profile| {
                profile.id == entry.profile && profile.kind != ProfileKind::Incognito
            }) && state
                .spaces
                .iter()
                .any(|space| space.id == entry.space && space.profile == entry.profile)
        });
    state
}

/// A space's containers in the order a snapshot lists them.
pub fn space_placements(space: SpaceId) -> [Placement; 3] {
    [
        Placement::Favorites { space },
        Placement::Space {
            space,
            section: crate::item::SpaceSection::Pinned,
        },
        Placement::Space {
            space,
            section: crate::item::SpaceSection::Today,
        },
    ]
}

fn collect(items: &Items, placement: Placement, out: &mut Vec<PersistedItem>) {
    fn walk(items: &Items, id: ItemId, out: &mut Vec<PersistedItem>) {
        let Some(item) = items.get(id) else {
            return;
        };
        let kind = match &item.kind {
            ItemKind::Folder {
                name,
                collapsed,
                appearance,
            } => PersistedKind::Folder {
                name: name.clone(),
                collapsed: *collapsed,
                appearance: *appearance,
            },
            ItemKind::Tab(tab) => match tab.content {
                // The document a source tab shows lives in memory only.
                TabContent::BrowserOwned(BrowserOwnedTab::Source) => return,
                TabContent::BrowserOwned(page) => PersistedKind::BrowserTab { page },
                TabContent::ExtensionOwned => return,
                TabContent::Web => match &tab.url {
                    // A tab without a url (empty New Tab) is not worth persisting.
                    None => return,
                    Some(url) => PersistedKind::Tab {
                        url: url.to_string(),
                        title: tab.title.clone(),
                        zoom: tab.zoom,
                        last_active_ms: tab.last_active_ms,
                        custom_title: tab.custom_title.as_deref().map(str::to_owned),
                    },
                },
            },
        };
        out.push(PersistedItem {
            id: item.id,
            parent: item.parent,
            placement: item.placement,
            kind,
        });
        for child in items.children(id) {
            walk(items, *child, out);
        }
    }
    for id in items.roots(placement) {
        walk(items, *id, out);
    }
}

pub struct Restored {
    pub profiles: Profiles,
    pub spaces: Spaces,
    pub items: Items,
    pub active_space: Option<SpaceId>,
    pub active_item: Option<ItemId>,
    pub splits: Option<Pane>,
    pub recently_closed: Vec<PersistedClosedTab>,
    pub windows: Vec<PersistedWindow>,
}

/// Rebuilds a persistence snapshot through the same validation path used at
/// startup. Store adapters use this before writing so dangling/private rows,
/// dangerous URLs, and oversized legacy display data never land on disk.
pub fn canonicalize(state: SessionState) -> SessionState {
    let restored = restore(state);
    let mut canonical = snapshot_with_recently_closed(
        &restored.profiles,
        &restored.spaces,
        &restored.items,
        restored.active_space,
        restored.active_item,
        restored.splits.as_ref(),
        &restored.recently_closed,
    );
    canonical.windows = restored.windows;
    canonical
}

pub fn restore(state: SessionState) -> Restored {
    let mut profiles = Profiles::default();
    for p in state.profiles.into_iter().take(MAX_SESSION_PROFILES) {
        if p.kind == ProfileKind::Incognito {
            continue;
        }
        profiles.insert(Profile {
            id: p.id,
            name: bounded_name(&p.name, "Profile"),
            kind: p.kind,
        });
    }

    let mut spaces = Spaces::default();
    for s in state.spaces.into_iter().take(MAX_SESSION_SPACES) {
        if profiles.get(s.profile).is_some() {
            spaces.insert(Space {
                id: s.id,
                profile: s.profile,
                name: bounded_name(&s.name, "Space"),
                look: s.look.sanitized(),
            });
        }
    }

    let mut items = Items::default();
    let mut browser_tabs = HashSet::new();
    for i in state.items.into_iter().take(MAX_SESSION_ITEMS) {
        let placement_ok = match i.placement {
            Placement::Favorites { space } | Placement::Space { space, .. } => {
                spaces.get(space).is_some()
            }
        };
        if !placement_ok {
            continue;
        }
        let kind = match i.kind {
            PersistedKind::Folder {
                name,
                collapsed,
                appearance,
            } => ItemKind::Folder {
                name: bounded_name(&name, "Folder"),
                collapsed,
                appearance,
            },
            PersistedKind::Tab {
                url,
                title,
                zoom,
                last_active_ms,
                custom_title,
            } => {
                let Ok(url) = Url::parse(&url) else {
                    continue;
                };
                if !navigation::is_browser_target(&url) {
                    continue;
                }
                let mut tab = TabState::new();
                tab.url = Some(url);
                tab.title = sanitize_page_title(&title);
                tab.custom_title = custom_title
                    .as_deref()
                    .and_then(sanitize_custom_tab_title)
                    .map(String::into_boxed_str);
                tab.zoom = if zoom.is_finite() {
                    zoom.clamp(0.3, 3.0)
                } else {
                    1.0
                };
                tab.last_active_ms =
                    last_active_ms.filter(|ms| (1_000..=MAX_EXACT_MS).contains(ms));
                ItemKind::Tab(tab)
            }
            PersistedKind::BrowserTab { page } => {
                let Placement::Space { space, .. } = i.placement else {
                    continue;
                };
                if page == BrowserOwnedTab::Source
                    || i.parent.is_some()
                    || (page != BrowserOwnedTab::LocalFile && !browser_tabs.insert((space, page)))
                {
                    continue;
                }
                ItemKind::Tab(TabState::browser_owned(page))
            }
        };
        // insert() enforces parent existence and placement consistency; DFS
        // order in the snapshot guarantees parents come first.
        items.insert(Item {
            id: i.id,
            parent: i.parent,
            placement: i.placement,
            kind,
        });
    }

    let active_space = state.active_space.filter(|id| spaces.get(*id).is_some());
    let active_item = state.active_item.filter(|id| {
        active_space.is_some_and(|space| item_in_space_scope(&items, &spaces, *id, space))
    });
    let splits = state.splits.filter(|tree| {
        active_space.is_some_and(|space| valid_split_tree(tree, &items, &spaces, space))
    });
    let recently_closed = canonical_recently_closed(&state.recently_closed, |entry| {
        profiles
            .get(entry.profile)
            .is_some_and(|profile| profile.kind != ProfileKind::Incognito)
            && spaces
                .get(entry.space)
                .is_some_and(|space| space.profile == entry.profile)
    });

    let mut claimed = HashSet::new();
    let windows = state
        .windows
        .into_iter()
        .filter(|window| spaces.get(window.space).is_some())
        .take(MAX_SESSION_WINDOWS - 1)
        .map(|mut window| {
            window.tabs.retain(|&id| {
                items.get(id).is_some_and(|item| {
                    item.parent.is_none()
                        && matches!(
                            item.placement,
                            Placement::Space {
                                section: SpaceSection::Today,
                                ..
                            }
                        )
                }) && claimed.insert(id)
            });
            window.active = window.active.filter(|&id| items.tab(id).is_some());
            window.splits = window
                .splits
                .filter(|tree| valid_split_tree(tree, &items, &spaces, window.space));
            window.frame = window
                .frame
                .filter(|frame| frame.len() <= MAX_WINDOW_FRAME_BYTES);
            window
        })
        .collect();

    Restored {
        profiles,
        spaces,
        items,
        active_space,
        active_item,
        splits,
        recently_closed,
        windows,
    }
}

fn canonical_recently_closed(
    input: &[PersistedClosedTab],
    owns_entry: impl Fn(&PersistedClosedTab) -> bool,
) -> Vec<PersistedClosedTab> {
    let mut seen = HashSet::new();
    let mut folder_bytes = 0usize;
    let mut output = input
        .iter()
        .rev()
        .filter_map(|entry| {
            if !owns_entry(entry) {
                return None;
            }
            if entry.session_id.is_some() != entry.closed_at_ms.is_some()
                || entry
                    .closed_at_ms
                    .is_some_and(|ms| !(1_000..=9_007_199_254_740_991).contains(&ms))
            {
                return None;
            }
            let folder = match &entry.folder {
                Some(archive) => {
                    let checked = archive.canonicalized()?;
                    if folder_bytes.saturating_add(checked.encoded_weight())
                        > MAX_RECENT_FOLDER_BYTES
                    {
                        return None;
                    }
                    Some(checked)
                }
                None => None,
            };
            let (url, title) = if let Some(archive) = &folder {
                (
                    archive.first_url().unwrap_or_default().to_owned(),
                    archive.name()?.to_owned(),
                )
            } else {
                let url = Url::parse(&entry.url)
                    .ok()
                    .filter(navigation::is_browser_target)?;
                (url.to_string(), sanitize_page_title(&entry.title))
            };
            if entry.session_id.is_some_and(|id| !seen.insert(id)) {
                return None;
            }
            if let Some(archive) = &folder {
                folder_bytes = folder_bytes.saturating_add(archive.encoded_weight());
            }
            Some(PersistedClosedTab {
                profile: entry.profile,
                space: entry.space,
                url,
                title,
                custom_title: if folder.is_none() {
                    entry
                        .custom_title
                        .as_deref()
                        .and_then(sanitize_custom_tab_title)
                } else {
                    None
                },
                zoom: if entry.zoom.is_finite() {
                    entry.zoom.clamp(0.3, 3.0)
                } else {
                    1.0
                },
                session_id: entry.session_id,
                closed_at_ms: entry.closed_at_ms,
                folder,
                position: entry
                    .position
                    .filter(|position| (*position as usize) < MAX_SESSION_ITEMS),
            })
        })
        .take(MAX_RECENTLY_CLOSED_TABS)
        .collect::<Vec<_>>();
    output.reverse();
    output
}

fn item_in_space_scope(items: &Items, spaces: &Spaces, id: ItemId, space: SpaceId) -> bool {
    if spaces.get(space).is_none() {
        return false;
    }
    let Some(item) = items.get(id).filter(|item| item.tab().is_some()) else {
        return false;
    };
    match item.placement {
        Placement::Favorites { space: item_space }
        | Placement::Space {
            space: item_space, ..
        } => item_space == space,
    }
}

fn valid_split_tree(tree: &Pane, items: &Items, spaces: &Spaces, space: SpaceId) -> bool {
    fn walk(
        tree: &Pane,
        items: &Items,
        spaces: &Spaces,
        space: SpaceId,
        depth: usize,
        unique: &mut HashSet<ItemId>,
    ) -> bool {
        if depth > MAX_SPLIT_DEPTH || unique.len() >= MAX_SESSION_ITEMS {
            return false;
        }
        match tree {
            Pane::Leaf(id) => {
                item_in_space_scope(items, spaces, *id, space)
                    && items
                        .tab(*id)
                        .is_some_and(|tab| tab.content == TabContent::Web)
                    && unique.insert(*id)
            }
            Pane::Branch { ratio, a, b, .. } => {
                ratio.is_finite()
                    && (0.05..=0.95).contains(ratio)
                    && walk(a, items, spaces, space, depth + 1, unique)
                    && walk(b, items, spaces, space, depth + 1, unique)
            }
        }
    }

    walk(tree, items, spaces, space, 0, &mut HashSet::new())
}

pub(crate) fn bounded_name(value: &str, fallback: &str) -> String {
    let value: String = value
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    *c,
                    '\u{061c}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
        .take(MAX_SESSION_NAME_CHARS)
        .collect();
    if value.is_empty() {
        fallback.into()
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::SpaceSection;

    fn seed() -> (Profiles, Spaces, Items, ProfileId, SpaceId) {
        let profile = ProfileId::from(1);
        let space = SpaceId::from(2);
        let mut profiles = Profiles::default();
        profiles.insert(Profile {
            id: profile,
            name: "Personal".into(),
            kind: ProfileKind::Default,
        });
        let mut spaces = Spaces::default();
        spaces.insert(Space {
            id: space,
            profile,
            name: "Space".into(),
            look: Default::default(),
        });
        (profiles, spaces, Items::default(), profile, space)
    }

    fn today(space: SpaceId) -> Placement {
        Placement::Space {
            space,
            section: SpaceSection::Today,
        }
    }

    fn navigate_and_commit(items: &mut Items, id: ItemId, input: &str) {
        assert!(!items.navigate(id, input).is_empty());
        let url = navigation::classify(input).expect("test URL must be valid");
        items.set_committed_url(id, url);
    }

    #[test]
    fn other_windows_keep_only_what_exists_and_stay_out_of_the_snapshot() {
        let (profile, space, gone) = (ProfileId::from(1), SpaceId::from(2), SpaceId::from(3));
        let tab = ItemId::from(4);
        let window = |space, tabs: &[u128]| PersistedWindow {
            space,
            tabs: tabs.iter().map(|&id| ItemId::from(id)).collect(),
            active: Some(ItemId::from(99)),
            splits: Some(Pane::leaf(ItemId::from(99))),
            frame: Some("x".repeat(MAX_WINDOW_FRAME_BYTES + 1)),
        };
        let state = SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "Personal".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![PersistedSpace {
                id: space,
                profile,
                name: "Today".into(),
                look: Default::default(),
            }],
            items: vec![PersistedItem {
                id: tab,
                parent: None,
                placement: Placement::Space {
                    space,
                    section: SpaceSection::Today,
                },
                kind: PersistedKind::Tab {
                    url: "https://a.example/".into(),
                    title: "A".into(),
                    zoom: 1.0,
                    last_active_ms: None,
                    custom_title: None,
                },
            }],
            windows: vec![
                window(space, &[4, 4, 99]),
                window(space, &[4]),
                window(gone, &[4]),
            ],
            ..Default::default()
        };

        let canonical = canonicalize(state);

        let empty = PersistedWindow {
            space,
            tabs: Vec::new(),
            active: None,
            splits: None,
            frame: None,
        };
        assert_eq!(
            canonical.windows,
            [
                PersistedWindow {
                    tabs: vec![tab],
                    ..empty.clone()
                },
                empty
            ]
        );
        assert_eq!(canonicalize(canonical.clone()), canonical);
        assert!(!serde_json::to_string(&canonical)
            .unwrap()
            .contains("windows"));
    }

    #[test]
    fn snapshot_restore_roundtrips_ids_order_and_splits() {
        let (profiles, spaces, mut items, _profile, space) = seed();
        let (a, b) = (ItemId::from(10), ItemId::from(11));
        items.insert_tab(a, today(space));
        items.insert_tab(b, today(space));
        navigate_and_commit(&mut items, a, "example.com");
        navigate_and_commit(&mut items, b, "github.com");
        let mut tree = Pane::leaf(a);
        tree.split(a, b, crate::split::Axis::Row, false);

        let state = snapshot(
            &profiles,
            &spaces,
            &items,
            Some(space),
            Some(b),
            Some(&tree),
        );
        let restored = restore(state);

        assert_eq!(restored.items.roots(today(space)), &[a, b]);
        assert_eq!(restored.active_item, Some(b));
        assert_eq!(restored.active_space, Some(space));
        assert_eq!(restored.splits, Some(tree));
        assert!(!restored.items.tab(a).unwrap().has_view());
    }

    #[test]
    fn folder_appearance_survives_reload_and_close_undo() {
        let (profiles, spaces, mut items, _profile, space) = seed();
        let folder = ItemId::from(20);
        let tab = ItemId::from(21);
        assert!(items.insert_tab(tab, today(space)));
        navigate_and_commit(&mut items, tab, "https://example.test/");
        assert!(items.group_tabs(folder, "Design", &[tab]));
        assert_eq!(items.folder_appearance(folder), Some(Default::default()));
        assert!(items.set_folder_color(folder, Some(crate::item::FolderColor::Blue)));
        assert!(items.set_folder_title_visible(folder, true));
        let appearance = items.folder_appearance(folder).unwrap();
        let snapshot = snapshot(&profiles, &spaces, &items, Some(space), Some(tab), None);
        let restored =
            restore(serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap());
        assert_eq!(restored.items.folder_appearance(folder), Some(appearance));
        let mut malformed = serde_json::to_value(snapshot).unwrap();
        malformed["items"][0]["kind"]["Folder"]["appearance"]["color"] = serde_json::json!("<bad>");
        let repaired = restore(serde_json::from_value(malformed).unwrap());
        assert_eq!(
            repaired.items.folder_appearance(folder).unwrap().color,
            None
        );
        assert_eq!(repaired.items.children(folder), &[tab]);

        let archived = capture_closed_folder(&restored.items, folder).unwrap();
        let mut opened = Items::default();
        let mut ids = (40..).map(ItemId::from);
        let (new_folder, _) =
            reopen_closed_folder(&mut opened, &archived, today(space), || ids.next().unwrap())
                .unwrap();
        assert_eq!(opened.folder_appearance(new_folder), Some(appearance));
    }
    #[test]
    fn folders_from_legacy_sessions_stay_open_until_the_person_collapses_them() {
        let (profiles, spaces, mut items, _profile, space) = seed();
        let folder = ItemId::from(20);
        let tab = ItemId::from(21);
        assert!(items.insert_tab(tab, today(space)));
        navigate_and_commit(&mut items, tab, "https://example.test/");
        assert!(items.group_tabs(folder, "Work", &[tab]));
        let original = snapshot(&profiles, &spaces, &items, Some(space), Some(tab), None);

        let mut legacy = serde_json::to_value(original).unwrap();
        legacy["items"][0]["kind"] = serde_json::json!({ "Folder": { "name": "Work" } });
        let mut restored = restore(serde_json::from_value(legacy).unwrap());
        assert_eq!(restored.items.children(folder), &[tab]);
        assert_eq!(restored.active_item, Some(tab));
        assert!(matches!(
            &restored.items.get(folder).unwrap().kind,
            ItemKind::Folder { name, collapsed: false, .. } if name == "Work"
        ));

        assert!(restored.items.rename_folder(folder, "  Archive  "));
        assert!(restored.items.set_folder_collapsed(folder, true));
        let resaved = snapshot(
            &restored.profiles,
            &restored.spaces,
            &restored.items,
            Some(space),
            Some(tab),
            None,
        );
        let again =
            restore(serde_json::from_str(&serde_json::to_string(&resaved).unwrap()).unwrap());
        assert!(matches!(
            &again.items.get(folder).unwrap().kind,
            ItemKind::Folder { name, collapsed: true, .. } if name == "Archive"
        ));
        assert_eq!(again.items.children(folder), &[tab]);
        assert_eq!(
            again.items.tab(tab).unwrap().url.as_ref().unwrap().as_str(),
            "https://example.test/"
        );
        assert!(!again.items.tab(tab).unwrap().has_view());
    }

    #[test]
    fn archived_folder_keeps_nested_structure_and_reopens_tabs_with_fresh_ids() {
        let (_, _, mut items, _, space) = seed();
        let placement = today(space);
        let folder = ItemId::from(30);
        let nested = ItemId::from(31);
        let first = ItemId::from(32);
        let second = ItemId::from(33);
        assert!(items.insert(Item {
            id: folder,
            parent: None,
            placement,
            kind: ItemKind::Folder {
                name: "Study".into(),
                collapsed: true,
                appearance: FolderAppearance::default(),
            },
        }));
        assert!(items.insert_tab(first, placement));
        navigate_and_commit(&mut items, first, "https://one.example/");
        assert!(items.move_tab_to_folder(first, folder));
        assert!(items.insert(Item {
            id: nested,
            parent: Some(folder),
            placement,
            kind: ItemKind::Folder {
                name: "Nested".into(),
                collapsed: false,
                appearance: FolderAppearance::default(),
            },
        }));
        assert!(items.insert_tab(second, placement));
        assert!(items.move_tab_to_folder(second, nested));

        let archive = capture_closed_folder(&items, folder).unwrap();
        let archive = serde_json::from_str(&serde_json::to_string(&archive).unwrap()).unwrap();
        items.remove(folder);
        let mut ids = (40..).map(ItemId::from);
        let (root, first_new) =
            reopen_closed_folder(&mut items, &archive, placement, || ids.next().unwrap()).unwrap();

        assert_eq!(root, ItemId::from(40));
        assert_eq!(first_new, Some(ItemId::from(41)));
        assert_eq!(items.children(root), &[ItemId::from(41), ItemId::from(42)]);
        assert_eq!(items.children(ItemId::from(42)), &[ItemId::from(43)]);
        assert!(
            matches!(&items.get(root).unwrap().kind, ItemKind::Folder { name, collapsed: true, .. } if name == "Study")
        );
        let first = items.tab(ItemId::from(41)).unwrap();
        assert_eq!(first.url.as_ref().unwrap().as_str(), "https://one.example/");
        assert!(!first.has_view());
        let blank = items.tab(ItemId::from(43)).unwrap();
        assert!(blank.url.is_none());
        assert!(!blank.has_view());
    }

    #[test]
    fn closing_a_blank_folder_makes_one_persistable_recent_entry() {
        let (profiles, spaces, mut items, profile, space) = seed();
        let folder = ItemId::from(30);
        let blank = ItemId::from(31);
        assert!(items.insert_tab(blank, today(space)));
        assert!(items.group_tabs(folder, "Study", &[blank]));
        let record = PersistedClosedTab {
            profile,
            space,
            url: String::new(),
            title: "Study".into(),
            zoom: 1.0,
            session_id: Some(ClosedSessionId::from(123)),
            closed_at_ms: Some(10_000),
            position: None,
            folder: capture_closed_folder(&items, folder),
            custom_title: None,
        };
        items.remove(folder);

        let snapshot = snapshot_with_recently_closed(
            &profiles,
            &spaces,
            &items,
            Some(space),
            None,
            None,
            &[record],
        );
        let restored =
            restore(serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap());
        assert_eq!(restored.recently_closed.len(), 1);
        let entry = &restored.recently_closed[0];
        assert_eq!(entry.title, "Study");
        assert_eq!(entry.folder.as_ref().unwrap().nodes.len(), 2);
    }

    #[test]
    fn each_space_snapshots_and_restores_its_own_essentials_before_its_tabs() {
        let (profiles, mut spaces, mut items, profile, first) = seed();
        let second = SpaceId::from(3);
        spaces.insert(Space {
            id: second,
            profile,
            name: "Second".into(),
            look: Default::default(),
        });
        let (kept_first, open_first, kept_second) =
            (ItemId::from(10), ItemId::from(11), ItemId::from(12));
        for (id, placement, url) in [
            (open_first, today(first), "open.example"),
            (
                kept_second,
                Placement::Favorites { space: second },
                "board.example",
            ),
            (
                kept_first,
                Placement::Favorites { space: first },
                "mail.example",
            ),
        ] {
            assert!(items.insert_tab(id, placement));
            navigate_and_commit(&mut items, id, url);
        }

        let state = snapshot(
            &profiles,
            &spaces,
            &items,
            Some(first),
            Some(kept_first),
            None,
        );
        assert_eq!(
            state.items.iter().map(|item| item.id).collect::<Vec<_>>(),
            [kept_first, open_first, kept_second],
            "a space lists its Essentials before its tabs"
        );
        assert_eq!(state.active_item, Some(kept_first));

        let restored = restore(state.clone());
        assert_eq!(
            restored.items.roots(Placement::Favorites { space: first }),
            &[kept_first]
        );
        assert_eq!(
            restored.items.roots(Placement::Favorites { space: second }),
            &[kept_second]
        );
        assert_eq!(restored.active_item, Some(kept_first));
        assert_eq!(canonicalize(state.clone()), state);
    }

    #[test]
    fn essentials_of_a_space_that_is_gone_are_dropped_on_restore() {
        let (profiles, spaces, items, _profile, space) = seed();
        let mut state = snapshot(&profiles, &spaces, &items, Some(space), None, None);
        state.items.push(PersistedItem {
            id: ItemId::from(40),
            parent: None,
            placement: Placement::Favorites {
                space: SpaceId::from(99),
            },
            kind: PersistedKind::Tab {
                url: "https://mail.example/".into(),
                title: "Mail".into(),
                zoom: 1.0,
                last_active_ms: None,
                custom_title: None,
            },
        });

        assert!(restore(state).items.get(ItemId::from(40)).is_none());
    }

    #[test]
    fn recently_closed_tabs_are_bounded_sanitized_and_profile_scoped() {
        let (profiles, spaces, items, profile, space) = seed();
        let mut recent = (0..(MAX_RECENTLY_CLOSED_TABS + 3))
            .map(|index| PersistedClosedTab {
                profile,
                space,
                url: format!("https://example.com/{index}"),
                title: format!("Title {index}\u{202e}"),
                zoom: 2.0,
                session_id: None,
                closed_at_ms: None,
                folder: None,
                custom_title: None,
                position: None,
            })
            .collect::<Vec<_>>();
        recent.push(PersistedClosedTab {
            profile: ProfileId::from(999),
            space,
            url: "https://foreign.example/".into(),
            title: "Foreign".into(),
            zoom: 1.0,
            session_id: None,
            closed_at_ms: None,
            folder: None,
            custom_title: None,
            position: None,
        });
        recent.push(PersistedClosedTab {
            profile,
            space,
            url: "file:///private.txt".into(),
            title: "Local".into(),
            zoom: 1.0,
            session_id: None,
            closed_at_ms: None,
            folder: None,
            custom_title: None,
            position: None,
        });

        let state = snapshot_with_recently_closed(
            &profiles,
            &spaces,
            &items,
            Some(space),
            None,
            None,
            &recent,
        );
        assert_eq!(state.recently_closed.len(), MAX_RECENTLY_CLOSED_TABS);
        assert_eq!(state.recently_closed[0].url, "https://example.com/3");
        assert!(state
            .recently_closed
            .iter()
            .all(|entry| !entry.title.contains('\u{202e}')));
        assert_eq!(
            restore(state.clone()).recently_closed,
            state.recently_closed
        );
        assert_eq!(canonicalize(state.clone()), state);
    }

    #[test]
    fn a_closed_tabs_place_lasts_the_run_and_never_reaches_the_snapshot() {
        let (profiles, spaces, items, profile, space) = seed();
        let record = |position| PersistedClosedTab {
            profile,
            space,
            url: "https://example.test/place".into(),
            title: "Place".into(),
            zoom: 1.0,
            session_id: Some(ClosedSessionId::from(11)),
            closed_at_ms: Some(1_700_000_000_000),
            folder: None,
            custom_title: None,
            position,
        };
        let state = snapshot_with_recently_closed(
            &profiles,
            &spaces,
            &items,
            Some(space),
            None,
            None,
            &[record(Some(3))],
        );
        assert_eq!(state.recently_closed[0].position, Some(3));
        let written = serde_json::to_string(&state).unwrap();
        assert!(!written.contains("position"));
        let read: SessionState = serde_json::from_str(&written).unwrap();
        assert_eq!(read.recently_closed, vec![record(None)]);

        let wild = snapshot_with_recently_closed(
            &profiles,
            &spaces,
            &items,
            Some(space),
            None,
            None,
            &[record(Some(u32::MAX))],
        );
        assert_eq!(wild.recently_closed[0].position, None);
    }

    #[test]
    fn closed_session_metadata_is_paired_unique_and_legacy_records_remain_reopenable() {
        let (profiles, spaces, items, profile, space) = seed();
        let record = |suffix: &str, session_id, closed_at_ms| PersistedClosedTab {
            profile,
            space,
            url: format!("https://example.test/{suffix}"),
            title: suffix.into(),
            zoom: 1.0,
            session_id,
            closed_at_ms,
            folder: None,
            custom_title: None,
            position: None,
        };
        let same_id = ClosedSessionId::from(7);
        let state = snapshot_with_recently_closed(
            &profiles,
            &spaces,
            &items,
            Some(space),
            None,
            None,
            &[
                record("legacy", None, None),
                record("older", Some(same_id), Some(1_700_000_000_000)),
                record("newer", Some(same_id), Some(1_700_000_001_000)),
                record("partial", Some(ClosedSessionId::from(8)), None),
            ],
        );
        assert_eq!(state.recently_closed.len(), 2);
        assert_eq!(state.recently_closed[0].title, "legacy");
        assert_eq!(state.recently_closed[0].session_id, None);
        assert_eq!(state.recently_closed[1].title, "newer");
        assert_eq!(state.recently_closed[1].session_id, Some(same_id));
    }

    #[test]
    fn snapshot_skips_incognito_and_urlless_tabs() {
        let (mut profiles, mut spaces, mut items, _profile, space) = seed();
        let incognito = ProfileId::from(9);
        let incognito_space = SpaceId::from(19);
        profiles.insert(Profile {
            id: incognito,
            name: "Incognito".into(),
            kind: ProfileKind::Incognito,
        });
        spaces.insert(Space {
            id: incognito_space,
            profile: incognito,
            name: "Private".into(),
            look: Default::default(),
        });
        let fav = ItemId::from(20);
        items.insert_tab(
            fav,
            Placement::Favorites {
                space: incognito_space,
            },
        );
        navigate_and_commit(&mut items, fav, "example.com");
        let empty = ItemId::from(21);
        items.insert_tab(empty, today(space));

        let state = snapshot(&profiles, &spaces, &items, None, Some(empty), None);
        assert!(state.items.is_empty());
        assert!(state
            .profiles
            .iter()
            .all(|p| p.kind != ProfileKind::Incognito));
        assert_eq!(state.active_item, None);
    }

    #[test]
    fn browser_owned_tabs_restore_without_urls_and_extension_tabs_do_not_persist() {
        let (profiles, spaces, mut items, _profile, space) = seed();
        let extensions_tab = ItemId::from(31);
        let extension = ItemId::from(32);
        assert!(items.insert_browser_tab(
            extensions_tab,
            today(space),
            BrowserOwnedTab::Extensions,
        ));
        assert!(!items.insert_browser_tab(
            ItemId::from(34),
            today(space),
            BrowserOwnedTab::Settings
        ));
        assert!(items.insert_extension_tab(extension, today(space)));
        let mut state = snapshot(
            &profiles,
            &spaces,
            &items,
            Some(space),
            Some(extensions_tab),
            None,
        );
        assert!(state.items.iter().any(|item| {
            item.id == extensions_tab
                && matches!(
                    item.kind,
                    PersistedKind::BrowserTab {
                        page: BrowserOwnedTab::Extensions
                    }
                )
        }));
        assert!(!state.items.iter().any(|item| item.id == extension));
        let duplicate = ItemId::from(33);
        state.items.push(PersistedItem {
            id: duplicate,
            parent: None,
            placement: today(space),
            kind: PersistedKind::BrowserTab {
                page: BrowserOwnedTab::Extensions,
            },
        });
        let mut restored = restore(state);
        assert_eq!(restored.active_item, Some(extensions_tab));
        assert_eq!(
            restored.items.tab(extensions_tab).map(|tab| tab.content),
            Some(TabContent::BrowserOwned(BrowserOwnedTab::Extensions)),
        );
        assert!(restored.items.tab(duplicate).is_none());
        assert!(restored.items.ensure_view(extensions_tab).is_empty());
        assert!(restored
            .items
            .navigate(extensions_tab, "https://example.test/")
            .is_empty());
    }

    #[test]
    fn a_source_tab_is_never_saved_and_a_saved_one_is_not_restored() {
        let (profiles, spaces, mut items, _profile, space) = seed();
        let source = ItemId::from(41);
        assert!(items.insert_source_tab(source, today(space), "view-source:example.com"));
        assert!(!items.insert_browser_tab(ItemId::from(42), today(space), BrowserOwnedTab::Source));
        assert_eq!(
            items.tab(source).map(|tab| tab.title.as_str()),
            Some("view-source:example.com")
        );

        let mut state = snapshot(&profiles, &spaces, &items, Some(space), Some(source), None);
        assert!(state.items.iter().all(|item| item.id != source));
        state.items.push(PersistedItem {
            id: source,
            parent: None,
            placement: today(space),
            kind: PersistedKind::BrowserTab {
                page: BrowserOwnedTab::Source,
            },
        });
        assert!(restore(state).items.tab(source).is_none());
    }

    #[test]
    fn qa_settings_tab_remains_canonical_until_shell_migrates_it() {
        let (profiles, spaces, items, _profile, space) = seed();
        let mut state = snapshot(&profiles, &spaces, &items, Some(space), None, None);
        let qa_settings = ItemId::from(35);
        state.items.push(PersistedItem {
            id: qa_settings,
            parent: None,
            placement: today(space),
            kind: PersistedKind::BrowserTab {
                page: BrowserOwnedTab::Settings,
            },
        });
        state.active_item = Some(qa_settings);
        let restored = restore(state.clone());
        assert_eq!(restored.active_item, Some(qa_settings));
        assert_eq!(
            restored.items.tab(qa_settings).map(|tab| tab.content),
            Some(TabContent::BrowserOwned(BrowserOwnedTab::Settings)),
        );
        assert_eq!(canonicalize(state.clone()), state);
    }

    #[test]
    fn a_tabs_last_active_time_survives_restore_and_legacy_rows_have_none() {
        let profile = ProfileId::from(1);
        let space = SpaceId::from(2);
        let tab = |id: u128, last_active_ms: Option<u64>| PersistedItem {
            id: ItemId::from(id),
            parent: None,
            placement: today(space),
            kind: PersistedKind::Tab {
                url: format!("https://example.com/{id}"),
                title: "E".into(),
                zoom: 1.0,
                last_active_ms,
                custom_title: None,
            },
        };
        let state = SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "P".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![PersistedSpace {
                id: space,
                profile,
                name: "S".into(),
                look: Default::default(),
            }],
            items: vec![tab(10, Some(1_700_000_000_000)), tab(11, None)],
            ..SessionState::default()
        };
        let restored = restore(state.clone());
        assert_eq!(
            restored.items.tab(ItemId::from(10)).unwrap().last_active_ms,
            Some(1_700_000_000_000)
        );
        assert_eq!(canonicalize(state.clone()), state);
        let json = serde_json::to_string(&state.items[1]).unwrap();
        assert!(!json.contains("last_active_ms"));
        let legacy: PersistedItem = serde_json::from_str(&json).unwrap();
        assert_eq!(legacy, state.items[1]);

        let mut hostile = state;
        hostile.items = vec![tab(12, Some(MAX_EXACT_MS + 1)), tab(13, Some(0))];
        let restored = restore(hostile);
        for id in [12, 13] {
            assert_eq!(
                restored.items.tab(ItemId::from(id)).unwrap().last_active_ms,
                None
            );
        }
    }

    #[test]
    fn custom_tab_title_is_distinct_from_the_page_and_survives_both_restores() {
        let (profiles, spaces, mut items, _profile, space) = seed();
        let id = ItemId::from(20);
        let blank = ItemId::from(21);
        let placement = today(space);
        assert!(items.insert_tab(id, placement));
        assert!(items.insert_tab(blank, placement));
        assert!(!items.set_custom_tab_title(blank, Some("cannot persist yet")));
        navigate_and_commit(&mut items, id, "https://example.test/");
        assert!(items.set_title(id, "Page One".into()));
        let mut old = snapshot(&profiles, &spaces, &items, Some(space), Some(id), None);
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("custom_title"));
        old = serde_json::from_str(&json).unwrap();
        assert_eq!(restore(old).items.tab(id).unwrap().custom_title, None);
        assert!(!items.set_custom_tab_title(id, Some("   ")));
        assert!(items.set_custom_tab_title(id, Some("  My\u{202e} name  ")));
        assert!(items.set_title(id, "Page Two".into()));
        let folder = ItemId::from(30);
        assert!(items.group_tabs(folder, "Example", &[id]));
        let snapshot = snapshot(&profiles, &spaces, &items, Some(space), Some(id), None);
        let mut restored =
            restore(serde_json::from_slice(&serde_json::to_vec(&snapshot).unwrap()).unwrap());
        let tab = restored.items.tab(id).unwrap();
        assert_eq!(tab.title, "Page Two");
        assert_eq!(tab.custom_title.as_deref(), Some("My name"));
        let archive = capture_closed_folder(&restored.items, folder).unwrap();
        let mut next = 60u128;
        let (_, new_id) = reopen_closed_folder(&mut restored.items, &archive, placement, || {
            next += 1;
            ItemId::from(next)
        })
        .unwrap();
        let new_id = new_id.unwrap();
        assert_eq!(
            restored.items.tab(new_id).unwrap().custom_title.as_deref(),
            Some("My name")
        );
        assert!(restored.items.set_custom_tab_title(new_id, None));
        assert_eq!(restored.items.tab(new_id).unwrap().title, "Page Two");
        assert_eq!(restored.items.tab(new_id).unwrap().custom_title, None);
    }

    #[test]
    fn restore_drops_dangling_references() {
        let state = SessionState {
            windows: Vec::new(),
            profiles: vec![],
            spaces: vec![PersistedSpace {
                id: SpaceId::from(2),
                profile: ProfileId::from(1),
                name: "Orphan".into(),
                look: Default::default(),
            }],
            items: vec![PersistedItem {
                id: ItemId::from(10),
                parent: None,
                placement: today(SpaceId::from(2)),
                kind: PersistedKind::Tab {
                    url: "https://example.com/".into(),
                    title: "E".into(),
                    zoom: 1.0,
                    last_active_ms: None,
                    custom_title: None,
                },
            }],
            active_space: Some(SpaceId::from(2)),
            active_item: Some(ItemId::from(10)),
            splits: Some(Pane::leaf(ItemId::from(10))),
            recently_closed: Vec::new(),
        };
        let restored = restore(state);
        assert!(restored.spaces.is_empty());
        assert!(restored.items.get(ItemId::from(10)).is_none());
        assert_eq!(restored.active_item, None);
        assert_eq!(restored.splits, None);
    }

    #[test]
    fn canonicalize_filters_private_dangerous_and_hostile_display_data() {
        let profile = ProfileId::from(1);
        let private = ProfileId::from(2);
        let space = SpaceId::from(3);
        let private_space = SpaceId::from(4);
        let kept = ItemId::from(10);
        let dangerous = ItemId::from(11);
        let private_tab = ItemId::from(12);
        let state = SessionState {
            windows: Vec::new(),
            profiles: vec![
                PersistedProfile {
                    id: profile,
                    name: format!("\u{202e}Personal\0{}", "x".repeat(300)),
                    kind: ProfileKind::Default,
                },
                PersistedProfile {
                    id: private,
                    name: "Private".into(),
                    kind: ProfileKind::Incognito,
                },
            ],
            spaces: vec![
                PersistedSpace {
                    id: space,
                    profile,
                    name: "\u{2066}Work\n".into(),
                    look: Default::default(),
                },
                PersistedSpace {
                    id: private_space,
                    profile: private,
                    name: "Secret".into(),
                    look: Default::default(),
                },
            ],
            items: vec![
                PersistedItem {
                    id: kept,
                    parent: None,
                    placement: today(space),
                    kind: PersistedKind::Tab {
                        url: "https://example.com/".into(),
                        title: format!("\u{202e}Example\0{}", "y".repeat(600)),
                        zoom: f64::INFINITY,
                        last_active_ms: None,
                        custom_title: None,
                    },
                },
                PersistedItem {
                    id: dangerous,
                    parent: None,
                    placement: today(space),
                    kind: PersistedKind::Tab {
                        url: "file:///etc/passwd".into(),
                        title: "Local file".into(),
                        zoom: 1.0,
                        last_active_ms: None,
                        custom_title: None,
                    },
                },
                PersistedItem {
                    id: private_tab,
                    parent: None,
                    placement: today(private_space),
                    kind: PersistedKind::Tab {
                        url: "https://private.example/".into(),
                        title: "Private".into(),
                        zoom: 1.0,
                        last_active_ms: None,
                        custom_title: None,
                    },
                },
            ],
            active_space: Some(private_space),
            active_item: Some(dangerous),
            splits: Some(Pane::Branch {
                axis: crate::split::Axis::Row,
                ratio: 0.5,
                a: Box::new(Pane::Leaf(kept)),
                b: Box::new(Pane::Leaf(kept)),
            }),
            recently_closed: Vec::new(),
        };

        let clean = canonicalize(state);
        assert_eq!(clean.profiles.len(), 1);
        assert_eq!(clean.spaces.len(), 1);
        assert_eq!(clean.items.len(), 1);
        assert_eq!(
            clean.profiles[0].name.chars().count(),
            MAX_SESSION_NAME_CHARS
        );
        assert!(clean.profiles[0]
            .name
            .chars()
            .all(|c| !c.is_control() && c != '\u{202e}'));
        assert_eq!(clean.spaces[0].name, "Work");
        let PersistedKind::Tab { title, zoom, .. } = &clean.items[0].kind else {
            panic!("kept item changed kind")
        };
        assert_eq!(title.chars().count(), crate::item::MAX_PAGE_TITLE_CHARS);
        assert!(title.chars().all(|c| !c.is_control() && c != '\u{202e}'));
        assert_eq!(*zoom, 1.0);
        assert_eq!(clean.active_space, None);
        assert_eq!(clean.active_item, None);
        assert_eq!(
            clean.splits, None,
            "duplicate split leaves must be rejected"
        );
    }

    #[test]
    fn focus_and_splits_cannot_cross_the_active_space_or_profile() {
        let (mut profiles, mut spaces, mut items, profile, active_space) = seed();
        let sibling_space = SpaceId::from(3);
        spaces.insert(Space {
            id: sibling_space,
            profile,
            name: "Sibling".into(),
            look: Default::default(),
        });
        let foreign_profile = ProfileId::from(4);
        let foreign_space = SpaceId::from(5);
        profiles.insert(Profile {
            id: foreign_profile,
            name: "Foreign".into(),
            kind: ProfileKind::Named,
        });
        spaces.insert(Space {
            id: foreign_space,
            profile: foreign_profile,
            name: "Foreign".into(),
            look: Default::default(),
        });

        let local = ItemId::from(10);
        let sibling = ItemId::from(11);
        let foreign = ItemId::from(12);
        let favorite = ItemId::from(13);
        let foreign_favorite = ItemId::from(14);
        let sibling_favorite = ItemId::from(15);
        for (id, placement, url) in [
            (local, today(active_space), "local.example"),
            (sibling, today(sibling_space), "sibling.example"),
            (foreign, today(foreign_space), "foreign.example"),
            (
                favorite,
                Placement::Favorites {
                    space: active_space,
                },
                "favorite.example",
            ),
            (
                sibling_favorite,
                Placement::Favorites {
                    space: sibling_space,
                },
                "sibling-favorite.example",
            ),
            (
                foreign_favorite,
                Placement::Favorites {
                    space: foreign_space,
                },
                "foreign-favorite.example",
            ),
        ] {
            assert!(items.insert_tab(id, placement));
            navigate_and_commit(&mut items, id, url);
        }

        // A space's own Essentials are in its scope, a sibling space's are not.
        let favorite_state = snapshot(
            &profiles,
            &spaces,
            &items,
            Some(active_space),
            Some(favorite),
            Some(&Pane::Leaf(favorite)),
        );
        assert_eq!(favorite_state.active_item, Some(favorite));
        assert_eq!(favorite_state.splits, Some(Pane::Leaf(favorite)));

        for attacker in [sibling, foreign, sibling_favorite, foreign_favorite] {
            let state = snapshot(
                &profiles,
                &spaces,
                &items,
                Some(active_space),
                Some(attacker),
                Some(&Pane::Branch {
                    axis: crate::split::Axis::Row,
                    ratio: 0.5,
                    a: Box::new(Pane::Leaf(local)),
                    b: Box::new(Pane::Leaf(attacker)),
                }),
            );
            assert_eq!(state.active_item, None);
            assert_eq!(state.splits, None);

            // Restore must independently reject equivalent forged store
            // references; it cannot rely on snapshots being the producer.
            let mut forged = snapshot(
                &profiles,
                &spaces,
                &items,
                Some(active_space),
                Some(local),
                None,
            );
            forged.active_item = Some(attacker);
            forged.splits = Some(Pane::Branch {
                axis: crate::split::Axis::Row,
                ratio: 0.5,
                a: Box::new(Pane::Leaf(local)),
                b: Box::new(Pane::Leaf(attacker)),
            });
            let restored = restore(forged);
            assert_eq!(restored.active_space, Some(active_space));
            assert_eq!(restored.active_item, None);
            assert_eq!(restored.splits, None);
        }
    }

    #[test]
    fn restore_rejects_out_of_range_split_geometry() {
        let (profiles, spaces, mut items, _profile, space) = seed();
        let (a, b) = (ItemId::from(10), ItemId::from(11));
        items.insert_tab(a, today(space));
        items.insert_tab(b, today(space));
        navigate_and_commit(&mut items, a, "example.com");
        navigate_and_commit(&mut items, b, "example.org");
        let mut state = snapshot(&profiles, &spaces, &items, Some(space), Some(a), None);
        state.splits = Some(Pane::Branch {
            axis: crate::split::Axis::Col,
            ratio: -10.0,
            a: Box::new(Pane::Leaf(a)),
            b: Box::new(Pane::Leaf(b)),
        });

        assert_eq!(restore(state).splits, None);
    }

    #[test]
    fn spaces_keep_order_and_look_and_a_damaged_look_is_sanitized() {
        use crate::spaces::{SpaceIcon, SpaceTheme};
        let (profiles, mut spaces, items, profile, space) = seed();
        let look = SpaceLook {
            icon: Some(SpaceIcon::Symbol(4)),
            color: 6,
            theme: Some(SpaceTheme::Preset("dracula".into())),
        };
        assert!(spaces.create(SpaceId::from(3), profile, "Night", look.clone()));
        assert!(spaces.reorder(SpaceId::from(3), Some(space)));
        let mut state = snapshot(
            &profiles,
            &spaces,
            &items,
            Some(SpaceId::from(3)),
            None,
            None,
        );
        assert_eq!(canonicalize(state.clone()), state);
        let restored = restore(state.clone());
        let order: Vec<_> = restored
            .spaces
            .iter()
            .map(|s| (s.id, s.look.clone()))
            .collect();
        assert_eq!(
            order,
            vec![(SpaceId::from(3), look), (space, SpaceLook::default())]
        );
        assert_eq!(restored.active_space, Some(SpaceId::from(3)));

        state.spaces[0].look.color = 200;
        state.spaces[0].look.theme = Some(SpaceTheme::Custom("{}".into()));
        let restored = restore(state);
        let look = &restored.spaces.get(SpaceId::from(3)).unwrap().look;
        assert_eq!((look.color, &look.theme), (0, &None));
        assert_eq!(look.icon, Some(SpaceIcon::Symbol(4)));
    }
}
