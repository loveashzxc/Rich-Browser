//! Persistent profiles the person makes, names, draws and switches between.
//! A switch shows another profile in the window the way private browsing
//! shows its own: the profile left behind keeps its tabs but not its pages.

use super::*;
use zephium_core::profiles::{profile_name, ProfileAvatar, ProfileAvatarStyle};
use zephium_ipc::{ProfileAvatarStyleView, ProfileAvatarView, ProfileEntryView, ProfilesView};

#[derive(Default)]
pub(super) struct RosterState {
    password_scope: Option<(ProfileId, WindowId, Option<ItemId>, Arc<()>)>,
    password_page: Option<(ProfileId, WindowId, ItemId, Arc<()>)>,
    avatars: std::collections::HashMap<ProfileId, ProfileAvatar>,
    /// The tab each profile had in front when the window last left it.
    left_at: std::collections::HashMap<ProfileId, ItemId>,
}

fn avatar_view(avatar: ProfileAvatar) -> ProfileAvatarView {
    ProfileAvatarView {
        style: match avatar.style {
            ProfileAvatarStyle::Initials => ProfileAvatarStyleView::Initials,
            ProfileAvatarStyle::Symbol => ProfileAvatarStyleView::Symbol,
            ProfileAvatarStyle::Photo => ProfileAvatarStyleView::Photo,
        },
        color: avatar.color,
        symbol: avatar.symbol,
        revision: avatar.revision,
    }
}

impl Shell {
    pub(super) fn load_profile_avatars(&mut self) {
        self.roster.avatars = self
            .store
            .load_profile_avatars()
            .into_iter()
            .filter(|(profile, _)| self.profiles.get(*profile).is_some())
            .collect();
    }

    pub(super) fn profile_avatar(&self, profile: ProfileId) -> ProfileAvatar {
        self.roster
            .avatars
            .get(&profile)
            .copied()
            .unwrap_or_else(|| ProfileAvatar::initial(profile))
    }

    pub(super) fn forget_profile_roster(&mut self, profile: ProfileId) {
        self.roster.avatars.remove(&profile);
        self.roster.left_at.remove(&profile);
        self.forget_space_memory(profile);
        self.project_profiles();
    }

    fn rostered(&self, profile: ProfileId) -> bool {
        self.profiles
            .get(profile)
            .is_some_and(|candidate| candidate.kind != ProfileKind::Incognito)
            && !self.profile_deletion_quarantines(profile)
    }

    pub(super) fn profiles_view(&self) -> Option<ProfilesView> {
        if !self.bootstrapped {
            return None;
        }
        let private = self.private_shown();
        let current = self.windows.current().map(|window| window.profile);
        let current = if private {
            self.private
                .as_ref()
                .map(|session| session.regular_profile())
        } else {
            current
        };
        Some(ProfilesView {
            current: current.map(|profile| profile.to_string()),
            private,
            private_tabs: self.private_tab_count(),
            profiles: self
                .profiles
                .iter()
                .filter(|profile| self.rostered(profile.id))
                .map(|profile| ProfileEntryView {
                    id: profile.id.to_string(),
                    name: profile.name.clone(),
                    kind: match profile.kind {
                        ProfileKind::Default => zephium_ipc::ProfileKindView::Default,
                        ProfileKind::Named => zephium_ipc::ProfileKindView::Named,
                        ProfileKind::Incognito => zephium_ipc::ProfileKindView::Incognito,
                    },
                    avatar: avatar_view(self.profile_avatar(profile.id)),
                })
                .collect(),
        })
    }

    /// Each window is told its own profile; the list is the same for all.
    pub(super) fn project_profiles(&self) {
        self.in_every_window(|shell| {
            if let Some(view) = shell.profiles_view() {
                shell.emit(Projection::Profiles(view));
            }
        });
    }

    fn admitted_avatar(
        avatar: ProfileAvatar,
        photo: Option<&Arc<Vec<u8>>>,
    ) -> Option<ProfileAvatar> {
        let photo_style = avatar.style == ProfileAvatarStyle::Photo;
        (avatar.valid()
            && photo_style == photo.is_some()
            && photo.is_none_or(|bytes| {
                !bytes.is_empty()
                    && bytes.len() <= zephium_core::profiles::MAX_PROFILE_AVATAR_PHOTO_BYTES
            }))
        .then_some(avatar)
    }

    fn save_avatar(
        &mut self,
        profile: ProfileId,
        avatar: ProfileAvatar,
        photo: Option<Arc<Vec<u8>>>,
    ) {
        let revision = self.profile_avatar(profile).revision.saturating_add(1);
        let avatar = ProfileAvatar { revision, ..avatar };
        self.roster.avatars.insert(profile, avatar);
        self.store.save_profile_avatar(
            profile,
            avatar,
            photo,
            Box::new(move |saved| {
                if !saved {
                    crate::diagnostic!("profiles: avatar was not saved");
                }
            }),
        );
    }

    pub(super) fn operation_create_profile(
        &mut self,
        name: &str,
        avatar: ProfileAvatar,
        photo: Option<Arc<Vec<u8>>>,
        switch: bool,
    ) -> OperationDisposition {
        if !self.bootstrapped {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        }
        let (Some(name), Some(avatar)) = (
            profile_name(name),
            Self::admitted_avatar(avatar, photo.as_ref()),
        ) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        let Some(profile) = (0..8).map(|_| ProfileId::generate()).find(|id| {
            !self.profile_deletion.states.contains_key(id)
                && self.profiles.insert(Profile {
                    id: *id,
                    name: name.clone(),
                    kind: ProfileKind::Named,
                })
        }) else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        };
        if !self.initialize_new_blocker_profile(profile) {
            self.profiles.remove(profile);
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let space = (0..8).map(|_| SpaceId::generate()).find(|id| {
            self.spaces.insert(Space {
                id: *id,
                profile,
                name: "Space".into(),
                look: Default::default(),
            })
        });
        if space.is_none() {
            self.blocker.discard_uncommitted_profile(profile);
            self.finish_terminalized_blocker_native_operations();
            self.profiles.remove(profile);
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        }
        // Register the profile with the Store before anything is written
        // under it, as first run does for the default profile.
        self.persist();
        self.save_avatar(profile, avatar, photo);
        self.project_profiles();
        if switch {
            return self.operation_switch_profile(profile);
        }
        operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
    }

    pub(super) fn operation_rename_profile(
        &mut self,
        profile: ProfileId,
        name: &str,
    ) -> OperationDisposition {
        if !self.rostered(profile) || !self.profiles.rename(profile, name) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        self.project_items();
        self.project_profiles();
        self.schedule_persist();
        operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
    }

    pub(super) fn operation_set_profile_avatar(
        &mut self,
        profile: ProfileId,
        avatar: ProfileAvatar,
        photo: Option<Arc<Vec<u8>>>,
    ) -> OperationDisposition {
        if !self.rostered(profile) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some(avatar) = Self::admitted_avatar(avatar, photo.as_ref()) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        let current = self.profile_avatar(profile);
        let unchanged = ProfileAvatar {
            revision: current.revision,
            ..avatar
        } == current;
        if photo.is_none() && current.revision > 0 && unchanged {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        self.save_avatar(profile, avatar, photo);
        self.project_profiles();
        operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
    }

    /// Switches the focused window to the neighbouring rostered profile,
    /// wrapping around in roster order.
    pub(super) fn operation_step_profile(&mut self, forward: bool) -> OperationDisposition {
        let current = match self.browser_after_return.as_deref() {
            Some(Command::SwitchProfile(queued)) => Some(*queued),
            _ if self.private_shown() => self
                .private
                .as_ref()
                .map(|session| session.regular_profile()),
            _ => self.windows.current().map(|window| window.profile),
        };
        let Some(current) = current else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let rostered: Vec<ProfileId> = self
            .profiles
            .iter()
            .map(|profile| profile.id)
            .filter(|profile| self.rostered(*profile))
            .collect();
        let Some(index) = rostered.iter().position(|profile| *profile == current) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        if rostered.len() < 2 {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        let next = if forward {
            (index + 1) % rostered.len()
        } else {
            (index + rostered.len() - 1) % rostered.len()
        };
        self.operation_switch_profile(rostered[next])
    }

    pub(super) fn operation_switch_profile(&mut self, profile: ProfileId) -> OperationDisposition {
        if !self.rostered(profile) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        if self.active_browser_page().is_some() && !self.browser_return_ready {
            self.browser_after_return = Some(Box::new(Command::SwitchProfile(profile)));
            return self.operation_show_browser_page(None);
        }
        let mut effects = Vec::new();
        if self.private_shown() {
            effects.extend(self.swap_private_scope());
        }
        let Some((leaving, active)) = self
            .windows
            .current()
            .map(|window| (window.profile, window.active))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        if leaving == profile {
            return if effects.is_empty() {
                operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged)
            } else {
                mutation_result(self.commit(effects))
            };
        }
        let Some(space) = self.remembered_space(profile) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        };
        if self.work_pane.is_some() {
            let _ = self.operation_work_pane_hide();
        }
        if let Some(active) = active {
            self.roster.left_at.insert(leaving, active);
        }
        self.remember_space_left();
        self.engine.cancel_automatic_pip();
        for id in self.items.view_ids() {
            if self.profile_of_item(id) == Some(leaving) {
                effects.extend(self.items.hibernate(id));
            }
        }
        if let Some(window) = self.windows.current_mut() {
            window.profile = profile;
            window.space = space;
            window.active = None;
            window.splits = None;
        }
        if !self.start_blocker_profile(profile) {
            crate::diagnostic!("profiles: content policy compilation was not admitted");
        }
        let returning = self
            .roster
            .left_at
            .get(&profile)
            .copied()
            .filter(|id| {
                self.item_in_scope(*id, profile, space) && self.tab_elsewhere(*id).is_none()
            })
            .or_else(|| self.today_tabs(space).first().copied());
        match returning {
            Some(id) => effects.extend(self.focus_tab(id)),
            None => effects.extend(self.open_tab()),
        }
        self.hydrate_favicon_cache(profile, space);
        let native = self.commit(effects);
        self.project_profiles();
        mutation_result(native)
    }

    fn password_owner(&self, profile: ProfileId) -> Option<(WindowId, Option<ItemId>)> {
        let window = self.windows.current()?;
        (self.bootstrapped
            && self.shutdown_result.is_none()
            && !self.private_shown()
            && window.profile == profile
            && self.active_browser_page() == Some(crate::BrowserPage::Settings)
            && self.rostered(profile)
            && !self.restart_profiles.contains(&profile))
        .then_some((window.id, window.active))
    }

    pub(super) fn revoke_password_scope(&mut self) {
        if let Some((profile, window, item, _)) = &self.roster.password_scope {
            if self.password_owner(*profile) != Some((*window, *item)) {
                self.roster.password_scope = None;
            }
        }
        if let Some((profile, window, item, _)) = &self.roster.password_page {
            if self.password_page() != Some((*profile, *window, *item)) {
                self.roster.password_page = None;
            }
        }
    }

    /// Never a private tab, Work, or a page of the browser itself.
    fn password_page(&self) -> Option<(ProfileId, WindowId, ItemId)> {
        let window = self.windows.current()?;
        let item = window.active?;
        (self.bootstrapped
            && self.shutdown_result.is_none()
            && !self.private_shown()
            && self.work_pane.is_none()
            && self.active_browser_page().is_none()
            && self.item_in_scope(item, window.profile, window.space)
            && self.items.tab(item)?.content == zephium_core::item::TabContent::Web
            && self.rostered(window.profile)
            && !self.restart_profiles.contains(&window.profile))
        .then_some((window.profile, window.id, item))
    }

    pub(super) fn password_page_scope(
        &mut self,
    ) -> Option<(ProfileId, ItemId, std::sync::Weak<()>)> {
        self.revoke_password_scope();
        let (profile, window, item) = self.password_page()?;
        let lease = self
            .roster
            .password_page
            .get_or_insert_with(|| (profile, window, item, Arc::new(())));
        Some((profile, item, Arc::downgrade(&lease.3)))
    }

    pub(super) fn password_settings_scope(
        &mut self,
        profile: ProfileId,
    ) -> Option<std::sync::Weak<()>> {
        self.revoke_password_scope();
        let (window, item) = self.password_owner(profile)?;
        let lease = self
            .roster
            .password_scope
            .get_or_insert_with(|| (profile, window, item, Arc::new(())));
        Some(Arc::downgrade(&lease.3))
    }

    pub(super) fn old_passwords(
        &self,
        profile: ProfileId,
        later: bool,
        reply: std::sync::mpsc::SyncSender<Option<zephium_core::profiles::OldPasswords>>,
    ) {
        if !self.bootstrapped
            || self.private_shown()
            || self.windows.current().map(|window| window.profile) != Some(profile)
            || !self.rostered(profile)
            || self.restart_profiles.contains(&profile)
        {
            let _ = reply.try_send(None);
            return;
        }
        let result = reply.clone();
        if !self.store.old_passwords(
            profile,
            later.then_some(zephium_core::profiles::OldPasswords::Kept),
            Box::new(move |value| {
                let _ = result.try_send(value);
            }),
        ) {
            let _ = reply.try_send(None);
        }
    }

    pub(super) fn profile_avatar_photo(
        &self,
        profile: ProfileId,
        reply: std::sync::mpsc::SyncSender<Option<Vec<u8>>>,
    ) {
        if !self.rostered(profile)
            || self.profile_avatar(profile).style != ProfileAvatarStyle::Photo
        {
            let _ = reply.try_send(None);
            return;
        }
        self.store.profile_avatar_photo(
            profile,
            Box::new(move |photo| {
                let _ = reply.try_send(photo);
            }),
        );
    }
}
