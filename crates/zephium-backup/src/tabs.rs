//! Tabs, folders and spaces out of a session and back into one.

use std::collections::{HashMap, HashSet};

use zephium_core::ids::ProfileId;
use zephium_core::item::Placement;
use zephium_core::profiles::ProfileKind;
use zephium_core::session::{self, PersistedProfile, SessionState};

/// Tabs as a backup keeps them: what would be restored at the next start, and
/// no memory of what was closed.
pub fn for_backup(state: &SessionState) -> SessionState {
    let mut kept = session::canonicalize(state.clone());
    kept.recently_closed.clear();
    kept
}

/// A profile as a backup names it: its id there, its name and its kind.
pub type Theirs = (ProfileId, String, ProfileKind);

/// Which profile of this computer each profile of the backup goes into: the
/// same one, the first one, or one of the same name. A profile this computer
/// does not have gets a new id, so it can never meet old files.
pub fn match_profiles(
    local: &[PersistedProfile],
    backup: &[Theirs],
) -> HashMap<ProfileId, ProfileId> {
    let mut matched = HashMap::new();
    let mut taken = HashSet::new();
    type Same = fn(&PersistedProfile, &Theirs) -> bool;
    let rules: [Same; 3] = [
        |here, there| here.id == there.0,
        |here, there| here.kind == ProfileKind::Default && there.2 == ProfileKind::Default,
        |here, there| here.name == there.1,
    ];
    for rule in rules {
        for there in backup {
            if matched.contains_key(&there.0) {
                continue;
            }
            let found = local
                .iter()
                .find(|here| !taken.contains(&here.id) && rule(here, there));
            if let Some(here) = found {
                taken.insert(here.id);
                matched.insert(there.0, here.id);
            }
        }
    }
    for there in backup {
        matched.entry(there.0).or_insert_with(ProfileId::generate);
    }
    matched
}

/// This computer's profiles, plus those of the backup it does not have yet,
/// with nothing of theirs: what has to be registered before anything can be
/// put into them.
pub fn with_profiles(
    local: &SessionState,
    backup: &[Theirs],
    matched: &HashMap<ProfileId, ProfileId>,
) -> SessionState {
    let mut state = local.clone();
    for (id, name, _) in backup {
        let Some(&here) = matched.get(id) else {
            continue;
        };
        if !state.profiles.iter().any(|profile| profile.id == here) {
            state.profiles.push(PersistedProfile {
                id: here,
                name: name.clone(),
                kind: ProfileKind::Named,
            });
        }
    }
    session::canonicalize(state)
}

/// The session after a restore: the profiles the backup has tabs for hold the
/// backup's spaces and tabs, every other profile keeps its own. The result
/// passed the same checks as a session read at start, so an address the
/// browser would not open is gone.
pub fn restored(
    local: &SessionState,
    backup: &SessionState,
    matched: &HashMap<ProfileId, ProfileId>,
) -> SessionState {
    let spaces: Vec<_> = backup
        .spaces
        .iter()
        .filter_map(|space| {
            let mut space = space.clone();
            space.profile = *matched.get(&space.profile)?;
            Some(space)
        })
        .collect();
    let replaced: HashSet<_> = spaces.iter().map(|space| space.profile).collect();
    let mut state = local.clone();
    state
        .spaces
        .retain(|space| !replaced.contains(&space.profile));
    let kept: HashSet<_> = state.spaces.iter().map(|space| space.id).collect();
    state.items.retain(|item| {
        let (Placement::Favorites { space } | Placement::Space { space, .. }) = item.placement;
        kept.contains(&space)
    });
    state.spaces.extend(spaces);
    state.items.extend(backup.items.iter().cloned());
    state.active_space = backup.active_space.or(state.active_space);
    state.active_item = backup.active_item;
    state.splits = backup.splits.clone();
    session::canonicalize(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::ids::{ItemId, SpaceId};
    use zephium_core::item::SpaceSection;
    use zephium_core::session::{PersistedItem, PersistedKind, PersistedSpace};

    fn profile(name: &str, kind: ProfileKind) -> PersistedProfile {
        PersistedProfile {
            id: ProfileId::generate(),
            name: name.into(),
            kind,
        }
    }

    fn with_tabs(profile: &PersistedProfile, urls: &[&str]) -> SessionState {
        let space = SpaceId::generate();
        SessionState {
            profiles: vec![profile.clone()],
            spaces: vec![PersistedSpace {
                id: space,
                profile: profile.id,
                name: "Home".into(),
                look: Default::default(),
            }],
            items: urls
                .iter()
                .map(|url| PersistedItem {
                    id: ItemId::generate(),
                    parent: None,
                    placement: Placement::Space {
                        space,
                        section: SpaceSection::Today,
                    },
                    kind: PersistedKind::Tab {
                        url: (*url).into(),
                        title: String::new(),
                        zoom: 1.0,
                        last_active_ms: None,
                        custom_title: None,
                    },
                })
                .collect(),
            active_space: Some(space),
            ..SessionState::default()
        }
    }

    fn named(profiles: &[PersistedProfile]) -> Vec<Theirs> {
        profiles
            .iter()
            .map(|p| (p.id, p.name.clone(), p.kind))
            .collect()
    }

    fn urls(state: &SessionState) -> Vec<String> {
        state
            .items
            .iter()
            .filter_map(|item| match &item.kind {
                PersistedKind::Tab { url, .. } => Some(url.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn profiles_meet_their_own_and_a_stranger_gets_a_new_id() {
        let here = [
            profile("Personal", ProfileKind::Default),
            profile("Job", ProfileKind::Named),
        ];
        let there = [
            profile("Job", ProfileKind::Named),
            profile("Mine", ProfileKind::Default),
            profile("Study", ProfileKind::Named),
        ];
        let matched = match_profiles(&here, &named(&there));
        assert_eq!(matched[&there[0].id], here[1].id);
        assert_eq!(matched[&there[1].id], here[0].id);
        let fresh = matched[&there[2].id];
        assert!(fresh != there[2].id && here.iter().all(|p| p.id != fresh));
    }

    #[test]
    fn a_restore_replaces_matched_tabs_and_keeps_the_rest() {
        let personal = profile("Personal", ProfileKind::Default);
        let other = profile("Only here", ProfileKind::Named);
        let mut local = with_tabs(&personal, &["https://old.example/"]);
        let kept = with_tabs(&other, &["https://kept.example/"]);
        local.profiles.extend(kept.profiles);
        local.spaces.extend(kept.spaces);
        local.items.extend(kept.items);

        let theirs = profile("Personal", ProfileKind::Default);
        let backup = for_backup(&with_tabs(
            &theirs,
            &[
                "https://new.example/",
                "file:///c:/Windows/win.ini",
                "javascript:alert(1)",
                "chrome://settings",
            ],
        ));
        let matched = match_profiles(&local.profiles, &named(&backup.profiles));
        let state = restored(&local, &backup, &matched);
        assert_eq!(
            urls(&state),
            ["https://kept.example/", "https://new.example/"]
        );
        assert_eq!(state.profiles.len(), 2);
        assert_eq!(state.active_space, backup.active_space);
    }

    #[test]
    fn a_profile_this_computer_lacks_is_registered_first() {
        let here = [profile("Personal", ProfileKind::Default)];
        let local = with_tabs(&here[0], &["https://old.example/"]);
        let there = [profile("Study", ProfileKind::Named)];
        let matched = match_profiles(&local.profiles, &named(&there));
        let state = with_profiles(&local, &named(&there), &matched);
        assert_eq!(state.profiles.len(), 2);
        assert_eq!(state.profiles[1].id, matched[&there[0].id]);
        assert_eq!(urls(&state), urls(&local));
        assert_eq!(session::canonicalize(state.clone()), state);
    }
}
