//! The page's own menu, drawn by chrome. The engine owns the native request
//! and its commands; here it is tied to the tab the person sees, and chrome
//! is told when it opens and when it is over.

use super::*;
use zephium_core::page_menu::{PageMenu, PageMenuAction, PageMenuCommand};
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
        self.emit(Projection::PageMenu(Some(view(menu))));
    }

    /// The engine closed `request` itself.
    pub(super) fn on_page_menu_ended(&mut self, id: ItemId, request: u32) {
        if self.page_menu == Some((id, request)) {
            self.page_menu = None;
            self.emit(Projection::PageMenu(None));
        }
    }

    /// Chrome's answer, for the menu on screen only.
    pub(super) fn answer_page_menu(&mut self, request: u32, choice: Option<u32>, refocus: bool) {
        let Some((id, _)) = self.page_menu.filter(|(_, shown)| *shown == request) else {
            return;
        };
        self.page_menu = None;
        self.emit(Projection::PageMenu(None));
        let _ = self.engine.answer_page_menu(id, request, choice, refocus);
    }

    /// The person chose a row of the browser's own. Its address or text came
    /// with the page's menu, so it is checked here like any page's.
    pub(super) fn on_page_menu_chosen(&mut self, id: ItemId, action: PageMenuAction) {
        if !self.page_menu_tab_shown(id) {
            return;
        }
        let open = |url, place| Command::OpenLink { url, place };
        match action {
            PageMenuAction::OpenLinkBeside(url) => {
                let _ = self.handle_operation(open(url, crate::LinkPlace::Beside));
            }
            PageMenuAction::OpenLinkPrivate(url) => {
                let _ = self.handle_operation(open(url, crate::LinkPlace::Private));
            }
            PageMenuAction::PreviewLink(url) => self.open_preview(id, &url),
            PageMenuAction::SearchSelection(query) => {
                let found = self
                    .search
                    .engine
                    .configured_search(&query, &self.search.custom_url);
                if let Some(url) = found {
                    let _ = self.operation_open_url(url.to_string(), true);
                }
            }
            PageMenuAction::TranslateSelection(true) => {
                self.emit(Projection::UiCommand(format!("translate.selection:{id}")))
            }
            PageMenuAction::TranslateSelection(false) => {}
            PageMenuAction::TranslatePage => {
                self.emit(Projection::UiCommand(format!("translate.page:{id}")))
            }
            PageMenuAction::BookmarkPage => {
                let _ = self.operation_bookmark_page(Some(id));
            }
            PageMenuAction::CopyPageAddress => {
                self.emit(Projection::UiCommand(format!("page.copyLink:{id}")));
            }
            PageMenuAction::SavePage => {
                let _ = self.engine.save_page(id);
            }
            PageMenuAction::PrintPage => {
                let _ = self.engine.print(id);
            }
            // The engine reads the picture itself.
            PageMenuAction::CopyImageText(_) => {}
        }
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
        self.window_visible()
            && !self.chrome_modal()
            && !self.page_permission_modal()
            && self.windows.current().is_some_and(|window| {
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
        From::OpenLinkBeside => To::OpenLinkBeside,
        From::OpenLinkPrivate => To::OpenLinkPrivate,
        From::PreviewLink => To::PreviewLink,
        From::SaveLink => To::SaveLink,
        From::CopyLinkAddress => To::CopyLinkAddress,
        From::OpenImageInNewTab => To::OpenImageInNewTab,
        From::SaveImage => To::SaveImage,
        From::CopyImage => To::CopyImage,
        From::CopyImageAddress => To::CopyImageAddress,
        From::CopyImageText => To::CopyImageText,
        From::SaveMedia => To::SaveMedia,
        From::Loop => To::Loop,
        From::ShowControls => To::ShowControls,
        From::PictureInPicture => To::PictureInPicture,
        From::Undo => To::Undo,
        From::Redo => To::Redo,
        From::Cut => To::Cut,
        From::Copy => To::Copy,
        From::SearchSelection => To::SearchSelection,
        From::TranslateSelection => To::TranslateSelection,
        From::TranslatePage => To::TranslatePage,
        From::Paste => To::Paste,
        From::PasteWithoutFormatting => To::PasteWithoutFormatting,
        From::SelectAll => To::SelectAll,
        From::Back => To::Back,
        From::Forward => To::Forward,
        From::Reload => To::Reload,
        From::BookmarkPage => To::BookmarkPage,
        From::CopyPageAddress => To::CopyPageAddress,
        From::Extension => To::Extension,
        From::SavePage => To::SavePage,
        From::PrintPage => To::PrintPage,
        From::Inspect => To::Inspect,
    }
}
