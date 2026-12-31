//! Accepted user-operation interpretation and completion disposition.

use super::*;

impl Shell {
    pub(super) fn handle_operation(&mut self, command: Command) -> OperationDisposition {
        match command {
            Command::StopMediaCapture { item, navigation } => {
                self.operation_stop_media_capture(item, navigation)
            }
            Command::SetTabMuted { id, muted } => self.operation_set_tab_muted(id, muted),
            Command::SetTabVolume { id, percent } => self.operation_set_tab_volume(id, percent),
            Command::MediaPlayer { id, action } => self.operation_media_player(id, action),
            Command::ToggleVideoWindow(id) => self.operation_toggle_video_window(id),
            Command::ShowBrowserPage(page) => self.operation_show_browser_page(page),
            Command::WorkPaneShow { target, rect } => self.operation_work_pane_show(target, rect),
            Command::WorkPaneHide => self.operation_work_pane_hide(),
            Command::Open => self.operation_open(),
            Command::MoveToNewWindow(id) => self.operation_new_window(Some(id)),
            Command::MoveToWindow {
                item,
                window,
                place,
            } => self.operation_move_to_window(item, window, place),
            Command::DropInto {
                item,
                x,
                y,
                unheard,
            } => self.operation_drop_into(item, x, y, unheard),
            Command::Activate(id) => self.operation_activate(id),
            Command::Close(id) => self.operation_close(id),
            Command::SetTabEssential {
                id,
                essential,
                before,
            } => self.operation_set_tab_essential(id, essential, before),
            Command::SetTabPinned { id, pinned, before } => {
                self.operation_set_tab_pinned(id, pinned, before)
            }
            Command::TabFolder(change) => self.operation_tab_folder(change),
            Command::RenameTab { id, title } => self.operation_rename_tab(id, title.as_deref()),
            Command::TabArrangement { tabs, action } => {
                self.operation_tab_arrangement(tabs, action)
            }
            Command::UndoTabArrangement => self.operation_undo_tab_arrangement(),
            Command::SwapSplitPair { first, second } => {
                self.operation_swap_split_pair(first, second)
            }
            Command::TabBatch { tabs, action } => self.operation_tab_batch(tabs, action),
            Command::KeepSite(id) => self.operation_keep_site(&id),
            Command::ReleaseSite(id) => self.operation_release_site(&id),
            Command::RenameFocusedProfile(name) => self.operation_rename_focused_profile(&name),
            Command::CreateProfile {
                name,
                avatar,
                photo,
                switch,
            } => self.operation_create_profile(&name, avatar, photo, switch),
            Command::SwitchProfile(profile) => self.operation_switch_profile(profile),
            Command::RenameProfile { profile, name } => {
                self.operation_rename_profile(profile, &name)
            }
            Command::SetProfileAvatar {
                profile,
                avatar,
                photo,
            } => self.operation_set_profile_avatar(profile, avatar, photo),
            Command::Navigate { id, input } => self.operation_navigate(id, input),
            Command::Reload(id) => self.operation_reload(id),
            Command::AnswerPageRequest {
                id,
                request,
                decision,
            } => self.operation_answer_page_request(id, request, decision),
            Command::AnswerHttpAuth {
                id,
                request,
                credentials,
            } => self.operation_answer_http_auth(id, request, credentials),
            Command::ContinuePastCertificate(id) => self.operation_continue_past_certificate(id),
            Command::ContinuePastBlock { id, url } => self.operation_continue_past_block(id, &url),
            Command::LeaveBlockedPage(id) => self.operation_leave_blocked_page(id),
            Command::GoBack(id) => self.operation_history(id, false),
            Command::GoForward(id) => self.operation_history(id, true),
            Command::GoToHistoryEntry { id, offset, url } => {
                self.operation_go_to_history_entry(id, offset, url)
            }
            Command::SplitWith { other, axis } => self.operation_split(other, axis),
            Command::Unsplit => self.operation_unsplit(),
            Command::UnsplitFrom(id) => self.operation_unsplit_from(id),
            Command::ToggleClickedSplit { active, other } => {
                self.operation_toggle_clicked_split(active, other)
            }
            Command::LeaveSplit(id) => self.operation_leave_split(id),
            Command::TabAction { id, action } => self.operation_tab_action(id, action),
            Command::Space(command) => self.operation_space(*command),
            Command::DropTab { id, x, y } => self.operation_drop_tab(id, x, y),
            Command::DividerRelease { x, y } => self.operation_divider_release(x.zip(y)),
            Command::Run(id) => self.operation_run_command(&id),
            Command::RunSearchAction {
                context,
                action,
                background,
                replace,
            } => self.operation_run_search_action(*context, action, background, replace),
            Command::InvokeExtensionAction {
                runtime,
                revision,
                anchor,
                menu,
            } => self.operation_invoke_extension_action(runtime, revision, anchor, menu),
            Command::OpenUrl { input, new_tab } => self.operation_open_url(input, new_tab),
            Command::OpenLink { url, place } => self.operation_open_link(url, place),
            Command::SetAppSetting { key, value } => self.operation_set_app_setting(key, value),
            Command::SetPerformanceMode {
                memory,
                after,
                custom,
            } => self.operation_set_performance_mode(memory, after, custom),
            #[cfg(feature = "work-planning")]
            Command::SetWorkScreenshots(change) => self.operation_set_work_screenshots(change),
            Command::Focus(control) => self.operation_focus(control),
            Command::RetryContentPolicy {
                profile,
                failed_generation,
            } => self.operation_retry_content_policy(profile, failed_generation),
            Command::RetryFocusedContentPolicy { failed_generation } => {
                let Some(profile) = self.windows.current().map(|window| window.profile) else {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::NoFocusedWindow,
                    );
                };
                self.operation_retry_content_policy(profile, failed_generation)
            }
            _ => operation_result(
                OperationOutcome::Rejected,
                OperationReason::UnsupportedCommand,
            ),
        }
    }

    pub(super) fn operation_stop_media_capture(
        &mut self,
        item: ItemId,
        navigation: NavigationPresentationId,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(item)
            || !self.items.tab(item).is_some_and(|tab| {
                tab.capture
                    .is_some_and(|(current, state)| current == navigation && state.is_capturing())
            })
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self.engine.stop_media_capture(item, navigation) == NativeDispatch::Scheduled {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::NativeWorkPending,
            )
        } else {
            operation_result(
                OperationOutcome::NativeAdmissionFailed,
                OperationReason::NativeDispatchRejected,
            )
        }
    }

    pub(super) fn operation_set_tab_essential(
        &mut self,
        id: ItemId,
        essential: bool,
        before: Option<ItemId>,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(window) = self.windows.current() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let placement = if essential {
            Placement::Favorites {
                space: window.space,
            }
        } else {
            Placement::Space {
                space: window.space,
                section: SpaceSection::Today,
            }
        };
        if before.is_some_and(|before| !self.item_in_focused_scope(before)) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if !self.items.move_tab_to_root(id, placement, before) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_set_tab_pinned(
        &mut self,
        id: ItemId,
        pinned: bool,
        before: Option<ItemId>,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(window) = self.windows.current() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        // A kept site stays kept: pinning is a Today tab's to take or leave,
        // never a way to move an Essential out of the dock.
        if matches!(
            self.items.get(id).map(|item| item.placement),
            Some(Placement::Favorites { .. })
        ) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        let placement = Placement::Space {
            space: window.space,
            section: if pinned {
                SpaceSection::Pinned
            } else {
                SpaceSection::Today
            },
        };
        if before.is_some_and(|before| !self.item_in_focused_scope(before)) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if !self.items.move_tab_to_root(id, placement, before) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        mutation_result(self.commit(Vec::new()))
    }

    fn tab_folder_in_focused_scope(&self, id: ItemId, allow_essentials: bool) -> bool {
        let Some(window) = self.windows.current() else {
            return false;
        };
        !self.profile_deletion_quarantines(window.profile)
            && self
                .spaces
                .get(window.space)
                .is_some_and(|space| space.profile == window.profile)
            && self.items.get(id).is_some_and(|item| {
                matches!(&item.kind, zephium_core::item::ItemKind::Folder { .. })
                    && match item.placement {
                        Placement::Space { space, .. } => space == window.space,
                        Placement::Favorites { space } => allow_essentials && space == window.space,
                    }
            })
    }

    pub(super) fn operation_tab_folder(
        &mut self,
        change: crate::api::TabFolderCommand,
    ) -> OperationDisposition {
        use crate::api::TabFolderCommand;

        let in_scope = match &change {
            TabFolderCommand::Group { tabs, .. } => {
                tabs.iter().all(|id| self.item_in_focused_scope(*id))
            }
            TabFolderCommand::MoveIn { id, folder } => {
                self.item_in_focused_scope(*id) && self.tab_folder_in_focused_scope(*folder, false)
            }
            TabFolderCommand::MoveOut(id) => self.item_in_focused_scope(*id),
            TabFolderCommand::SetCollapsed { folder, .. } => {
                self.tab_folder_in_focused_scope(*folder, true)
            }
            TabFolderCommand::Rename { folder, .. }
            | TabFolderCommand::SetColor { folder, .. }
            | TabFolderCommand::SetTitleVisible { folder, .. }
            | TabFolderCommand::SetPinned { folder, .. }
            | TabFolderCommand::AddTab(folder)
            | TabFolderCommand::Dissolve(folder)
            | TabFolderCommand::Close(folder) => self.tab_folder_in_focused_scope(*folder, false),
        };
        if !in_scope {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let applied = match change {
            TabFolderCommand::Group { tabs, name } => {
                let folder = ItemId::generate();
                if !self.items.group_tabs(folder, &name, &tabs) {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::InvalidInput,
                    );
                }
                let result = mutation_result(self.commit(Vec::new()));
                if matches!(
                    result.outcome,
                    OperationOutcome::Applied | OperationOutcome::Deferred
                ) {
                    self.emit(Projection::UiCommand(format!(
                        "tab.folder.created:{folder}"
                    )));
                }
                return result;
            }
            TabFolderCommand::MoveIn { id, folder } => self.items.move_tab_to_folder(id, folder),
            TabFolderCommand::MoveOut(id) => {
                let placement = self
                    .items
                    .get(id)
                    .and_then(|item| item.parent.map(|_| item.placement));
                placement.is_some_and(|placement| self.items.move_tab_to_root(id, placement, None))
            }
            TabFolderCommand::Rename { folder, name } => self.items.rename_folder(folder, &name),
            TabFolderCommand::SetCollapsed { folder, collapsed } => {
                self.items.set_folder_collapsed(folder, collapsed)
            }
            TabFolderCommand::SetColor { folder, color } => {
                self.items.set_folder_color(folder, color)
            }
            TabFolderCommand::SetTitleVisible { folder, visible } => {
                self.items.set_folder_title_visible(folder, visible)
            }
            TabFolderCommand::SetPinned { folder, pinned } => {
                self.items.set_folder_pinned(folder, pinned)
            }
            TabFolderCommand::AddTab(folder) => {
                if self.active_browser_page().is_some() && !self.browser_return_ready {
                    self.browser_after_return = Some(Box::new(Command::TabFolder(
                        TabFolderCommand::AddTab(folder),
                    )));
                    return self.operation_show_browser_page(None);
                }
                let id = ItemId::generate();
                if !self.items.insert_tab_in_folder(id, folder) {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::ItemLimitReached,
                    );
                }
                self.remember_origin(id, self.windows.current().and_then(|window| window.active));
                let mut effects = self.focus_tab(id);
                self.apply_new_tab_destination(id, &mut effects);
                return mutation_result(self.commit(effects));
            }
            TabFolderCommand::Dissolve(folder) => self.items.dissolve_folder(folder),
            TabFolderCommand::Close(folder) => {
                return self.close_tab_folder(folder).map_or_else(
                    || operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput),
                    mutation_result,
                );
            }
        };
        if !applied {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_rename_tab(
        &mut self,
        id: ItemId,
        title: Option<&str>,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let prior = self.items.tab(id).and_then(|tab| tab.custom_title.clone());
        if !self.items.set_custom_tab_title(id, title) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        if self.items.tab(id).and_then(|tab| tab.custom_title.as_ref()) == prior.as_ref() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_tab_action(
        &mut self,
        id: ItemId,
        action: TabAction,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        match action {
            TabAction::Duplicate => self.operation_duplicate(id),
            TabAction::Bookmark => self.operation_bookmark_page(Some(id)),
            TabAction::CloseOthers => self.operation_close_around(id, false),
            TabAction::CloseBelow => self.operation_close_around(id, true),
            TabAction::CloseRepeats => self.operation_close_repeats(id),
            TabAction::Sleep if self.request_manual_tab_sleep(&[id], false) => operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            ),
            TabAction::Sleep => {
                operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged)
            }
        }
    }

    /// Closes the other open tabs with `id`'s own page. Pinned and kept ones
    /// stay, and so does the tab the person asked from.
    fn operation_close_repeats(&mut self, id: ItemId) -> OperationDisposition {
        let unchanged =
            || operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        let Some((space, active)) = self
            .windows
            .current()
            .map(|window| (window.space, window.active))
        else {
            return unchanged();
        };
        let page = |id| self.items.tab(id).and_then(|tab| tab.url.as_ref());
        let Some(url) = page(id) else {
            return unchanged();
        };
        let repeats: Vec<_> = self
            .today_tabs(space)
            .into_iter()
            .filter(|other| *other != id && page(*other) == Some(url))
            .collect();
        if repeats.is_empty() {
            return unchanged();
        }
        let mut native = NativeWork::default();
        if active.is_some_and(|active| repeats.contains(&active)) {
            let effects = self.focus_tab(id);
            native.merge(self.commit(effects));
        }
        for repeat in repeats {
            native.merge(self.close(repeat));
        }
        mutation_result(native)
    }

    fn operation_duplicate(&mut self, id: ItemId) -> OperationDisposition {
        match self.duplicate_tab(id) {
            Ok((_, native)) => mutation_result(native),
            Err(disposition) => disposition,
        }
    }

    /// Opens a copy of `id`'s page right after it in the focused space.
    pub(super) fn duplicate_tab(
        &mut self,
        id: ItemId,
    ) -> Result<(ItemId, NativeWork), OperationDisposition> {
        let Some(url) = self
            .items
            .tab(id)
            .filter(|tab| tab.content == zephium_core::item::TabContent::Web)
            .and_then(|tab| tab.url.as_ref())
            .map(ToString::to_string)
        else {
            return Err(operation_result(
                OperationOutcome::NoOp,
                OperationReason::InvalidInput,
            ));
        };
        let Some(space) = self.windows.current().map(|window| window.space) else {
            return Err(operation_result(
                OperationOutcome::Rejected,
                OperationReason::NoFocusedWindow,
            ));
        };
        let Some((copy, mut effects)) = self.open_tab_with_id() else {
            return Err(operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            ));
        };
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let roots = self.items.roots(today);
        if let Some(at) = roots.iter().position(|root| *root == id) {
            let before = roots[at + 1..].iter().copied().find(|root| *root != copy);
            self.items.move_tab_to_root(copy, today, before);
        }
        effects.extend(self.items.navigate(copy, &url));
        Ok((copy, self.commit(effects)))
    }

    /// Closes the space's open tabs other than `id`, or only those after it.
    /// Kept and pinned tabs stay, as they do when a day's tabs are cleared.
    fn operation_close_around(&mut self, id: ItemId, below: bool) -> OperationDisposition {
        let Some((space, active)) = self
            .windows
            .current()
            .map(|window| (window.space, window.active))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let today = self.today_tabs(space);
        let closing: Vec<ItemId> = if below {
            let Some(at) = today.iter().position(|tab| *tab == id) else {
                return operation_result(OperationOutcome::NoOp, OperationReason::InvalidScope);
            };
            today[at + 1..].to_vec()
        } else {
            today.into_iter().filter(|tab| *tab != id).collect()
        };
        if closing.is_empty() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let mut native = NativeWork::default();
        // Hand the window to the tab that stays first, so closing the one in
        // front never wakes each of the others in turn on its way out.
        if active.is_some_and(|active| closing.contains(&active)) {
            let effects = self.focus_tab(id);
            native.merge(self.commit(effects));
        }
        for tab in closing {
            native.merge(self.close(tab));
        }
        mutation_result(native)
    }

    /// A tab dragged out of a split stands alone; a split left with one tab
    /// is no split at all.
    pub(super) fn operation_leave_split(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(win) = self.windows.current_mut() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let Some(tree) = win.splits.take_if(|tree| tree.contains(id)) else {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        };
        win.splits = tree.remove(id).filter(|rest| rest.tabs().len() > 1);
        self.drop_divider();
        mutation_result(self.commit(Vec::new()))
    }

    fn operation_invoke_extension_action(
        &mut self,
        runtime: zephium_core::extensions::ExtensionRuntimeInstance,
        revision: zephium_core::extensions::ExtensionActionRevision,
        anchor: zephium_core::extensions::ExtensionPopupAnchor,
        menu: Option<std::sync::Arc<[zephium_core::extensions::ExtensionButtonMenuRow]>>,
    ) -> OperationDisposition {
        match self.dispatch_extension_action(runtime, revision, anchor, menu) {
            Ok(_) => operation_result(
                OperationOutcome::Deferred,
                OperationReason::NativeWorkPending,
            ),
            Err(
                reason @ zephium_core::extensions::ExtensionActionRejection::NativeAdmissionFailed,
            ) => {
                crate::diagnostic!(
                    "extensions: toolbar action synchronously rejected with typed reason {reason:?}"
                );
                self.project_extension_action_failure(runtime.profile(), None, reason);
                operation_result(
                    OperationOutcome::NativeAdmissionFailed,
                    OperationReason::NativeDispatchRejected,
                )
            }
            Err(
                reason @ (zephium_core::extensions::ExtensionActionRejection::UnsupportedPlatform
                | zephium_core::extensions::ExtensionActionRejection::PopupUnavailable),
            ) => {
                crate::diagnostic!(
                    "extensions: toolbar action synchronously rejected with typed reason {reason:?}"
                );
                self.project_extension_action_failure(runtime.profile(), None, reason);
                operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::UnsupportedCommand,
                )
            }
            Err(reason) => {
                crate::diagnostic!(
                    "extensions: toolbar action synchronously rejected with typed reason {reason:?}"
                );
                self.project_extension_action_failure(runtime.profile(), None, reason);
                operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope)
            }
        }
    }

    pub(super) fn operation_open(&mut self) -> OperationDisposition {
        if self.active_browser_page().is_some() && !self.browser_return_ready {
            self.browser_after_return = Some(Box::new(Command::Open));
            return self.operation_show_browser_page(None);
        }

        if self.windows.current().is_none() {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        }
        let Some((_id, effects)) = self.open_new_tab_with_id() else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        };
        mutation_result(self.commit(effects))
    }

    /// Opens an address in the focused window without naming a tab, which the
    /// launcher panel and the history surfaces cannot do.
    pub(super) fn operation_open_url(
        &mut self,
        input: String,
        new_tab: bool,
    ) -> OperationDisposition {
        let Some(input) = self
            .search
            .shortcuts
            .resolve(&input, self.search.engine, &self.search.custom_url)
            .map(|url| url.to_string())
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        // Work hands an address back to Browse rather than opening it behind itself.
        if (self.active_browser_page() == Some(crate::BrowserPage::Work)
            || (new_tab && self.active_browser_page().is_some()))
            && !self.browser_return_ready
        {
            self.browser_after_return = Some(Box::new(Command::OpenUrl { input, new_tab }));
            return self.operation_show_browser_page(None);
        }
        let Some(active) = self.windows.current().map(|window| window.active) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if let Some(id) = active.filter(|_| !new_tab) {
            // Navigating in place also returns from a browser page, which is
            // what opening a row from the history library should do.
            return self.operation_navigate(id, input);
        }
        self.open_url_in_new_tab_at(input, self.tab_preferences.new_position)
    }

    /// `input` is already a classified address.
    fn open_url_in_new_tab_at(
        &mut self,
        input: String,
        position: tabs::NewTabPosition,
    ) -> OperationDisposition {
        if self.tab_preferences.switch_to_open {
            if let Some(open) = self.open_tab_for(&input) {
                return self.operation_activate(open);
            }
        }
        let Some((id, mut effects)) = self.open_tab_at(position) else {
            // Reaching the bounded item limit must not repurpose and navigate
            // the caller's existing active tab.
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        };
        effects.extend(self.items.navigate(id, &input));
        mutation_result(self.commit(effects))
    }

    pub(super) fn operation_open_link(
        &mut self,
        url: String,
        place: crate::LinkPlace,
    ) -> OperationDisposition {
        if !navigation::is_allowed_str(&url) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        // Both need the window the pages are in.
        if self.active_browser_page().is_some() && !self.browser_return_ready {
            self.browser_after_return = Some(Box::new(Command::OpenLink { url, place }));
            return self.operation_show_browser_page(None);
        }
        match place {
            crate::LinkPlace::Beside => self.open_link_beside(url),
            crate::LinkPlace::Private => self.open_link_private(url),
        }
    }

    /// A window with no page in front, or no side left, opens the link in a
    /// tab of its own.
    fn open_link_beside(&mut self, url: String) -> OperationDisposition {
        let page = self.windows.current().and_then(|window| {
            let tab = self.items.tab(window.active?)?;
            let free = tab.url.is_some()
                && tab.content == zephium_core::item::TabContent::Web
                && !self.profile_deletion_quarantines(window.profile)
                && self.pane_tree()?.tabs().len() < MAX_VISIBLE_PANES;
            free.then_some((window.active?, window.space))
        });
        let Some((page, space)) = page else {
            return self.open_url_in_new_tab_at(url, tabs::NewTabPosition::AfterCurrent);
        };
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let id = ItemId::generate();
        if !self.items.insert_tab(id, today) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        }
        self.remember_origin(id, Some(page));
        let roots = self.items.roots(today);
        let next = roots
            .iter()
            .position(|root| *root == page)
            .and_then(|at| roots.get(at + 1).copied())
            .filter(|next| *next != id);
        if let Some(next) = next {
            self.items.move_tab_to_root(id, today, Some(next));
        }
        let effects = self.items.navigate(id, &url);
        let mut native = self.commit(effects);
        let split = self.operation_split(id, Axis::Row);
        if self.pane_tree().is_some_and(|tree| tree.contains(id)) {
            return split;
        }
        let effects = self.focus_tab(id);
        native.merge(self.commit(effects));
        mutation_result(native)
    }

    fn open_link_private(&mut self, url: String) -> OperationDisposition {
        let starting = self.private.is_none();
        if !self.private_shown() {
            let entered = self.operation_enter_private();
            if !self.private_shown() {
                return entered;
            }
        }
        // A private window just started has an empty tab for it.
        match self.windows.current().and_then(|window| window.active) {
            Some(blank) if starting => self.operation_navigate(blank, url),
            _ => self.open_url_in_new_tab_at(url, self.tab_preferences.new_position),
        }
    }

    /// Opens an address in a new tab of the focused window without selecting
    /// it, as a modified click on a link does.
    /// Finds in the page in front. Moving to another page ends the search in
    /// the one before, so its highlights never linger out of sight.
    pub(super) fn find_in_page(
        &mut self,
        request: Option<zephium_core::ports::engine::FindRequest>,
    ) {
        let page = if self.active_browser_page().is_some() {
            self.work_pane_tab()
        } else {
            self.windows.current().and_then(|window| window.active)
        };
        let window = self.current_window_id();
        if let Some(previous) = self
            .find_targets
            .get(&window)
            .copied()
            .filter(|previous| Some(*previous) != page || request.is_none())
        {
            let _ = self.engine.find(previous, None);
            self.find_targets.remove(&window);
        }
        let Some(request) = request else {
            return;
        };
        let Some(page) = page else {
            self.emit(Projection::FindResult(zephium_ipc::FindResultView {
                query: request.query,
                matches: 0,
                active: None,
            }));
            return;
        };
        if self.engine.find(page, Some(request.clone()))
            != zephium_core::ports::engine::NativeDispatch::Rejected
        {
            self.find_targets.insert(window, page);
        } else {
            self.find_targets.remove(&window);
            self.emit(Projection::FindResult(zephium_ipc::FindResultView {
                query: request.query,
                matches: 0,
                active: None,
            }));
        }
    }

    /// Opens what another application handed over, each in its own tab and
    /// the last one in front, the way a clicked link opens elsewhere.
    pub(super) fn open_external(&mut self, urls: Vec<String>) {
        // Bootstrap drains the launch queue even when no links were supplied.
        // Returning to Browse here would hide the restored document in chrome.
        if urls.is_empty() {
            return;
        }
        let limit = zephium_core::navigation::MAX_EXTERNAL_TARGETS;
        if !self.bootstrapped {
            let room = limit.saturating_sub(self.pending_external.len());
            self.pending_external.extend(urls.into_iter().take(room));
            return;
        }
        let urls: Vec<String> = urls.into_iter().take(limit).collect();
        // Another application's link is not a private page: it opens with
        // the regular tabs, the way a private window leaves it to another.
        if self.private_shown() {
            let _ = self.operation_leave_private();
        }
        // A browser page in front hands the whole batch to Browse at once.
        if self.active_browser_page().is_some() && !self.browser_return_ready {
            self.browser_after_return = Some(Box::new(Command::OpenExternal(urls)));
            let _ = self.operation_show_browser_page(None);
            return;
        }
        let position = self
            .tab_preferences
            .external_position
            .unwrap_or(self.tab_preferences.new_position);
        let mut opened = false;
        for url in urls {
            if let Some(url) = zephium_core::navigation::external_target(&url) {
                let _ = self.open_url_in_new_tab_at(url.to_string(), position);
                opened = true;
            }
        }
        if opened {
            self.emit(Projection::ExternalTabsOpened);
        }
    }

    /// Opens the startup list. The tab launch put in front is the first
    /// page's, the rest follow it, and the first stays in front.
    pub(super) fn open_startup_pages(&mut self) {
        let mut pages = self.tab_preferences.startup_pages.clone().into_iter();
        let blank = self
            .windows
            .current()
            .and_then(|window| window.active)
            .filter(|id| self.items.tab(*id).is_some_and(|tab| tab.url.is_none()));
        let Some(first) = pages.next() else {
            return;
        };
        let front = match blank {
            Some(id) => {
                let effects = self.items.navigate(id, &first);
                let _ = self.commit(effects);
                Some(id)
            }
            None => {
                let _ = self.open_url_in_new_tab_at(first, tabs::NewTabPosition::End);
                self.windows.current().and_then(|window| window.active)
            }
        };
        for page in pages {
            let _ = self.open_url_in_new_tab_at(page, tabs::NewTabPosition::End);
        }
        if let Some(front) = front {
            let _ = self.operation_activate(front);
        }
    }

    pub(super) fn operation_open_url_background(&mut self, input: String) -> OperationDisposition {
        let Some(input) = self
            .search
            .shortcuts
            .resolve(&input, self.search.engine, &self.search.custom_url)
            .map(|url| url.to_string())
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        let Some((profile, space)) = self
            .windows
            .current()
            .map(|window| (window.profile, window.space))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let id = ItemId::generate();
        if self.profile_deletion_quarantines(profile)
            || !self.items.insert_tab(
                id,
                Placement::Space {
                    space,
                    section: SpaceSection::Today,
                },
            )
        {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        }
        self.remember_origin(id, self.windows.current().and_then(|window| window.active));
        let effects = self.items.navigate(id, &input);
        mutation_result(self.commit(effects))
    }

    pub(super) fn operation_activate(&mut self, id: ItemId) -> OperationDisposition {
        if let Some(elsewhere) = self.activate_where_it_is(id) {
            return elsewhere;
        }
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        self.keep_preview(id);
        let active = self.windows.current().and_then(|window| window.active);
        if active == Some(id)
            && self
                .items
                .tab(id)
                .is_some_and(|tab| tab.content != zephium_core::item::TabContent::Web)
        {
            self.touch(id);
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if self.active_browser_page().is_some()
            && !self.browser_return_ready
            && self.items.tab(id).is_some_and(|tab| {
                !matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
            })
        {
            self.browser_after_return = Some(Box::new(Command::Activate(id)));
            return self.operation_show_browser_page(None);
        }
        if self.items.tab(id).is_some_and(|tab| {
            matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
        }) {
            self.close_window_page();
        }
        let has_view = self.items.tab(id).is_some_and(TabState::has_view);
        let discard_closing = matches!(
            self.residency.discard_probes.get(&id),
            Some(PendingDiscardProbe::Closing { .. })
        );
        if active == Some(id) && has_view && !discard_closing {
            self.touch(id);
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let effects = self.focus_tab(id);
        let native = self.commit(effects);
        if discard_closing {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            )
        } else {
            mutation_result(native)
        }
    }

    pub(super) fn operation_close(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        // Closing the page under a quick look closes the look, which is what
        // the person sees.
        let id = self
            .preview
            .as_ref()
            .filter(|preview| preview.opener == id)
            .map_or(id, |preview| preview.tab);
        if self.is_lone_new_tab(id) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if !self.browser_return_ready
            && self
                .windows
                .current()
                .is_some_and(|window| window.active == Some(id))
            && self
                .items
                .tab(id)
                .is_some_and(|tab| tab.content != zephium_core::item::TabContent::Web)
        {
            self.browser_after_return = Some(Box::new(Command::Close(id)));
            return self.request_browser_return();
        }
        let discard_closing = matches!(
            self.residency.discard_probes.get(&id),
            Some(PendingDiscardProbe::Closing { .. })
        );
        let native = self.close(id);
        if discard_closing && !native.rejected {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            )
        } else {
            mutation_result(native)
        }
    }

    pub(super) fn operation_navigate(&mut self, id: ItemId, input: String) -> OperationDisposition {
        if self.active_browser_page().is_some()
            && !self.browser_return_ready
            && !self.work_pane_shows(id)
        {
            self.browser_after_return = Some(Box::new(
                if self.items.tab(id).is_some_and(|tab| {
                    matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
                }) {
                    Command::OpenUrl {
                        input,
                        new_tab: true,
                    }
                } else {
                    Command::Navigate { id, input }
                },
            ));
            return self.operation_show_browser_page(None);
        }

        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self
            .items
            .tab(id)
            .is_some_and(|tab| tab.content != zephium_core::item::TabContent::Web)
        {
            // The address field never turns a browser-owned or extension-owned
            // principal into an ordinary site. Navigate in a fresh web tab.
            return self.operation_open_url(input, true);
        }
        let Some(input) = self
            .search
            .shortcuts
            .resolve(&input, self.search.engine, &self.search.custom_url)
            .map(|url| url.to_string())
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        if let Some(context) = self.search.context.as_ref().filter(|context| {
            context.session_id.starts_with(&format!("newtab:{id}:"))
                || context.address_tab() == Some(Some(id.to_string().as_str()))
        }) {
            let session = context.session_id.clone();
            self.cancel_scoped_search(&session);
        }
        if let Some(PendingDiscardProbe::Closing {
            probe,
            recreate,
            deferred_navigation,
            reload_on_refusal,
            ..
        }) = self.residency.discard_probes.get_mut(&id)
        {
            *recreate = true;
            *deferred_navigation = Some(input);
            *reload_on_refusal = false;
            self.engine.cancel_discard(id, *probe);
            return operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            );
        }
        self.cancel_discard_probe(id);
        let effects = self.items.navigate(id, &input);
        if effects.is_empty() {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        self.cancel_page_permission_for_item(id);
        mutation_result(self.commit(effects))
    }

    pub(super) fn operation_reload(&mut self, id: ItemId) -> OperationDisposition {
        self.operation_reload_with(id, false)
    }

    fn operation_reload_with(&mut self, id: ItemId, ignoring_cache: bool) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self.recreate_after_inflight_discard(id) {
            if let Some(PendingDiscardProbe::Closing {
                reload_on_refusal,
                deferred_navigation,
                ..
            }) = self.residency.discard_probes.get_mut(&id)
            {
                *reload_on_refusal = true;
                *deferred_navigation = None;
            }
            return operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            );
        }
        self.cancel_discard_probe(id);
        self.cancel_page_permission_for_item(id);
        if !self.items.tab(id).is_some_and(TabState::has_view) {
            let effects = self.items.ensure_view(id);
            if effects.is_empty() {
                return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
            }
            return mutation_result(self.commit(effects));
        }
        let mut native = NativeWork::default();
        native.record(if ignoring_cache {
            self.engine.hard_reload(id)
        } else {
            self.engine.reload(id)
        });
        mutation_result(native)
    }

    pub(super) fn operation_history(&mut self, id: ItemId, forward: bool) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(tab) = self.items.tab(id) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        let available = if forward {
            tab.can_go_forward
        } else {
            tab.can_go_back
        };
        if !available || !tab.has_view() {
            return operation_result(OperationOutcome::NoOp, OperationReason::HistoryUnavailable);
        }
        if self.recreate_after_inflight_discard(id) {
            // Native back/forward history belongs to the controller that is
            // already closing and cannot be reconstructed by URL alone.
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::HistoryUnavailable,
            );
        }
        self.cancel_discard_probe(id);
        self.cancel_page_permission_for_item(id);
        let admission = if forward {
            self.engine.go_forward(id)
        } else {
            self.engine.go_back(id)
        };
        let mut native = NativeWork::default();
        native.record(admission);
        mutation_result(native)
    }

    pub(super) fn operation_split(&mut self, other: ItemId, axis: Axis) -> OperationDisposition {
        let Some((active, profile, space)) = self
            .windows
            .current()
            .and_then(|win| win.active.map(|active| (active, win.profile, win.space)))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if !self.item_in_scope(active, profile, space) || !self.item_in_scope(other, profile, space)
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if [active, other].into_iter().any(|id| {
            self.items.tab(id).is_some_and(|tab| {
                matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
            })
        }) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        if active == other {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let Some(mut tree) = self.pane_tree() else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        };
        if !self.pane_in_scope(&tree, profile, space) || tree.tabs().len() >= MAX_VISIBLE_PANES {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::LayoutUnavailable,
            );
        }
        if tree.contains(other) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let closing = [active, other].into_iter().any(|id| {
            matches!(
                self.residency.discard_probes.get(&id),
                Some(PendingDiscardProbe::Closing { .. })
            )
        });
        let effects = self.items.ensure_view(other);
        let mut native = self.apply(effects);
        if !self.items.tab(other).is_some_and(TabState::has_view) {
            // A synchronous create-dispatch refusal already rolled back the
            // optimistic view bit. Do not install a split whose new leaf can
            // never be represented by the native layout admitted below.
            return mutation_result(native);
        }
        self.touch(other);
        if !tree.split(active, other, axis, false) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if let Some(win) = self.windows.current_mut() {
            win.splits = Some(tree);
        }
        native.merge(self.commit(Vec::new()));
        if closing && !native.rejected {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            )
        } else {
            mutation_result(native)
        }
    }

    pub(super) fn operation_swap_split_pair(
        &mut self,
        first: ItemId,
        second: ItemId,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(first)
            || !self.item_in_focused_scope(second)
            || self.active_browser_page().is_some()
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let swapped = self
            .windows
            .current_mut()
            .and_then(|window| window.splits.as_mut())
            .is_some_and(|tree| tree.swap_pair(first, second));
        if !swapped {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        self.drop_divider();
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_toggle_clicked_split(
        &mut self,
        active: ItemId,
        other: ItemId,
    ) -> OperationDisposition {
        use zephium_core::item::TabContent;
        let Some(window) = self.windows.current() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if window.active != Some(active)
            || !self.item_in_focused_scope(active)
            || !self.item_in_focused_scope(other)
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if active == other
            || !self
                .items
                .tab(active)
                .is_some_and(|tab| tab.url.is_some() && tab.content == TabContent::Web)
            || !self
                .items
                .tab(other)
                .is_some_and(|tab| tab.content == TabContent::Web)
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        if let Some(tree) = window.splits.as_ref() {
            if !tree.contains(active) {
                // A retained split belonging to another active tab must not be replaced.
                return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
            }
            if tree.contains(other) {
                // Only a two-pane split can be separated by clicking its partner.
                return if tree.tabs().len() == 2 {
                    self.operation_unsplit()
                } else {
                    operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged)
                };
            }
        }
        self.operation_split(other, Axis::Row)
    }
    pub(super) fn operation_unsplit_from(&mut self, id: ItemId) -> OperationDisposition {
        if !self.item_in_focused_scope(id)
            || !self
                .windows
                .current()
                .and_then(|win| win.splits.as_ref())
                .is_some_and(|tree| tree.contains(id))
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        self.operation_unsplit()
    }

    pub(super) fn operation_unsplit(&mut self) -> OperationDisposition {
        let Some(win) = self.windows.current_mut() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if win.splits.take().is_none() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        self.drop_divider();
        mutation_result(self.commit(Vec::new()))
    }

    pub(super) fn operation_drop_tab(
        &mut self,
        id: ItemId,
        x: f64,
        y: f64,
    ) -> OperationDisposition {
        if !self.item_in_focused_scope(id) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(window) = self.windows.current().map(|window| window.id) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let Some(drop) = self.resolve_drop(x, y) else {
            // Away from a pane's edge the tab asks for a window of its own.
            let _ = self.engine.set_drop_indicator(window, None);
            return self.operation_new_window(Some(id));
        };
        let result = self.apply_drop(drop.tab, id, drop.edge);
        let _ = self.engine.set_drop_indicator(window, None);
        result
    }

    pub(super) fn operation_divider_release(
        &mut self,
        final_pointer: Option<(f64, f64)>,
    ) -> OperationDisposition {
        if self.divider.is_none() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if let Some((x, y)) = final_pointer {
            self.divider_drag(x, y);
        }
        if !self.commit_divider() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        self.schedule_persist();
        operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
    }

    pub(super) fn operation_set_app_setting(
        &mut self,
        key: String,
        value: String,
    ) -> OperationDisposition {
        if !zephium_core::preferences::value_allowed(&key, &value) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        #[cfg(feature = "work-planning")]
        if key == "work.screenshots" {
            let Some(change) = crate::work_screenshots::begin_preference(value == "true") else {
                return operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::StoreConflict,
                );
            };
            return self.operation_set_work_screenshots(change);
        }
        let value = if key == "search.shortcuts" && !value.is_empty() {
            let Some(filtered) = zephium_core::search::ShortcutRegistry::from_setting(&value)
                .and_then(|registry| registry.to_setting())
            else {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
            };
            filtered
        } else {
            value
        };
        if !self.store.set_app_setting(key.clone(), value.clone()) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::StoreAdmissionRejected,
            );
        }
        if key == "search.shortcuts" {
            self.search.shortcuts =
                zephium_core::search::ShortcutRegistry::from_setting(&value).unwrap_or_default();
            self.search.pending = None;
            self.search.context = None;
            self.search.results.clear();
        }
        if key == "search.custom-url" {
            self.search.custom_url = value.clone();
        }
        if key == "search.engine" {
            self.search.engine =
                zephium_core::search::SearchEngine::from_id(&value).unwrap_or_default();
        }
        if key == "search.history" {
            self.search.include_history = value == "true";
        }
        self.tab_preferences.apply(&key, &value);
        if self.proxy.apply(&key, &value) {
            let server = self.proxy.server();
            let enabled = server.is_some();
            self.engine.set_proxy(server);
            self.proxy.report();
            if enabled {
                self.stop_network_favicon_probes();
            }
        }
        if key == "tabs.automatic-pip" && value == "false" {
            self.close_video_opened_by_itself();
        }
        self.apply_time_setting(&key, &value);
        self.apply_performance_setting(&key, &value);
        self.apply_zoom_setting(&key, &value);
        // This projection is downstream of truthful store-queue admission.
        // The desktop composition root applies native theme state from this
        // signal, never optimistically from the IPC request itself.
        let command = if key == "appearance" {
            format!("theme.{value}")
        } else {
            format!("preference.{key}={value}")
        };
        self.emit(Projection::UiCommand(command));
        if value == "false" {
            // A feature switched off takes its page away in every window.
            let showing: Vec<WindowId> = self
                .browser_page
                .iter()
                .filter(|(_, page)| {
                    page.feature()
                        .is_some_and(|feature| key.strip_suffix(".enabled") == Some(feature))
                })
                .map(|(window, _)| *window)
                .collect();
            for window in showing {
                if let Some(acting) = self.windows.act_for(window) {
                    let _ = self.operation_show_browser_page(None);
                    self.windows.restore(acting);
                }
            }
        }
        operation_result(
            OperationOutcome::Deferred,
            OperationReason::StoreWorkPending,
        )
    }

    pub(super) fn operation_set_performance_mode(
        &mut self,
        memory: String,
        after: String,
        custom: Option<String>,
    ) -> OperationDisposition {
        if !zephium_core::preferences::value_allowed("performance.memory", &memory)
            || !zephium_core::preferences::value_allowed("performance.after", &after)
            || custom.as_deref().is_some_and(|value| {
                !zephium_core::preferences::value_allowed("performance.custom", value)
            })
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        // One atomic store group: admission either queues the whole group
        // or nothing, and durability lands every key in one transaction.
        let mut group = vec![
            ("performance.memory".to_owned(), memory.clone()),
            ("performance.after".to_owned(), after.clone()),
        ];
        if let Some(custom) = &custom {
            group.push(("performance.custom".to_owned(), custom.clone()));
        }
        if !self.store.set_app_settings_atomic(group) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::StoreAdmissionRejected,
            );
        }
        if let Some(custom) = &custom {
            self.residency.apply_setting("performance.custom", custom);
            self.tab_preferences.apply("performance.custom", custom);
        }
        self.tab_preferences.apply("performance.memory", &memory);
        self.tab_preferences.apply("performance.after", &after);
        // Every half applies before the single maintenance pass below, so
        // live policy never observes a mixed pair even transiently.
        self.apply_performance_mode(&memory, &after);
        self.emit(Projection::UiCommand(format!(
            "preference.performance.memory={memory}"
        )));
        self.emit(Projection::UiCommand(format!(
            "preference.performance.after={after}"
        )));
        if let Some(custom) = &custom {
            self.emit(Projection::UiCommand(format!(
                "preference.performance.custom={custom}"
            )));
        }
        operation_result(
            OperationOutcome::Deferred,
            OperationReason::StoreWorkPending,
        )
    }

    #[cfg(feature = "work-planning")]
    pub(super) fn operation_set_work_screenshots(
        &mut self,
        change: crate::work_screenshots::PreferenceChange,
    ) -> OperationDisposition {
        let confirmed = change.persist(self.store.as_ref());
        self.emit(Projection::UiCommand(format!(
            "preference.work.screenshots={}",
            change.effective()
        )));
        if confirmed {
            operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
        } else {
            operation_result(
                OperationOutcome::Rejected,
                OperationReason::StoreOutcomeUnknown,
            )
        }
    }

    pub(super) fn operation_run_command(&mut self, id: &str) -> OperationDisposition {
        // A shortcut means the page in front. Work's pane tab inside Work; a
        // window page such as Settings or History stands over the active tab,
        // so it has no tab to act on; otherwise the active tab, including a
        // browser-owned one like Extensions.
        let window_page = self
            .windows
            .current()
            .and_then(|window| self.browser_page.get(&window.id).copied());
        let in_work = window_page == Some(crate::BrowserPage::Work);
        let active = match window_page {
            Some(crate::BrowserPage::Work) => self.work_pane_tab(),
            Some(_) => None,
            None => self.windows.current().and_then(|window| window.active),
        };
        match id {
            "tab.new" => self.operation_open(),
            "window.new" => self.operation_new_window(None),
            "window.newPrivate" => self.operation_enter_private(),
            "window.closePrivate" => self.operation_close_private(),
            "window.togglePrivate" => self.operation_toggle_private(),
            "window.showRegular" => self.operation_show_regular(),
            "window.showPrivate" => self.operation_show_private(),
            "tab.close" if in_work => self.operation_work_pane_hide(),
            "tab.close" if window_page.is_some() => self.operation_show_browser_page(None),
            "tab.close" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_close(id),
            ),
            "work.pane.close" => self.operation_work_pane_hide(),
            "work.pane.openInBrowse" => active.filter(|_| in_work).map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged),
                |id| self.operation_activate(id),
            ),
            "tab.reopen" => self.operation_reopen_closed_tab(None),
            _ if id.starts_with("tab.reopen=") => {
                match zephium_core::ids::ClosedSessionId::parse(&id["tab.reopen=".len()..]) {
                    Some(named) => self.operation_reopen_closed_tab(Some(named)),
                    None => {
                        operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput)
                    }
                }
            }
            "tab.recent.next" => self.operation_recent_tab(false),
            "tab.recent.previous" => self.operation_recent_tab(true),
            "tab.next" | "tab.below" => self.operation_cycle_tab(1),
            "tab.previous" | "tab.above" => self.operation_cycle_tab(-1),
            "nav.back" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_history(id, false),
            ),
            "nav.forward" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_history(id, true),
            ),
            "nav.reload" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_reload(id),
            ),
            "nav.hardReload" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| self.operation_reload_with(id, true),
            ),
            "nav.home" => match (active, self.tab_preferences.home.clone()) {
                (Some(id), Some(home)) => self.operation_navigate(id, home),
                (None, Some(home)) => {
                    let position = self.tab_preferences.new_position;
                    self.open_url_in_new_tab_at(home, position)
                }
                (_, None) => self.operation_open(),
            },
            "nav.stop" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| {
                    let mut native = NativeWork::default();
                    native.record(self.engine.stop(id));
                    mutation_result(native)
                },
            ),
            "space.next" => self.operation_space(crate::SpaceCommand::Step(1)),
            "space.previous" => self.operation_space(crate::SpaceCommand::Step(-1)),
            "profile.next" => self.operation_step_profile(true),
            "profile.previous" => self.operation_step_profile(false),
            id if id.starts_with("space.select.") => id["space.select.".len()..]
                .parse::<usize>()
                .ok()
                .filter(|position| (1..=9).contains(position))
                .map_or_else(
                    || {
                        operation_result(
                            OperationOutcome::Rejected,
                            OperationReason::UnsupportedCommand,
                        )
                    },
                    |position| self.operation_select_space(position),
                ),
            "tab.select.last" => self.operation_select_tab(None),
            id if id.starts_with("tab.select.") => id["tab.select.".len()..]
                .parse::<usize>()
                .ok()
                .filter(|position| (1..=8).contains(position))
                .map_or_else(
                    || {
                        operation_result(
                            OperationOutcome::Rejected,
                            OperationReason::UnsupportedCommand,
                        )
                    },
                    |position| self.operation_select_tab(Some(position)),
                ),
            "bookmark.add" => self.operation_bookmark_page(None),
            "page.print" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| {
                    let mut native = NativeWork::default();
                    native.record(self.engine.print(id));
                    mutation_result(native)
                },
            ),
            "page.viewSource" => self.operation_view_source(),
            "page.save" => self.operation_save_page(),
            "page.autofillPassword" => self.operation_autofill_password(),
            "page.devtools" => active.map_or_else(
                || operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow),
                |id| {
                    let mut native = NativeWork::default();
                    native.record(self.engine.open_devtools(id));
                    mutation_result(native)
                },
            ),
            "zoom.in" => self.operation_adjust_zoom(ZoomStep::In),
            "zoom.out" => self.operation_adjust_zoom(ZoomStep::Out),
            "zoom.reset" => self.operation_adjust_zoom(ZoomStep::Reset),
            "url.focus" => {
                self.emit(Projection::UiCommand("url.focus".into()));
                operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
            }
            _ => operation_result(
                OperationOutcome::Rejected,
                OperationReason::UnsupportedCommand,
            ),
        }
    }

    /// Reopens the newest closed tab of the focused profile, or the one named,
    /// in the space it came from. Nothing to restore is a no-op, not a
    /// failure.
    pub(super) fn operation_reopen_closed_tab(
        &mut self,
        named: Option<zephium_core::ids::ClosedSessionId>,
    ) -> OperationDisposition {
        if self.active_browser_page().is_some() {
            let command =
                named.map_or_else(|| "tab.reopen".into(), |id| format!("tab.reopen={id}"));
            self.browser_after_return = Some(Box::new(Command::Run(command)));
            return self.operation_show_browser_page(None);
        }
        let Some(profile) = self.windows.current().map(|window| window.profile) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        match self.restore_recently_closed_tab(profile, named) {
            Some((_, native)) => mutation_result(native),
            None => operation_result(OperationOutcome::NoOp, OperationReason::MutationApplied),
        }
    }

    fn operation_cycle_tab(&mut self, step: isize) -> OperationDisposition {
        let Some(win) = self.windows.current() else {
            return operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow);
        };
        let Some(active) = win.active else {
            return operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow);
        };
        let tabs = self.keyboard_tabs(win.space);
        let Some(position) = tabs.iter().position(|id| *id == active) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        if tabs.len() < 2 {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let next = (position as isize + step).rem_euclid(tabs.len() as isize) as usize;
        self.operation_activate(tabs[next])
    }

    /// Selects by sidebar position, counting from one. `None` is the last tab,
    /// however many there are.
    fn operation_select_tab(&mut self, position: Option<usize>) -> OperationDisposition {
        let Some(win) = self.windows.current() else {
            return operation_result(OperationOutcome::NoOp, OperationReason::NoFocusedWindow);
        };
        let tabs = self.keyboard_tabs(win.space);
        let target = match position {
            Some(position) => position.checked_sub(1).and_then(|index| tabs.get(index)),
            None => tabs.last(),
        };
        match target {
            Some(id) if win.active != Some(*id) => self.operation_activate(*id),
            _ => operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged),
        }
    }
}
