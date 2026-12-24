use super::*;

/// The record as it must persist once its published file is gone: terminal
/// `Deleted`, one revision on, no stale error.
fn deleted_record(record: &DownloadRecord) -> Option<DownloadRecord> {
    if record.state != DownloadState::Completed {
        return None;
    }
    let mut deleted = record.clone();
    deleted.state = DownloadState::Deleted;
    deleted.error = None;
    deleted.revision = record.revision.checked_add(1)?;
    Some(deleted)
}

/// Whether the published leaf itself is confirmed absent. A broken symlink
/// still occupies the leaf (`symlink_metadata` sees it), so only a truly
/// missing file counts — a present-but-substituted file never takes this
/// path. `NotFound` alone is not proof: it also answers when the parent
/// volume is gone (a disconnected external or network drive), and then the
/// file may still exist. Only when the parent directory itself resolves do
/// we call the leaf gone; any other failure (denied, unreachable parent)
/// leaves the record alone for a later, explicit error.
fn already_gone(path: &std::path::Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => false,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty());
            match parent {
                Some(parent) => std::fs::metadata(parent).is_ok_and(|meta| meta.is_dir()),
                // A bare leaf name lives in the current directory, which the
                // process is by construction standing in; a missing leaf
                // there is genuinely gone.
                None => true,
            }
        }
        Err(_) => false,
    }
}

impl Downloads {
    fn project_actions(&self, entries: &mut [DownloadView], partition: Partition) {
        for entry in entries {
            entry.can_retry = matches!(
                entry.state,
                DownloadState::Failed | DownloadState::Interrupted | DownloadState::Cancelled
            ) && self.source_of(partition.profile(), &entry.id).is_some();
            if matches!(
                entry.state,
                DownloadState::Receiving | DownloadState::Paused
            ) {
                entry.can_toggle_transfer = DownloadId::parse(&entry.id)
                    .is_some_and(|id| self.transfer_enabled(partition, id, entry.state));
            }
            if entry.state == DownloadState::Pending {
                entry.waiting = DownloadId::parse(&entry.id).and_then(|id| {
                    let active = self.active.borrow();
                    let transfer = active.get(&id)?;
                    if transfer.partition != partition || transfer.cancelling {
                        return None;
                    }
                    if Self::waits_for_site(transfer) {
                        Some(DownloadWaiting::SitePermission)
                    } else if transfer.picker_preferences.is_some() {
                        Some(DownloadWaiting::Destination)
                    } else if Self::has_site_hold(transfer) {
                        // Preferences are still loading on the way to the
                        // site card; that is the wait the person will see.
                        Some(DownloadWaiting::SitePermission)
                    } else {
                        Some(DownloadWaiting::Destination)
                    }
                });
            }
        }
    }

    pub(crate) fn call(
        self: &Rc<Self>,
        partition: Partition,
        call: DownloadCall,
        done: DownloadCompletion,
    ) {
        if self.stopping.get()
            || self.retired.borrow().contains(&partition.profile())
            || !call.validate()
        {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Unavailable,
            });
            return;
        }
        self.ensure_recovery(partition);
        if matches!(call, DownloadCall::RetryCleanup) {
            self.schedule_recovery(partition.profile());
            done.finish(DownloadResponse::Accepted);
            return;
        }
        if matches!(call, DownloadCall::Updates) {
            let mut records: Vec<_> = self
                .recent
                .borrow()
                .iter()
                .filter(|(owner, _)| owner.profile() == partition.profile())
                .map(|(_, record)| record.view())
                .collect();
            records.extend(
                self.active
                    .borrow()
                    .values()
                    .filter(|transfer| transfer.partition.profile() == partition.profile())
                    .map(|transfer| transfer.record.view()),
            );
            self.project_actions(&mut records, partition);
            let removed = self
                .forgotten
                .borrow()
                .iter()
                .filter(|(owner, _)| *owner == partition.profile())
                .map(|(_, id)| id.to_string())
                .collect();
            done.finish(DownloadResponse::Updates {
                entries: records,
                removed,
                cleanup: self.cleanup_status(partition.profile()),
            });
            return;
        }
        if let DownloadCall::Retry { id } = &call {
            done.finish(match self.source_of(partition.profile(), id) {
                Some(url) => DownloadResponse::Reopen { url },
                None => DownloadResponse::Error {
                    error: DownloadError::Unavailable,
                },
            });
            return;
        }
        if self.calls.borrow().len() >= MAX_UI_CALLS {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Capacity,
            });
            return;
        }
        if let DownloadCall::Cancel { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let can_cancel = self.active.borrow().get(&id).is_some_and(|transfer| {
                transfer.partition.profile() == partition.profile()
                    && !transfer.record.state.terminal()
                    && transfer.record.state != DownloadState::Finalizing
            });
            if can_cancel {
                self.cancel(id, None);
                done.finish(DownloadResponse::Accepted);
            } else {
                done.finish(DownloadResponse::Error {
                    error: DownloadError::Invalid,
                });
            }
            return;
        }
        if let DownloadCall::Keep { id } | DownloadCall::Discard { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let result = if matches!(call, DownloadCall::Keep { .. }) {
                self.keep(partition, id)
            } else {
                self.discard(partition, id)
            };
            done.finish(match result {
                Ok(()) => DownloadResponse::Accepted,
                Err(error) => DownloadResponse::Error { error },
            });
            return;
        }
        if let DownloadCall::Pause { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let result = self.user_pause(partition, id);
            done.finish(match result {
                Ok(()) => DownloadResponse::Accepted,
                Err(error) => DownloadResponse::Error { error },
            });
            return;
        }
        if let DownloadCall::Resume { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let result = self.resume(partition, id);
            done.finish(match result {
                Ok(()) => DownloadResponse::Accepted,
                Err(error) => DownloadResponse::Error { error },
            });
            return;
        }
        let token = self.next_call.get();
        let Some(next) = token.checked_add(1) else {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Capacity,
            });
            return;
        };
        self.next_call.set(next);
        self.calls.borrow_mut().insert(
            token,
            UiCall {
                partition,
                call: call.clone(),
                done,
            },
        );
        self.ensure_timer();
        let private = matches!(partition, Partition::Ephemeral(_));
        match call {
            DownloadCall::List {
                before,
                limit,
                filter,
            } => {
                if private {
                    self.ui_reply(token, DownloadStoreReply::Page(Vec::new()));
                } else {
                    self.ui_store(
                        token,
                        partition,
                        DownloadStoreCall::List {
                            before: before.and_then(|id| DownloadId::parse(&id)),
                            limit,
                            filter,
                            session: self.session,
                            active: self
                                .active
                                .borrow()
                                .iter()
                                .filter(|(_, transfer)| {
                                    transfer.partition.profile() == partition.profile()
                                })
                                .map(|(id, _)| *id)
                                .collect(),
                        },
                    );
                }
            }
            DownloadCall::SetAskDestination { enabled } => {
                if let Some(request) = self.calls.borrow_mut().get_mut(&token) {
                    request.call = DownloadCall::Preferences;
                }
                if private {
                    let mut preferences = self
                        .preferences
                        .borrow()
                        .get(&partition.profile())
                        .cloned()
                        .unwrap_or_default();
                    preferences.ask_destination = enabled;
                    self.ui_reply(token, DownloadStoreReply::Preferences(preferences));
                } else {
                    self.ui_store(
                        token,
                        partition,
                        DownloadStoreCall::SetPreferences(
                            DownloadPreferenceChange::AskDestination(enabled),
                        ),
                    );
                }
            }
            DownloadCall::SetWarnDangerousTypes { enabled } => {
                if let Some(request) = self.calls.borrow_mut().get_mut(&token) {
                    request.call = DownloadCall::Preferences;
                }
                if private {
                    // A private profile's warning choice stays in memory,
                    // keyed by its own profile id; nothing is written to
                    // the regular profile's record.
                    let mut preferences = self
                        .preferences
                        .borrow()
                        .get(&partition.profile())
                        .cloned()
                        .unwrap_or_default();
                    preferences.warn_dangerous_types = enabled;
                    self.ui_reply(token, DownloadStoreReply::Preferences(preferences));
                } else {
                    self.ui_store(
                        token,
                        partition,
                        DownloadStoreCall::SetPreferences(
                            DownloadPreferenceChange::WarnDangerousTypes(enabled),
                        ),
                    );
                }
            }
            DownloadCall::SetSortIntoFolders { enabled } => {
                if let Some(request) = self.calls.borrow_mut().get_mut(&token) {
                    request.call = DownloadCall::Preferences;
                }
                if private {
                    // A private profile's folder choice stays in memory,
                    // keyed by its own profile id; nothing is written to
                    // the regular profile's record.
                    let mut preferences = self
                        .preferences
                        .borrow()
                        .get(&partition.profile())
                        .cloned()
                        .unwrap_or_default();
                    preferences.sort_into_folders = enabled;
                    self.ui_reply(token, DownloadStoreReply::Preferences(preferences));
                } else {
                    self.ui_store(
                        token,
                        partition,
                        DownloadStoreCall::SetPreferences(
                            DownloadPreferenceChange::SortIntoFolders(enabled),
                        ),
                    );
                }
            }
            DownloadCall::Preferences | DownloadCall::ChooseDirectory => {
                let cached = self.preferences.borrow().get(&partition.profile()).cloned();
                if private {
                    self.ui_reply(
                        token,
                        DownloadStoreReply::Preferences(cached.unwrap_or_default()),
                    );
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Preferences);
                }
            }
            DownloadCall::Open { id }
            | DownloadCall::Reveal { id }
            | DownloadCall::CopyPath { id }
            | DownloadCall::DeleteFile { id } => {
                let id = DownloadId::parse(&id).expect("validated download id");
                let recent = self
                    .recent
                    .borrow()
                    .iter()
                    .find(|(owner, record)| {
                        owner.profile() == partition.profile() && record.id == id
                    })
                    .map(|(_, record)| record.clone());
                if let Some(record) = recent {
                    self.ui_reply(token, DownloadStoreReply::Record(Some(Box::new(record))));
                } else if private {
                    self.ui_reply(token, DownloadStoreReply::Error(DownloadError::MissingFile));
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Get(id));
                }
            }
            DownloadCall::Forget { id } => {
                let id = DownloadId::parse(&id).expect("validated download id");
                if self.active.borrow().contains_key(&id) {
                    self.ui_reply(token, DownloadStoreReply::Error(DownloadError::Invalid));
                } else if private {
                    self.ui_reply(token, DownloadStoreReply::Saved);
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Forget(id));
                }
            }
            DownloadCall::Clear => {
                if private {
                    self.ui_reply(token, DownloadStoreReply::Saved);
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Clear);
                }
            }
            DownloadCall::ClearSince { since } => {
                if private {
                    self.ui_reply(token, DownloadStoreReply::Saved);
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::ClearSince(since));
                }
            }
            DownloadCall::Cancel { .. }
            | DownloadCall::Pause { .. }
            | DownloadCall::Resume { .. }
            | DownloadCall::Keep { .. }
            | DownloadCall::Discard { .. }
            | DownloadCall::Retry { .. }
            | DownloadCall::Updates
            | DownloadCall::RetryCleanup => {
                unreachable!()
            }
        }
    }

    fn ui_store(&self, token: u64, partition: Partition, call: DownloadStoreCall) {
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        #[cfg(target_os = "windows")]
        let wake = self.wake.borrow().clone();
        if !self.store.download_call(
            partition.profile(),
            call,
            Box::new(move |reply| {
                let _ = sender.send(Message::Ui(token, reply));
                #[cfg(target_os = "windows")]
                if let Some(wake) = wake {
                    wake();
                }
            }),
        ) {
            let _ = self.sender.send(Message::Ui(
                token,
                DownloadStoreReply::Error(DownloadError::Storage),
            ));
        }
    }

    pub(super) fn ui_reply(self: &Rc<Self>, token: u64, reply: DownloadStoreReply) {
        let Some(request) = self.calls.borrow_mut().remove(&token) else {
            return;
        };
        let UiCall {
            partition,
            call,
            done,
        } = request;
        if let DownloadStoreReply::Error(error) = reply {
            done.finish(DownloadResponse::Error { error });
            return;
        }
        match (call, reply) {
            (
                DownloadCall::List {
                    before,
                    limit,
                    filter,
                },
                DownloadStoreReply::Page(mut records),
            ) => {
                let full = records.len() == limit as usize;
                for (owner, record) in self.recent.borrow().iter() {
                    if owner.profile() == partition.profile() {
                        records.retain(|old| old.id != record.id);
                        records.push(record.clone());
                    }
                }
                for transfer in self
                    .active
                    .borrow()
                    .values()
                    .filter(|transfer| transfer.partition.profile() == partition.profile())
                {
                    records.retain(|record| record.id != transfer.record.id);
                    records.push(transfer.record.clone());
                }
                records.retain(|record| {
                    before
                        .as_ref()
                        .is_none_or(|before| record.id.to_string() < *before)
                        && filter.as_ref().is_none_or(|filter| filter.matches(record))
                });
                records.sort_by_key(|record| std::cmp::Reverse(record.id));
                let more = full || records.len() > limit as usize;
                records.truncate(limit as usize);
                let next = if more {
                    records.last().map(|record| record.id.to_string())
                } else {
                    None
                };
                let mut entries: Vec<_> = records.iter().map(DownloadRecord::view).collect();
                self.project_actions(&mut entries, partition);
                done.finish(DownloadResponse::Page {
                    entries,
                    next,
                    supported: true,
                    cleanup: self.cleanup_status(partition.profile()),
                });
            }
            (DownloadCall::Preferences, DownloadStoreReply::Preferences(preferences)) => {
                self.preferences
                    .borrow_mut()
                    .insert(partition.profile(), preferences.clone());
                done.finish(DownloadResponse::Preferences {
                    site_downloads_require_confirmation: false,
                    preferences,
                    supported: true,
                });
            }
            (DownloadCall::ChooseDirectory, DownloadStoreReply::Preferences(preferences)) => {
                self.choose_directory(token, partition, preferences, done)
            }
            (
                call @ (DownloadCall::Open { .. }
                | DownloadCall::Reveal { .. }
                | DownloadCall::CopyPath { .. }
                | DownloadCall::DeleteFile { .. }),
                DownloadStoreReply::Record(Some(record)),
            ) => {
                if record.state != DownloadState::Completed {
                    done.finish(DownloadResponse::Error {
                        error: DownloadError::Invalid,
                    });
                    return;
                }
                let (Some(path), Some(identity)) =
                    (record.destination.clone(), record.identity.clone())
                else {
                    done.finish(DownloadResponse::Error {
                        error: DownloadError::MissingFile,
                    });
                    return;
                };
                // Copying or deleting names the published leaf itself; a
                // record whose destination no longer ends in its filename
                // is not the file it claims to be.
                if matches!(
                    call,
                    DownloadCall::CopyPath { .. } | DownloadCall::DeleteFile { .. }
                ) && path.file_name().and_then(|name| name.to_str())
                    != Some(record.filename.as_str())
                {
                    done.finish(DownloadResponse::Error {
                        error: DownloadError::ChangedFile,
                    });
                    return;
                }
                #[cfg(target_os = "windows")]
                let reveal = matches!(call, DownloadCall::Reveal { .. });
                #[cfg(target_os = "windows")]
                let copy = matches!(call, DownloadCall::CopyPath { .. });
                #[cfg(target_os = "windows")]
                let erase = matches!(call, DownloadCall::DeleteFile { .. });

                #[cfg(target_os = "windows")]
                let source = record.source.clone();
                if erase && record.revision == u32::MAX {
                    done.finish(DownloadResponse::Error {
                        error: DownloadError::Capacity,
                    });
                    return;
                }
                // A retry after a failed history write (`DeletedUnsaved`), or
                // a restart that resurrected the Completed row while the file
                // stayed removed: the leaf is already gone, so only the
                // Deleted transition is saved — never a second physical
                // removal. A present file still goes through verification.
                #[cfg(target_os = "windows")]
                if erase && already_gone(&path) {
                    self.save_deleted(token, partition, record, done);
                    return;
                }
                let snapshot = erase.then(|| Box::new((*record).clone()));
                self.calls.borrow_mut().insert(
                    token,
                    UiCall {
                        partition,
                        call,
                        done,
                    },
                );
                self.work.set(self.work.get() + 1);
                let sender = self.sender.clone();
                if std::thread::Builder::new()
                    .name("zephium-download-file-check".into())
                    .spawn(move || {
                        #[cfg(target_os = "windows")]
                        let (result, shown) = if erase {
                            (
                                super::super::download_files::delete_file(&path, &identity),
                                None,
                            )
                        } else if copy {
                            match super::super::download_files::verify_reveal(&path, &identity)
                                .and_then(|()| {
                                    crate::platform::imp::webview2_download_path(&path)
                                        .map_err(|_| DownloadError::Destination)
                                        .and_then(|ordinary| {
                                            ordinary
                                                .to_str()
                                                .filter(|shown| shown.len() <= 4096)
                                                .map(str::to_owned)
                                                .ok_or(DownloadError::Destination)
                                        })
                                }) {
                                Ok(shown) => (Ok(()), Some(shown)),
                                Err(error) => (Err(error), None),
                            }
                        } else if reveal {
                            (
                                super::super::download_files::verify_reveal(&path, &identity),
                                None,
                            )
                        } else {
                            (
                                super::super::download_files::prepare_open(
                                    &path, &identity, &source,
                                ),
                                None,
                            )
                        };
                        let _ =
                            sender.send(Message::Verified(token, path, shown, snapshot, result));
                    })
                    .is_err()
                {
                    self.work.set(self.work.get() - 1);
                    self.ui_reply(token, DownloadStoreReply::Error(DownloadError::Unavailable));
                }
            }
            (DownloadCall::DeleteFile { .. }, DownloadStoreReply::Saved) => {
                self.changed(partition.profile());
                done.finish(DownloadResponse::Applied);
            }
            (DownloadCall::Forget { id }, DownloadStoreReply::Saved) => {
                self.recent.borrow_mut().retain(|(owner, record)| {
                    owner.profile() != partition.profile() || record.id.to_string() != id
                });
                self.sources.borrow_mut().retain(|(owner, held, _)| {
                    *owner != partition.profile() || held.to_string() != id
                });
                if let Some(id) = DownloadId::parse(&id) {
                    let mut forgotten = self.forgotten.borrow_mut();
                    forgotten.push_front((partition.profile(), id));
                    while forgotten.len() > RECENT_LIMIT {
                        forgotten.pop_back();
                    }
                }
                self.changed(partition.profile());
                done.finish(DownloadResponse::Applied);
            }
            (
                call @ (DownloadCall::Clear | DownloadCall::ClearSince { .. }),
                DownloadStoreReply::Saved,
            ) => {
                let since = match call {
                    DownloadCall::ClearSince { since } => since,
                    _ => i64::MIN,
                };
                let mut cleared = Vec::new();
                self.recent.borrow_mut().retain(|(owner, record)| {
                    let keep = owner.profile() != partition.profile()
                        || !record.state.terminal()
                        || record.created_at < since;
                    if !keep {
                        cleared.push(record.id);
                    }
                    keep
                });
                // A cleared row the store alone held is gone too.
                self.sources.borrow_mut().retain(|(owner, held, _)| {
                    *owner != partition.profile()
                        || (since != i64::MIN && !cleared.contains(held))
                        || self.active.borrow().contains_key(held)
                });
                let mut forgotten = self.forgotten.borrow_mut();
                for id in cleared {
                    forgotten.push_front((partition.profile(), id));
                }
                while forgotten.len() > RECENT_LIMIT {
                    forgotten.pop_back();
                }
                drop(forgotten);
                self.changed(partition.profile());
                done.finish(DownloadResponse::Applied);
            }
            (_, DownloadStoreReply::Record(None)) => done.finish(DownloadResponse::Error {
                error: DownloadError::MissingFile,
            }),
            _ => done.finish(DownloadResponse::Error {
                error: DownloadError::Unavailable,
            }),
        }
    }

    /// Persists `Deleted` for a completed record whose published file is
    /// already gone (just removed by the verified worker, or absent on a
    /// retry after a failed write). Until the store answers, the in-memory
    /// recent entry mirrors the deletion so a racing list cannot resurrect
    /// the completed row; a failed save is reported as `DeletedUnsaved`,
    /// never as success, and a later retry re-enters here without touching
    /// the filesystem again.
    fn save_deleted(
        &self,
        token: u64,
        partition: Partition,
        record: Box<DownloadRecord>,
        done: DownloadCompletion,
    ) {
        if record.state != DownloadState::Completed {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Invalid,
            });
            return;
        }
        let Some(record) = deleted_record(&record) else {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Capacity,
            });
            return;
        };
        let profile = partition.profile();
        {
            let mut recent = self.recent.borrow_mut();
            recent.retain(|(owner, old)| owner.profile() != profile || old.id != record.id);
            recent.push_front((partition, record.clone()));
            recent.truncate(RECENT_LIMIT);
        }
        if matches!(partition, Partition::Ephemeral(_)) {
            self.changed(profile);
            done.finish(DownloadResponse::Applied);
            return;
        }
        // The call token was already removed by the caller. Reuse it for the
        // save so no allocation can fail after irreversible file removal.
        self.changed(profile);
        self.calls.borrow_mut().insert(
            token,
            UiCall {
                partition,
                call: DownloadCall::DeleteFile {
                    id: record.id.to_string(),
                },
                done: DownloadCompletion::new(move |response| {
                    done.finish(match response {
                        DownloadResponse::Applied => DownloadResponse::Applied,
                        _ => DownloadResponse::DeletedUnsaved,
                    });
                }),
            },
        );
        self.ui_store(token, partition, DownloadStoreCall::Save(Box::new(record)));
    }

    pub(super) fn verified(
        self: &Rc<Self>,
        token: u64,
        path: PathBuf,
        shown: Option<String>,
        record: Option<Box<DownloadRecord>>,
        result: Result<(), DownloadError>,
    ) {
        let Some(request) = self.calls.borrow_mut().remove(&token) else {
            return;
        };
        if let Err(error) = result {
            request.done.finish(DownloadResponse::Error { error });
            return;
        }
        match request.call {
            DownloadCall::Reveal { .. } => {
                let result = platform::reveal(&path);
                request.done.finish(match result {
                    Ok(()) => DownloadResponse::Applied,
                    Err(error) => DownloadResponse::Error { error },
                });
            }
            DownloadCall::Open { .. } => {
                let result = platform::open(&path);
                request.done.finish(match result {
                    Ok(()) => DownloadResponse::Applied,
                    Err(error) => DownloadResponse::Error { error },
                });
            }
            DownloadCall::CopyPath { .. } => {
                request.done.finish(match shown {
                    Some(path) => DownloadResponse::Path { path },
                    None => DownloadResponse::Error {
                        error: DownloadError::Destination,
                    },
                });
            }
            // The file is already gone; the record now becomes `Deleted`
            // and is persisted before success is claimed.
            DownloadCall::DeleteFile { .. } => {
                let Some(record) = record else {
                    request.done.finish(DownloadResponse::Error {
                        error: DownloadError::Unavailable,
                    });
                    return;
                };
                self.save_deleted(token, request.partition, record, request.done);
            }
            _ => request.done.finish(DownloadResponse::Error {
                error: DownloadError::Invalid,
            }),
        }
    }

    pub(super) fn finish_directory_selection(
        self: &Rc<Self>,
        request: UiCall,
        preferences: DownloadPreferences,
    ) {
        let token = self.next_call.get();
        let Some(next) = token.checked_add(1) else {
            request.done.finish(DownloadResponse::Error {
                error: DownloadError::Capacity,
            });
            return;
        };
        self.next_call.set(next);
        self.save_preferences(token, request.partition, preferences, request.done);
    }

    fn save_preferences(
        self: &Rc<Self>,
        token: u64,
        partition: Partition,
        preferences: DownloadPreferences,
        done: DownloadCompletion,
    ) {
        if matches!(partition, Partition::Ephemeral(_)) {
            let mut current = self
                .preferences
                .borrow()
                .get(&partition.profile())
                .cloned()
                .unwrap_or_default();
            current.directory = preferences.directory;
            current.directory_identity = preferences.directory_identity;
            let preferences = current;
            self.preferences
                .borrow_mut()
                .insert(partition.profile(), preferences.clone());
            done.finish(DownloadResponse::Preferences {
                site_downloads_require_confirmation: false,
                preferences,
                supported: true,
            });
            return;
        }
        self.calls.borrow_mut().insert(
            token,
            UiCall {
                partition,
                call: DownloadCall::Preferences,
                done,
            },
        );
        let (Some(path), Some(identity)) = (preferences.directory, preferences.directory_identity)
        else {
            self.ui_reply(token, DownloadStoreReply::Error(DownloadError::Invalid));
            return;
        };
        self.ui_store(
            token,
            partition,
            DownloadStoreCall::SetPreferences(DownloadPreferenceChange::Directory {
                path,
                identity,
            }),
        );
    }
}

#[cfg(test)]
mod deleted_recovery_tests {
    use super::*;

    fn completed(revision: u32) -> DownloadRecord {
        DownloadRecord {
            id: DownloadId::generate(),
            session: DownloadId::generate(),
            revision,
            created_at: 1,
            filename: "report.txt".into(),
            source: "https://example.com".into(),
            source_is_context: false,
            state: DownloadState::Completed,
            received: 3,
            total: Some(3),
            error: Some(DownloadError::Storage),
            destination: Some(PathBuf::from("report.txt")),
            staging: None,
            staging_identity: None,
            identity: Some(FileIdentity {
                volume: 1,
                file: 2,
                file_high: 0,
                bytes: 3,
                modified: None,
            }),
            writer: None,
            writer_released: true,
            insecure: false,
        }
    }

    #[test]
    fn deleted_transition_bumps_revision_and_clears_error() {
        let deleted = deleted_record(&completed(3)).unwrap();
        assert_eq!(deleted.state, DownloadState::Deleted);
        assert_eq!(deleted.revision, 4);
        assert_eq!(deleted.error, None);
        assert_eq!(deleted.identity.as_ref().unwrap().file, 2);
    }

    #[test]
    fn deleted_transition_refuses_other_states_and_overflow() {
        let mut failed = completed(3);
        failed.state = DownloadState::Failed;
        assert!(deleted_record(&failed).is_none());
        let mut done = completed(3);
        done.state = DownloadState::Deleted;
        assert!(deleted_record(&done).is_none());
        assert!(deleted_record(&completed(u32::MAX)).is_none());
    }

    #[test]
    fn already_gone_only_for_an_absent_leaf() {
        let directory = tempfile::tempdir().unwrap();
        let leaf = directory.path().join("report.txt");
        assert!(already_gone(&leaf));
        std::fs::write(&leaf, b"data").unwrap();
        assert!(!already_gone(&leaf));
        std::fs::remove_file(&leaf).unwrap();
        assert!(already_gone(&leaf));
    }

    #[test]
    fn already_gone_refuses_when_the_parent_cannot_be_confirmed() {
        let directory = tempfile::tempdir().unwrap();
        // The parent itself is missing (disconnected volume): the same
        // NotFound answers, but the file may still exist there.
        let orphan = directory.path().join("no-such-dir").join("report.txt");
        assert!(!already_gone(&orphan));
        // A parent that is a file, not a directory, confirms nothing.
        let not_a_dir = directory.path().join("plain.txt");
        std::fs::write(&not_a_dir, b"data").unwrap();
        assert!(!already_gone(&not_a_dir.join("report.txt")));
    }

    #[cfg(unix)]
    #[test]
    fn already_gone_refuses_on_access_denied() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let sealed = directory.path().join("sealed");
        std::fs::create_dir(&sealed).unwrap();
        std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o000)).unwrap();
        let result = already_gone(&sealed.join("report.txt"));
        std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!result);
    }
}
