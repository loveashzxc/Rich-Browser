//! The menus of the browser's own interface, drawn by the interface.
//!
//! Every menu is still built as a native one: what it holds, its labels,
//! checks and availability have that one source. Chrome gets a request number
//! and typed rows read from it, and gives back the number and a row. The ids
//! stay here. A row is taken once, if it was offered and can be chosen, and
//! goes to the handler a native menu's choice goes to. While chrome cannot
//! draw menus the native one opens.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use tauri::menu::{Menu, MenuItemKind};
use tauri::{AppHandle, LogicalPosition, Manager, WebviewWindow};
use zephium_core::ids::ItemId;
use zephium_ipc::{
    ChromeMenuEventView, ChromeMenuGlyphView as Glyph, ChromeMenuItemView, ChromeMenuKindView,
    ChromeMenuView, ItemsState,
};

/// More than any menu of ours holds; a longer one opens natively.
const MAX_ROWS: usize = 192;
const MAX_DEPTH: usize = 3;

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Whether chrome has a menu over the page, one of its own making included.
static RAISED: AtomicBool = AtomicBool::new(false);

/// Whether the address field has a search going, whose list hangs over the
/// page and goes when the page is scrolled, as a menu does.
static LISTED: AtomicBool = AtomicBool::new(false);

/// The end of whatever menu is on screen; no menu of native's has this number.
const ANY: u32 = 0;

/// The tab a menu was opened for, whose armed target goes when the menu does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Owner {
    #[default]
    None,
    Tab(ItemId),
    History(ItemId),
}

impl Owner {
    fn tab(self) -> Option<ItemId> {
        match self {
            Self::None => None,
            Self::Tab(id) | Self::History(id) => Some(id),
        }
    }
}

/// What a native menu cannot say about its rows, by their ids.
#[derive(Default)]
pub(crate) struct Details {
    pub(crate) owner: Owner,
    /// An extension's own icon: 32×32 RGBA, base64.
    pub(crate) icons: HashMap<String, String>,
    /// The site a history entry leads to.
    pub(crate) sites: HashMap<String, String>,
    /// A newly created folder has editable chrome controls instead of the native fallback rows.
    pub(crate) folder_editor: Option<ItemId>,
}

struct Open<M> {
    request: u32,
    owner: Owner,
    /// By row number; None for a row that cannot be chosen.
    choices: Vec<Option<String>>,
    /// Shown instead if chrome turns out unable to draw this one.
    native: M,
}

/// The one menu of the window, and whether chrome can draw it.
struct Slot<M> {
    ready: bool,
    last: u32,
    profile: Option<String>,
    open: Option<Open<M>>,
}

impl<M> Default for Slot<M> {
    fn default() -> Self {
        Self {
            ready: false,
            last: 0,
            profile: None,
            open: None,
        }
    }
}

impl<M> Slot<M> {
    /// Replaces whatever is open. None while chrome cannot draw a menu.
    fn open(&mut self, owner: Owner, choices: Vec<Option<String>>, native: M) -> Option<u32> {
        self.open = None;
        if !self.ready || !choices.iter().any(Option::is_some) {
            return None;
        }
        self.last = self.last.checked_add(1)?;
        self.open = Some(Open {
            request: self.last,
            owner,
            choices,
            native,
        });
        Some(self.last)
    }

    /// Ends `request`; another number leaves the open menu alone.
    fn take(&mut self, request: u32) -> Option<Open<M>> {
        self.open.take_if(|open| open.request == request)
    }

    /// Ends `request` with the id of `row`, if that row can be chosen.
    fn choose(&mut self, request: u32, row: u32) -> Option<Result<String, Open<M>>> {
        let mut open = self.take(request)?;
        Some(
            match open.choices.get_mut(row as usize).and_then(Option::take) {
                Some(id) => Ok(id),
                None => Err(open),
            },
        )
    }

    /// The open menu, if the tab it was opened for is gone or another
    /// profile is in front.
    fn follow(&mut self, profile: Option<&str>, lives: impl Fn(ItemId) -> bool) -> Option<Open<M>> {
        let moved = self.profile.as_deref() != profile;
        if moved {
            self.profile = profile.map(str::to_owned);
        }
        self.open
            .take_if(|open| moved || open.owner.tab().is_some_and(|id| !lives(id)))
    }
}

type Native = (Menu<tauri::Wry>, LogicalPosition<f64>);

#[derive(Default)]
pub(crate) struct ChromeMenus(Mutex<Slot<Native>>);

impl ChromeMenus {
    fn slot(&self) -> MutexGuard<'_, Slot<Native>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

pub(crate) fn install(app: &AppHandle) {
    app.manage(ChromeMenus::default());
    let _ = APP.set(app.clone());
}

/// Opens `menu` at `anchor`: drawn by chrome, or natively while it cannot.
/// Runs on the main thread, after the caller has been authorized.
pub(crate) fn popup(
    caller: &WebviewWindow,
    menu: Menu<tauri::Wry>,
    anchor: LogicalPosition<f64>,
    details: Details,
) -> bool {
    let app = caller.app_handle();
    if super::shutdown_started(app) {
        return false;
    }
    zephium_engine::close_page_menu();
    super::secondary_windows::menu_opened(caller.label());
    release_targets(app, details.owner);
    let Some(state) = app.try_state::<ChromeMenus>() else {
        return caller.popup_menu_at(&menu, anchor).is_ok();
    };
    let overrides = super::keymap_overrides(app);
    let read = read(
        &menu,
        &zephium_core::commands::resolve(&overrides),
        &details,
    );
    let replaced = state.slot().open.take();
    if let Some((items, choices)) = read.filter(|(items, _)| items.len() <= MAX_ROWS) {
        let request = state
            .slot()
            .open(details.owner, choices, (menu.clone(), anchor));
        if let Some(request) = request {
            let shown = super::try_emit_to_privileged(
                app,
                caller.label(),
                super::EVENT_CHROME_MENU,
                &ChromeMenuEventView {
                    request,
                    menu: Some(ChromeMenuView {
                        x: anchor.x,
                        y: anchor.y,
                        items,
                        folder_editor: details.folder_editor.map(|id| id.to_string()),
                    }),
                },
            );
            if shown {
                return true;
            }
            state.slot().take(request);
        }
    }
    if let Some(replaced) = replaced {
        tell_ended(app, replaced.request);
    }
    caller.popup_menu_at(&menu, anchor).is_ok()
}

/// Whether chrome can draw menus. One it was asked for and gives up on opens
/// natively instead.
#[tauri::command]
#[specta::specta]
pub(crate) fn chrome_menu_host(caller: WebviewWindow, ready: bool) {
    let app = caller.app_handle();
    if !super::authorize(&caller, super::CallerPolicy::Main, "chrome_menu_host")
        || super::shutdown_started(app)
    {
        return;
    }
    let Some(state) = app.try_state::<ChromeMenus>() else {
        return;
    };
    let unseen = {
        let mut slot = state.slot();
        slot.ready = ready;
        slot.open.take_if(|_| !ready)
    };
    if let Some(Open {
        native: (menu, anchor),
        ..
    }) = unseen
    {
        let _ = caller.popup_menu_at(&menu, anchor);
    }
}

/// Answers the interface menu on screen by its number: with the number of a
/// row it offered, or with none to close it. Chrome names no command, and an
/// answer that is late, repeated or for a row that cannot be chosen does
/// nothing.
#[tauri::command]
#[specta::specta]
pub(crate) fn chrome_menu_answer(caller: WebviewWindow, request: u32, item: Option<u32>) {
    let app = caller.app_handle();
    if !super::authorize(&caller, super::CallerPolicy::Main, "chrome_menu_answer")
        || super::shutdown_started(app)
    {
        return;
    }
    let Some(state) = app.try_state::<ChromeMenus>() else {
        return;
    };
    let Some(row) = item else {
        let closed = state.slot().take(request);
        if closed.is_some() {
            release_targets(app, Owner::None);
        }
        return;
    };
    let chosen = state.slot().choose(request, row);
    match chosen {
        Some(Ok(id)) => {
            let _ = super::execute_command(app, &id);
        }
        Some(Err(_)) => release_targets(app, Owner::None),
        None => {}
    }
}

/// Ends whatever menu is open, here and on screen.
pub(crate) fn cancel(app: &AppHandle) {
    if let Some(state) = app.try_state::<ChromeMenus>() {
        let ended = state.slot().open.take();
        end(app, ended);
    }
}

/// The document that drew menus is gone, and with it the one on screen.
pub(crate) fn reset(app: &AppHandle) {
    raised(false);
    if let Some(state) = app.try_state::<ChromeMenus>() {
        let ended = {
            let mut slot = state.slot();
            slot.ready = false;
            slot.open.take()
        };
        if ended.is_some() {
            release_targets(app, Owner::None);
        }
    }
}

/// A menu goes with the tab it was opened for, and with the profile.
pub(crate) fn follow(app: &AppHandle, items: &ItemsState) {
    if let Some(state) = app.try_state::<ChromeMenus>() {
        let profile = items.profile.as_ref().map(|profile| profile.id.as_str());
        let ended = state.slot().follow(profile, |id| {
            let id = id.to_string();
            items.tabs.iter().any(|tab| tab.id == id)
                || items.nodes.iter().any(|node| {
                    node.id == id
                        && matches!(&node.kind, zephium_ipc::SidebarNodeKindView::Folder { .. })
                })
        });
        end(app, ended);
    }
}

/// Another window came to the front, or the browser's was put away.
#[cfg(target_os = "windows")]
pub(crate) fn follow_window(front: Option<windows::Win32::Foundation::HWND>) {
    let Some(app) = APP.get() else { return };
    let own = app
        .get_webview_window(&super::secondary_windows::menu_label(app))
        .and_then(|window| window.hwnd().ok());
    if own.is_none() || own != front {
        cancel(app);
    }
}

/// Forward just the selection signal, not the mouse point or any page data,
/// and only to the same privileged main window.
#[cfg(target_os = "windows")]
pub(crate) fn page_selection_click(owner: windows::Win32::Foundation::HWND) {
    if RAISED.load(Ordering::Relaxed) {
        return;
    }
    let Some(app) = APP.get() else { return };
    let own = super::secondary_windows::all(app)
        .into_iter()
        .find(|window| window.hwnd().ok() == Some(owner));
    if let Some(own) = own {
        super::emit_to_privileged(
            app,
            own.label(),
            super::EVENT_UI,
            &"tab.selection.pageClick",
        );
    }
}

/// The wheel turned. Over a page chrome cannot hear it.
#[cfg(target_os = "windows")]
pub(crate) fn wheel_turned() {
    let Some(app) = APP.get() else { return };
    let raised = RAISED.load(Ordering::Relaxed) || LISTED.load(Ordering::Relaxed);
    if raised && zephium_engine::pointer_over_page() {
        cancel(app);
        tell_ended(app, ANY);
    }
}

pub(crate) fn listed(listed: bool) {
    LISTED.store(listed, Ordering::Relaxed);
}

pub(crate) fn raised(raised: bool) {
    RAISED.store(raised, Ordering::Relaxed);
}

fn end(app: &AppHandle, ended: Option<Open<Native>>) {
    if let Some(ended) = ended {
        release_targets(app, Owner::None);
        tell_ended(app, ended.request);
    }
}

fn tell_ended(app: &AppHandle, request: u32) {
    // Request numbers are never reused, so other windows pass this by.
    super::secondary_windows::broadcast(
        app,
        super::EVENT_CHROME_MENU,
        &ChromeMenuEventView {
            request,
            menu: None,
        },
    );
}

/// Forgets what earlier menus were opened for, all but `keep`'s own.
fn release_targets(app: &AppHandle, keep: Owner) {
    if !matches!(keep, Owner::Tab(_)) {
        if let Some(target) = app.try_state::<super::TabMenuTarget>() {
            target.take();
        }
    }
    if !matches!(keep, Owner::History(_)) {
        if let Some(target) = app.try_state::<super::history_menu::HistoryMenuTarget>() {
            target.take();
        }
    }
}

type Rows = (Vec<ChromeMenuItemView>, Vec<Option<String>>);

/// The rows of `menu`, each nested one after the row it is under.
fn read(
    menu: &Menu<tauri::Wry>,
    resolved: &[zephium_core::commands::ResolvedCommand],
    details: &Details,
) -> Option<Rows> {
    let mut rows = Rows::default();
    read_into(
        &mut rows,
        menu.items().ok()?,
        None,
        MAX_DEPTH,
        resolved,
        details,
    )
    .ok()?;
    Some(rows)
}

fn read_into(
    rows: &mut Rows,
    items: Vec<MenuItemKind<tauri::Wry>>,
    parent: Option<u32>,
    depth: usize,
    resolved: &[zephium_core::commands::ResolvedCommand],
    details: &Details,
) -> tauri::Result<()> {
    for item in items {
        let id = item.id().0.as_str();
        // Keep the rename/palette rows for the fallback native menu, but do
        // not repeat the controls when chrome draws the new-folder editor.
        if details.folder_editor.is_some()
            && matches!(id, "tabmenu.folderRename" | "tabmenu.folderPalette")
        {
            continue;
        }
        let (label, enabled, checked) = match &item {
            MenuItemKind::MenuItem(item) => (item.text()?, item.is_enabled()?, None),
            MenuItemKind::Check(item) => {
                (item.text()?, item.is_enabled()?, Some(item.is_checked()?))
            }
            MenuItemKind::Icon(item) => (item.text()?, item.is_enabled()?, None),
            MenuItemKind::Submenu(menu) => (menu.text()?, menu.is_enabled()?, None),
            MenuItemKind::Predefined(item) if item.text()?.is_empty() => {
                rows.0.push(ChromeMenuItemView {
                    kind: ChromeMenuKindView::Separator,
                    parent,
                    label: String::new(),
                    glyph: None,
                    icon: None,
                    site: None,
                    accelerator: None,
                    checked: None,
                    enabled: false,
                    danger: false,
                });
                rows.1.push(None);
                continue;
            }
            // An action only the system could carry out has no id to run.
            MenuItemKind::Predefined(_) => {
                return Err(tauri::Error::Io(std::io::Error::other(
                    "a menu holds a system action the interface cannot run",
                )));
            }
        };
        let nested = match &item {
            MenuItemKind::Submenu(menu) if depth > 1 => Some(menu.items()?),
            MenuItemKind::Submenu(_) => {
                return Err(tauri::Error::Io(std::io::Error::other(
                    "a menu nests deeper than the interface draws",
                )));
            }
            _ => None,
        };
        let row = rows.0.len() as u32;
        rows.0.push(ChromeMenuItemView {
            kind: if id == super::FOLDER_PALETTE {
                ChromeMenuKindView::Swatches
            } else if nested.is_some() {
                ChromeMenuKindView::Submenu
            } else {
                ChromeMenuKindView::Item
            },
            parent,
            label: plain(&label),
            glyph: glyph(id),
            icon: details.icons.get(id).cloned(),
            site: details.sites.get(id).cloned(),
            accelerator: accelerator(id, resolved),
            checked,
            enabled,
            danger: dangerous(id),
        });
        rows.1
            .push((enabled && nested.is_none()).then(|| id.to_owned()));
        if let Some(nested) = nested {
            read_into(rows, nested, Some(row), depth - 1, resolved, details)?;
        }
    }
    Ok(())
}

/// A native label without its mnemonic marks.
fn plain(label: &str) -> String {
    let mut text = String::with_capacity(label.len());
    let mut chars = label.chars();
    while let Some(c) = chars.next() {
        if c == '&' {
            text.extend(chars.next());
        } else {
            text.push(c);
        }
    }
    text
}

fn accelerator(id: &str, resolved: &[zephium_core::commands::ResolvedCommand]) -> Option<String> {
    if id == super::WINDOW_CLOSE {
        return Some("Alt+F4".into());
    }
    // What a tab's row does by itself, these keys do to the tab in front.
    let id = match id {
        "tabmenu.reload" => "nav.reload",
        "tabmenu.close" => "tab.close",
        super::EMPTY_REOPEN => "tab.reopen",
        super::EMPTY_PRIVATE => "window.newPrivate",
        _ => id,
    };
    resolved
        .iter()
        .find(|command| command.id == id)
        .and_then(|command| command.accelerator.clone())
}

fn dangerous(id: &str) -> bool {
    matches!(
        id,
        "tabmenu.clearSiteData"
            | super::PAGE_CLEAR_SITE_DATA_COMMAND
            | "bookmarkmenu.remove"
            | "bookmarkmenu.removeFolder"
            | "tabmenu.folderClose"
    ) || id
        .strip_prefix(super::EXTENSION_MENU_COMMAND)
        .is_some_and(|choice| choice.starts_with("remove:"))
}

/// What a row is about, for the mark chrome draws before it.
fn glyph(id: &str) -> Option<Glyph> {
    if id == super::TAB_MENU_FOLDER_CHOICES || id.starts_with("tabmenu.folder=") {
        return Some(Glyph::Folder);
    }
    if id == "tabmenu.arrangeSubmenu" {
        return Some(Glyph::Options);
    }
    if id == super::spaces::TAB_MENU_CHOICES
        || id.starts_with("space.")
        || id.starts_with("tabmenu.space=")
        || id.starts_with("tabmenu.selectionSpace=")
    {
        return Some(Glyph::Space);
    }
    if id.starts_with(super::history_menu::ID_PREFIX) {
        return Some(Glyph::Site);
    }
    if id.starts_with(super::EXTENSION_ACTION_COMMAND) {
        return Some(Glyph::Extension);
    }
    if let Some(choice) = id.strip_prefix(super::EXTENSION_MENU_COMMAND) {
        return Some(match choice.split(':').next() {
            Some("pin") => Glyph::Pin,
            Some("unpin") => Glyph::Unpin,
            Some("options") => Glyph::Options,
            Some("remove") => Glyph::Delete,
            _ => Glyph::Extension,
        });
    }
    Some(match id {
        "tabmenu.reload" | "nav.reload" => Glyph::Reload,
        "nav.back" => Glyph::Back,
        "nav.forward" => Glyph::Forward,
        "tabmenu.duplicate" => Glyph::Duplicate,
        "tabmenu.copyLink" | "bookmarkmenu.copyLink" | "page.copyLink" => Glyph::CopyLink,
        "tabmenu.bookmark" | "bookmark.add" => Glyph::BookmarkAdd,
        "tool.bookmarks" => Glyph::Bookmarks,
        "tabmenu.keep" | "tabmenu.unkeep" => Glyph::Essential,
        "tabmenu.pin" => Glyph::Pin,
        "tabmenu.unpin" => Glyph::Unpin,
        "tabmenu.newFolder" | "tabmenu.groupSelection" | super::EMPTY_FOLDER => Glyph::FolderAdd,
        "tabmenu.removeFromFolder" => Glyph::FolderRemove,
        "tabmenu.folderDissolve" => Glyph::Folder,
        "tabmenu.folderTitleShow" | "tabmenu.folderTitleHide" => Glyph::Name,
        super::TAB_MENU_MORE => Glyph::Options,
        "tabmenu.sleep" => Glyph::Sleep,
        "tabmenu.folderRename" | "tabmenu.renameTab" => Glyph::Rename,
        "tabmenu.folderAddTab" => Glyph::NewTab,
        "tabmenu.folderPin" => Glyph::Pin,
        "tabmenu.folderUnpin" => Glyph::Unpin,
        "tabmenu.arrangeByTitle" => Glyph::Options,
        "tabmenu.selectionSplit" => Glyph::Split,
        "tabmenu.selectionPin" => Glyph::Pin,
        "tabmenu.selectionBookmark" => Glyph::BookmarkAdd,
        "tabmenu.selectionCopy" => Glyph::CopyLink,
        "tabmenu.selectionReload" => Glyph::Reload,
        "tabmenu.selectionDuplicate" => Glyph::Duplicate,
        "tabmenu.selectionMute" => Glyph::Mute,
        "tabmenu.selectionSleep" | "tabmenu.selectionSleepIdle" => Glyph::Sleep,
        "tabmenu.selectionClose" => Glyph::Close,
        "tabmenu.selectionCloseOthers" | "tabmenu.selectionCloseDuplicates" => Glyph::CloseMany,
        "tabmenu.arrangeBySite" => Glyph::Folder,
        "tabmenu.arrangeRecentFirst" => Glyph::History,
        "tabmenu.undoArrangement" => Glyph::Back,
        "tabmenu.split" | "split.choose" => Glyph::Split,
        "tabmenu.unsplit" => Glyph::Unsplit,
        "tabmenu.splitSwap" => Glyph::Swap,
        "tabmenu.close" | super::WINDOW_CLOSE => Glyph::Close,
        "tabmenu.closeOthers"
        | "tabmenu.closeBelow"
        | "tabmenu.closeRepeats"
        | "tabmenu.folderClose"
        | super::TAB_MENU_CLOSE_MANY => Glyph::CloseMany,
        "tabmenu.mute" => Glyph::Mute,
        "tabmenu.unmute" => Glyph::Unmute,
        "tabmenu.stopCapture" => Glyph::StopCapture,
        "tabmenu.clearSiteData" | super::PAGE_CLEAR_SITE_DATA_COMMAND => Glyph::ClearData,
        "bookmarkmenu.open" => Glyph::Open,
        "bookmarkmenu.openNewTab" => Glyph::OpenNewTab,
        "bookmarkmenu.rename" => Glyph::Rename,
        "bookmarkmenu.remove" | "bookmarkmenu.removeFolder" => Glyph::Delete,
        "tab.new" => Glyph::NewTab,
        "tab.reopen" | super::EMPTY_REOPEN => Glyph::Reopen,
        "window.newPrivate" | "window.showPrivate" | super::EMPTY_PRIVATE => Glyph::Private,
        "window.showRegular" => Glyph::Window,
        "sidebar.toggleCompact" | super::TABS_ON_TOP | super::TABS_ON_SIDE => Glyph::Sidebar,
        super::PROTECTION_SITE_COMMAND => Glyph::Protection,
        super::PROTECTION_HIDE_COMMAND => Glyph::HideElements,
        "extensions.manage" => Glyph::Extension,
        "browser.settings" => Glyph::Settings,
        "tool.notes" | "browser.notes" => Glyph::Notes,
        "tool.tasks" | "browser.tasks" => Glyph::Tasks,
        "tool.time" => Glyph::Time,
        "tool.history" => Glyph::History,
        "tool.downloads" => Glyph::Downloads,
        super::WINDOW_MINIMIZE => Glyph::Minimize,
        super::WINDOW_MAXIMIZE => Glyph::Maximize,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(ids: &[Option<&str>]) -> Vec<Option<String>> {
        ids.iter().map(|id| id.map(str::to_owned)).collect()
    }

    fn ready() -> Slot<&'static str> {
        Slot {
            ready: true,
            ..Slot::default()
        }
    }

    #[test]
    fn a_menu_waits_for_chrome_to_be_able_to_draw_it() {
        let mut slot = Slot::default();
        assert_eq!(slot.open(Owner::None, rows(&[Some("a")]), "menu"), None);
        assert!(slot.open.is_none(), "the native menu opens instead");
        slot.ready = true;
        assert_eq!(slot.open(Owner::None, rows(&[Some("a")]), "menu"), Some(1));
        assert_eq!(
            slot.open(Owner::None, rows(&[None]), "menu"),
            None,
            "and one with nothing to choose is not asked for"
        );
    }

    #[test]
    fn a_choice_is_taken_once_by_its_own_number() {
        let mut slot = ready();
        let request = slot
            .open(Owner::None, rows(&[Some("a"), Some("b")]), "menu")
            .unwrap();
        assert!(slot.choose(request + 1, 0).is_none(), "a foreign number");
        assert!(slot.open.is_some(), "leaves the menu open");
        assert!(matches!(slot.choose(request, 1), Some(Ok(id)) if id == "b"));
        assert!(slot.choose(request, 1).is_none(), "a repeated one");
    }

    #[test]
    fn a_row_that_cannot_be_chosen_ends_the_menu_without_a_choice() {
        for row in [1, 2, u32::MAX] {
            let mut slot = ready();
            let request = slot
                .open(Owner::None, rows(&[Some("a"), None]), "menu")
                .unwrap();
            assert!(matches!(slot.choose(request, row), Some(Err(_))), "{row}");
            assert!(slot.choose(request, 0).is_none(), "{row}");
        }
    }

    #[test]
    fn a_newer_menu_outdates_the_number_of_the_last() {
        let mut slot = ready();
        let old = slot.open(Owner::None, rows(&[Some("a")]), "one").unwrap();
        let new = slot.open(Owner::None, rows(&[Some("b")]), "two").unwrap();
        assert_ne!(old, new);
        assert!(slot.choose(old, 0).is_none());
        assert!(slot.take(old).is_none());
        assert!(matches!(slot.choose(new, 0), Some(Ok(id)) if id == "b"));
    }

    #[test]
    fn closing_the_tab_or_changing_the_profile_ends_its_menu() {
        let (tab, other) = (ItemId::generate(), ItemId::generate());
        let mut slot = ready();
        assert!(slot.follow(Some("p"), |_| true).is_none());
        let open = |slot: &mut Slot<&'static str>, owner| {
            slot.open(owner, rows(&[Some("a")]), "menu").unwrap()
        };
        for owner in [Owner::Tab(tab), Owner::History(tab)] {
            let request = open(&mut slot, owner);
            assert!(slot.follow(Some("p"), |id| id == tab).is_none());
            assert!(slot.follow(Some("p"), |id| id == other).is_some());
            assert!(slot.choose(request, 0).is_none());
        }
        open(&mut slot, Owner::None);
        assert!(
            slot.follow(Some("p"), |_| false).is_none(),
            "no tab is its own"
        );
        assert!(slot.follow(Some("q"), |_| true).is_some());
        assert!(slot.follow(Some("q"), |_| true).is_none());
    }

    #[test]
    fn labels_lose_their_mnemonics_and_keep_their_ampersands() {
        assert_eq!(plain("&Minimize"), "Minimize");
        assert_eq!(plain("Fish && Chips"), "Fish & Chips");
        assert_eq!(plain("Trailing &"), "Trailing ");
    }

    #[test]
    fn every_row_the_menus_offer_has_a_mark() {
        let install = "extension.menu=";
        for id in super::super::TAB_MENU_ACTION_IDS
            .into_iter()
            .chain(super::super::BOOKMARK_MENU_ACTION_IDS)
            .chain(super::super::SIDEBAR_MENU_COMMAND_IDS)
            .chain(super::super::TAB_SELECTION_ARRANGE_IDS)
            .chain(super::super::TAB_SELECTION_BATCH_IDS)
            .chain([
                "tabmenu.space=x",
                "tabmenu.selectionSpace=x",
                "tabmenu.folder=x",
                "tabmenu.folder-choices",
                "tabmenu.folderTitleShow",
                "tabmenu.folderTitleHide",
                super::super::spaces::TAB_MENU_CHOICES,
                super::super::TAB_MENU_MORE,
                super::super::TAB_MENU_CLOSE_MANY,
                super::super::EMPTY_FOLDER,
                super::super::EMPTY_REOPEN,
                super::super::EMPTY_PRIVATE,
                super::super::TABS_ON_TOP,
                super::super::TABS_ON_SIDE,
                "tabmenu.unsplit",
                "tabmenu.splitSwap",
                "tabmenu.folderRename",
                "tabmenu.folderDissolve",
                "tabmenu.folderClose",
                "tab.new",
                "tab.reopen",
                "window.newPrivate",
                "window.showRegular",
                "window.showPrivate",
                "bookmark.add",
                "page.copyLink",
                "split.choose",
                "browser.settings",
                "browser.notes",
                "browser.tasks",
                "tool.notes",
                "tool.tasks",
                "tool.time",
                "tool.history",
                "tool.downloads",
                "tool.bookmarks",
                "extensions.manage",
                "extension.action=x",
                "historymenu.-1",
                super::super::PROTECTION_SITE_COMMAND,
                super::super::PROTECTION_HIDE_COMMAND,
                super::super::PAGE_CLEAR_SITE_DATA_COMMAND,
                super::super::WINDOW_MINIMIZE,
                super::super::WINDOW_MAXIMIZE,
                super::super::WINDOW_CLOSE,
            ])
        {
            assert!(glyph(id).is_some(), "{id}");
        }
        for choice in ["pin", "unpin", "options", "manage", "remove"] {
            assert!(glyph(&format!("{install}{choice}:x")).is_some());
        }
    }

    #[test]
    fn only_what_deletes_or_clears_is_marked_as_danger() {
        let marked: Vec<_> = super::super::TAB_MENU_ACTION_IDS
            .into_iter()
            .chain(super::super::BOOKMARK_MENU_ACTION_IDS)
            .chain([
                super::super::PAGE_CLEAR_SITE_DATA_COMMAND,
                "tabmenu.folderDissolve",
                "tabmenu.folderClose",
                "extension.menu=pin:x",
                "extension.menu=remove:x",
            ])
            .filter(|id| dangerous(id))
            .collect();
        assert_eq!(
            marked,
            [
                "tabmenu.clearSiteData",
                "bookmarkmenu.remove",
                "bookmarkmenu.removeFolder",
                "page.clearSiteData",
                "tabmenu.folderClose",
                "extension.menu=remove:x",
            ]
        );
    }

    #[test]
    fn answers_and_readiness_come_from_the_main_window_alone() {
        let source = include_str!("chrome_menu.rs");
        for command in ["chrome_menu_host", "chrome_menu_answer"] {
            let body = source
                .split(&format!("pub(crate) fn {command}("))
                .nth(1)
                .and_then(|rest| rest.split("\n}\n").next())
                .unwrap();
            let flat: String = body.split_whitespace().collect();
            assert!(flat.contains(&format!("CallerPolicy::Main,\"{command}\"")));
            assert!(flat.contains("shutdown_started(app)"));
        }
    }
}
