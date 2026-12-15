//! The page's own menu, drawn by chrome. The engine owns the native request
//! and its commands; here it is tied to the tab the person sees, and chrome
//! is told when it opens and when it is over.

use super::*;
use zephium_core::page_menu::{PageMenu, PageMenuCommand};
use zephium_ipc::{PageMenuCommandView, PageMenuItemView, PageMenuView};

impl Shell {
    pub(super) fn set_page_menu_host(&mut self, ready: bool) {
        if !ready {
            self.end_page_menu();
        }
        let _ = self.engine.set_page_menu_host(ready);
    }

    pub(super) fn on_page_menu_requested(&mut self, id: ItemId, menu: PageMenu) {
        self.end_page_menu();
        if !self.page_menu_tab_shown(id) {
            let _ = self.engine.answer_page_menu(id, menu.request, None, false);
            return;
        }
        self.page_menu = Some((id, menu.request));
        (self.emit)(Projection::PageMenu(Some(view(menu))));
    }

    /// The engine closed `request` itself.
    pub(super) fn on_page_menu_ended(&mut self, id: ItemId, request: u32) {
        if self.page_menu == Some((id, request)) {
            self.page_menu = None;
            (self.emit)(Projection::PageMenu(None));
        }
    }

    /// Chrome's answer, for the menu on screen only.
    pub(super) fn answer_page_menu(&mut self, request: u32, choice: Option<u32>, refocus: bool) {
        let Some((id, _)) = self.page_menu.filter(|(_, shown)| *shown == request) else {
            return;
        };
        self.page_menu = None;
        (self.emit)(Projection::PageMenu(None));
        let _ = self.engine.answer_page_menu(id, request, choice, refocus);
    }

    /// Takes the menu down once its tab is closed, replaced, discarded or
    /// left for another tab, page, space or profile. Checked after every
    /// command, so no way of leaving the tab can forget it.
    pub(super) fn settle_page_menu(&mut self) {
        if let Some((id, _)) = self.page_menu {
            if !self.page_menu_tab_shown(id) {
                self.end_page_menu();
            }
        }
    }

    /// The view the menu was opened on is gone, even if another now serves
    /// the same tab.
    pub(super) fn end_page_menu_of(&mut self, id: ItemId) {
        if self.page_menu.is_some_and(|(item, _)| item == id) {
            self.end_page_menu();
        }
    }

    fn end_page_menu(&mut self) {
        if let Some((_, request)) = self.page_menu {
            self.answer_page_menu(request, None, false);
        }
    }

    fn page_menu_tab_shown(&self, id: ItemId) -> bool {
        self.window_visible
            && !self.chrome_modal
            && !self.page_permission_modal()
            && self.windows.focused().is_some_and(|window| {
                !self.profile_deletion_quarantines(window.profile)
                    && match self.active_browser_page() {
                        None => {
                            self.item_in_scope(id, window.profile, window.space)
                                && self.on_screen(id)
                        }
                        Some(_) => self.work_pane_shows(id),
                    }
            })
            && self.items.tab(id).is_some_and(TabState::has_view)
    }
}

fn view(menu: PageMenu) -> PageMenuView {
    PageMenuView {
        request: menu.request,
        x: menu.x,
        y: menu.y,
        items: menu
            .items
            .into_iter()
            .map(|item| PageMenuItemView {
                command: command(item.command),
                parent: item.parent,
                label: item.label,
                checked: item.checked,
                selectable: item.selectable,
            })
            .collect(),
    }
}

fn command(command: PageMenuCommand) -> PageMenuCommandView {
    use PageMenuCommand as From;
    use PageMenuCommandView as To;
    match command {
        From::OpenLinkInNewTab => To::OpenLinkInNewTab,
        From::SaveLink => To::SaveLink,
        From::CopyLinkAddress => To::CopyLinkAddress,
        From::OpenImageInNewTab => To::OpenImageInNewTab,
        From::SaveImage => To::SaveImage,
        From::CopyImage => To::CopyImage,
        From::CopyImageAddress => To::CopyImageAddress,
        From::SaveMedia => To::SaveMedia,
        From::Loop => To::Loop,
        From::ShowControls => To::ShowControls,
        From::PictureInPicture => To::PictureInPicture,
        From::Undo => To::Undo,
        From::Redo => To::Redo,
        From::Cut => To::Cut,
        From::Copy => To::Copy,
        From::Paste => To::Paste,
        From::PasteWithoutFormatting => To::PasteWithoutFormatting,
        From::SelectAll => To::SelectAll,
        From::Back => To::Back,
        From::Forward => To::Forward,
        From::Reload => To::Reload,
        From::Extension => To::Extension,
        From::Inspect => To::Inspect,
    }
}
