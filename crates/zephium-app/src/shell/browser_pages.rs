//! Browser-owned pages borrow chrome's full-window presentation, never a page bridge.
use super::*;
use zephium_core::windows::FIRST_WINDOW;

pub(super) struct PendingBrowserReturn {
    revision: u64,
    window: WindowId,
    items: ItemsState,
    splits: Option<Pane>,
}

fn restored_tab_matches_snapshot(old: &TabView, tab: &TabState) -> bool {
    let same_owner = matches!(
        (old.content, tab.content),
        (
            zephium_ipc::TabContentView::Web,
            zephium_core::item::TabContent::Web
        ) | (
            zephium_ipc::TabContentView::Settings,
            zephium_core::item::TabContent::BrowserOwned(
                zephium_core::item::BrowserOwnedTab::Settings
            )
        ) | (
            zephium_ipc::TabContentView::Extensions,
            zephium_core::item::TabContent::BrowserOwned(
                zephium_core::item::BrowserOwnedTab::Extensions
            )
        ) | (
            zephium_ipc::TabContentView::Source,
            zephium_core::item::TabContent::BrowserOwned(
                zephium_core::item::BrowserOwnedTab::Source
            )
        ) | (
            zephium_ipc::TabContentView::LocalFile,
            zephium_core::item::TabContent::BrowserOwned(
                zephium_core::item::BrowserOwnedTab::LocalFile
            )
        ) | (
            zephium_ipc::TabContentView::ExtensionOwned,
            zephium_core::item::TabContent::ExtensionOwned
        )
    );
    // A title is presentation: a page may retitle itself (an unread count)
    // while chrome acknowledges the tab graph, and its delta follows.
    same_owner && tab.url.as_ref().map(url::Url::as_str) == old.url.as_deref()
}

impl Shell {
    /// Puts away the Settings or History page standing in the acting window.
    pub(super) fn close_window_page(&mut self) {
        if let Some(window) = self.windows.current().map(|window| window.id) {
            self.browser_page.remove(&window);
        }
    }

    pub(super) fn active_browser_page(&self) -> Option<crate::BrowserPage> {
        let window = self.windows.current()?.id;
        self.browser_page.get(&window).copied().or_else(|| {
            self.windows
                .current()
                .and_then(|focused| focused.active)
                .and_then(|id| self.items.tab(id))
                .and_then(|tab| match tab.content {
                    zephium_core::item::TabContent::BrowserOwned(
                        zephium_core::item::BrowserOwnedTab::Settings,
                    ) => Some(crate::BrowserPage::Settings),
                    zephium_core::item::TabContent::BrowserOwned(
                        zephium_core::item::BrowserOwnedTab::Extensions,
                    ) => Some(crate::BrowserPage::Extensions),
                    zephium_core::item::TabContent::BrowserOwned(
                        zephium_core::item::BrowserOwnedTab::Source,
                    ) => Some(crate::BrowserPage::Source),
                    zephium_core::item::TabContent::BrowserOwned(
                        zephium_core::item::BrowserOwnedTab::LocalFile,
                    ) => Some(crate::BrowserPage::LocalFile),
                    zephium_core::item::TabContent::Web
                    | zephium_core::item::TabContent::ExtensionOwned => None,
                })
        })
    }

    pub(super) fn project_browser_page(&mut self) {
        self.browser_page_projected = self
            .windows
            .current()
            .map(|window| (window.id, self.active_browser_page()));
        let id = self
            .active_browser_page()
            .map_or("browser.return", crate::BrowserPage::command_id);
        self.emit(Projection::UiCommand(id.into()));
    }

    pub(super) fn project_browser_page_if_changed(&mut self) {
        let current = self
            .windows
            .current()
            .map(|window| (window.id, self.active_browser_page()));
        if current != self.browser_page_projected {
            self.project_browser_page();
        }
    }

    fn open_extensions_tab(&mut self) -> OperationDisposition {
        let page = zephium_core::item::BrowserOwnedTab::Extensions;
        let Some((profile, space)) = self
            .windows
            .current()
            .map(|window| (window.profile, window.space))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if self.profile_deletion_quarantines(profile) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let existing = [SpaceSection::Pinned, SpaceSection::Today]
            .into_iter()
            .flat_map(|section| {
                self.items
                    .roots(Placement::Space { space, section })
                    .iter()
                    .copied()
            })
            .find(|id| {
                self.tab_elsewhere(*id).is_none()
                    && self.items.tab(*id).is_some_and(|tab| {
                        tab.content == zephium_core::item::TabContent::BrowserOwned(page)
                    })
            });
        let previous_active = self.windows.current().and_then(|window| window.active);
        let previous_page = self.browser_page.clone();
        let previous_recent = self.residency.recent.clone();
        let created = existing.is_none();
        let id = if let Some(id) = existing {
            id
        } else {
            let id = ItemId::generate();
            if !self.items.insert_browser_tab(
                id,
                Placement::Space {
                    space,
                    section: SpaceSection::Today,
                },
                page,
            ) {
                return operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::ItemLimitReached,
                );
            }
            id
        };
        self.close_window_page();
        self.drop_browser_return();
        let effects = self.focus_tab(id);
        let native = self.commit(effects);
        if native.rejected {
            if created {
                let _ = self.items.remove(id);
            } else {
                self.items.set_lifecycle(id, Lifecycle::Inactive);
            }
            if let Some(window) = self.windows.current_mut() {
                window.active = previous_active;
            }
            if let Some(previous) = previous_active {
                self.items.set_lifecycle(previous, Lifecycle::Active);
            }
            self.residency.recent = previous_recent;
            self.browser_page = previous_page;
            self.schedule_persist();
            self.project_items();
            self.project_browser_page();
        }
        mutation_result(native)
    }

    pub(super) fn operation_show_browser_page(
        &mut self,
        page: Option<crate::BrowserPage>,
    ) -> OperationDisposition {
        if page
            .and_then(crate::BrowserPage::feature)
            .is_some_and(|feature| {
                !zephium_core::preferences::feature_enabled(
                    |key| self.store.app_setting(key),
                    feature,
                )
            })
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::FeatureDisabled);
        }
        if let Some(crate::BrowserPage::Extensions) = page {
            return self.open_extensions_tab();
        }
        // A source tab brings its own page; nothing opens it by name.
        if matches!(
            page,
            Some(crate::BrowserPage::Source | crate::BrowserPage::LocalFile)
        ) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::UnsupportedCommand,
            );
        }
        let Some(window) = self.windows.current().map(|window| window.id) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        // Work's native surfaces live in the first window.
        if page == Some(crate::BrowserPage::Work) && window != FIRST_WINDOW {
            self.windows.set_front(FIRST_WINDOW);
            let Some(acting) = self.windows.act_for(FIRST_WINDOW) else {
                return operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::NoFocusedWindow,
                );
            };
            self.emit(Projection::RaiseWindow);
            let result = self.operation_show_browser_page(page);
            self.windows.restore(acting);
            return result;
        }
        if page.is_none() && self.active_browser_page().is_some() {
            if !self.browser_page.contains_key(&window)
                && self
                    .windows
                    .current()
                    .and_then(|window| window.active)
                    .and_then(|id| self.items.tab(id))
                    .is_some_and(|tab| {
                        matches!(tab.content, zephium_core::item::TabContent::BrowserOwned(_))
                    })
            {
                let fallback = self
                    .residency
                    .recent
                    .iter()
                    .rev()
                    .copied()
                    .find(|id| {
                        self.item_in_focused_scope(*id)
                            && self.items.tab(*id).is_some_and(|tab| {
                                !matches!(
                                    tab.content,
                                    zephium_core::item::TabContent::BrowserOwned(_)
                                )
                            })
                    })
                    .or_else(|| {
                        self.windows.current().and_then(|window| {
                            [SpaceSection::Today, SpaceSection::Pinned]
                                .into_iter()
                                .flat_map(|section| {
                                    self.items
                                        .roots(Placement::Space {
                                            space: window.space,
                                            section,
                                        })
                                        .iter()
                                        .copied()
                                })
                                .find(|id| {
                                    self.items.tab(*id).is_some_and(|tab| {
                                        tab.content == zephium_core::item::TabContent::Web
                                    })
                                })
                        })
                    });
                if self.browser_after_return.is_none() {
                    self.browser_after_return =
                        Some(Box::new(fallback.map_or(Command::Open, Command::Activate)));
                }
            }
            return self.request_browser_return();
        }
        self.drop_browser_return();
        let previous = self.browser_page.clone();
        match page {
            Some(page) => self.browser_page.insert(window, page),
            None => self.browser_page.remove(&window),
        };
        self.cancel_page_permission_if_not_foreground();
        self.drop_divider();
        if page != Some(crate::BrowserPage::Work) {
            self.retire_work_pane();
        }
        if self.relayout() != NativeDispatch::Scheduled {
            self.browser_page = previous;
            let _ = self.relayout();
            return operation_result(
                OperationOutcome::NativeAdmissionFailed,
                OperationReason::NativeDispatchRejected,
            );
        }
        self.project_browser_page();
        // NativeDispatch is scheduling admission, not proof of completed native geometry.
        operation_result(
            OperationOutcome::Deferred,
            OperationReason::NativeWorkPending,
        )
    }
    pub(super) fn request_browser_return(&mut self) -> OperationDisposition {
        if self.browser_return.is_some() {
            return operation_result(
                OperationOutcome::Deferred,
                OperationReason::NativeWorkPending,
            );
        }

        let Some(items) = self.items_snapshot() else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        // Chrome is handed this snapshot outside the ordinary projection.
        self.forget_offered_items();
        let Some((window, splits)) = self.windows.current().map(|w| (w.id, w.splits.clone()))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let Some(revision) = self.browser_return_revision.checked_add(1) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        self.browser_return_revision = revision;
        // The pane's page must leave the native stage before Browse chrome is
        // restored underneath it.
        if self.retire_work_pane() {
            let _ = self.relayout();
        }
        self.browser_return = Some(PendingBrowserReturn {
            revision,
            window,
            items: items.clone(),
            splits,
        });
        let callback = self.self_queue.as_ref().map(|queue| CallbackHandle {
            queue: Arc::downgrade(&queue.inner),
        });
        let dispatch = self.chrome.restore_browser_chrome(
            window,
            revision,
            items,
            Box::new(move |applied| {
                if let Some(callback) = callback {
                    let _ = callback.dispatch(Command::BrowserChromeRestored { revision, applied });
                }
            }),
        );
        match dispatch {
            ChromePresentationDispatch::Applied => self.browser_chrome_restored(revision, true),
            ChromePresentationDispatch::Rejected => self.browser_chrome_restored(revision, false),
            ChromePresentationDispatch::Scheduled => {}
        }
        operation_result(
            OperationOutcome::Deferred,
            OperationReason::NativeWorkPending,
        )
    }

    /// Another page comes up instead. The chrome was already asked to drop its
    /// page, so its answer has to be followed by the new page's name.
    pub(super) fn drop_browser_return(&mut self) {
        if let Some(pending) = self.browser_return.take() {
            self.browser_return_dropped = Some((pending.revision, pending.window));
        }
        self.browser_after_return = None;
    }

    pub(super) fn browser_chrome_restored(&mut self, revision: u64, applied: bool) {
        if let Some((_, window)) = self
            .browser_return_dropped
            .take_if(|(dropped, _)| *dropped == revision)
        {
            if let Some(acting) = self.windows.act_for(window) {
                self.project_browser_page();
                self.windows.restore(acting);
            }
            return;
        }
        // The answer comes without a window; it is the one that asked.
        let acting = self
            .browser_return
            .as_ref()
            .filter(|pending| pending.revision == revision)
            .and_then(|pending| self.windows.act_for(pending.window));
        self.finish_browser_return(revision, applied);
        if let Some(acting) = acting {
            self.windows.restore(acting);
        }
    }

    fn finish_browser_return(&mut self, revision: u64, applied: bool) {
        let Some(PendingBrowserReturn {
            revision: expected,
            window,
            items,
            splits,
        }) = self.browser_return.as_ref()
        else {
            return;
        };
        if *expected != revision {
            return;
        }
        let exact = self.windows.current().is_some_and(|current| {
            current.id == *window
                && current.active.map(|id| id.to_string()) == items.active
                && Some(current.space.to_string()) == items.active_space_id
                && items
                    .profile
                    .as_ref()
                    .is_some_and(|profile| profile.id == current.profile.to_string())
                && items.tabs.iter().all(|old| {
                    ItemId::parse(&old.id)
                        .and_then(|id| self.items.tab(id))
                        .is_some_and(|tab| restored_tab_matches_snapshot(old, tab))
                })
                // Compare native state with its native snapshot. The public
                // projection intentionally omits retained single-leaf trees.
                && &current.splits == splits
        });
        self.browser_return = None;
        if !applied || !exact {
            crate::diagnostic!(
                "browser: return to Browse refused (chrome applied={applied}, snapshot exact={exact})"
            );
            self.browser_after_return = None;
            self.project_browser_page();
            self.emit(Projection::UiCommand("browser.return-failed".into()));
            return;
        }
        let previous = self.browser_page.clone();
        self.close_window_page();
        // The chrome dropped its page with the return. The tab that comes next
        // may be another page of the same kind, which has to be named again.
        self.browser_page_projected = None;
        // The page the browser page covered comes back into view rather
        // than reappearing in a single frame.
        if let Some(window) = self.windows.current().map(|window| window.id) {
            let _ = self.engine.hint_stage_motion(window, StageMotion::Arrive);
        }
        let next = self.browser_after_return.take();
        // A command that follows decides what the window shows: laying out the
        // page left behind first would bring it into view for a frame, and
        // under a new tab it could stay there.
        self.browser_return_hidden = next.is_some();
        let scheduled = self.relayout() == NativeDispatch::Scheduled;
        self.browser_return_hidden = false;
        if !scheduled {
            self.browser_page = previous;
            let _ = self.relayout();
            self.project_browser_page();
            self.emit(Projection::UiCommand("browser.return-failed".into()));
        } else if let Some(next) = next {
            self.browser_return_ready = true;
            self.handle(*next);
            self.browser_return_ready = false;
            let _ = self.relayout();
            self.project_browser_page_if_changed();
        } else {
            self.project_browser_page();
        }
    }
}
