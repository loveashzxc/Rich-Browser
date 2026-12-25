//! What a Rich account backup takes from the stores and puts back into them.
//! Notes are files and extensions belong to the desktop, so neither passes
//! here. A read that fails ends the whole collection: a copy is never made
//! without something it says it holds.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use zephium_backup::content::{
    setting_allowed, Categories, Content, Password, Profile, Secret, TaskListName, Visit,
    CONTENT_VERSION, SETTINGS,
};
use zephium_backup::tabs;
use zephium_core::ports::store::{AppSettingReadback, ImportedVisit, MAX_IMPORTED_VISITS};
use zephium_credentials::passwords::{BackupPermit, BackupRecord};

use super::*;

/// Which profile here each profile of a backup goes into. Only registering
/// them makes one, so nothing is put back before there is somewhere for it.
#[derive(Clone, Debug)]
pub struct BackupProfiles(HashMap<ProfileId, ProfileId>);

impl BackupProfiles {
    /// The profile here for the backup's profile `theirs`.
    pub fn get(&self, theirs: ProfileId) -> Option<ProfileId> {
        self.0.get(&theirs).copied()
    }
}

/// Why nothing could be collected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupRefusal {
    /// Something of the browser's data cannot be read.
    Unreadable,
    /// Passwords were asked for and the permit does not open them.
    Passwords,
}

/// What a restore put back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackupRestored {
    pub passwords: u32,
    /// Accounts this computer already had, which keep their own password.
    pub passwords_kept: u32,
    pub bookmarks: u32,
    pub tasks: u32,
    pub visits: u32,
    pub settings: u32,
    /// Tabs now in the session, when tabs were restored.
    pub tabs: u32,
}

impl Hub {
    /// Everything the chosen rows cover, read while nothing else writes.
    pub(crate) fn backup_collect(
        &mut self,
        categories: Categories,
        permit: Option<&BackupPermit>,
    ) -> Result<Content, BackupRefusal> {
        use BackupRefusal::Unreadable;
        if self.recovery_required.is_some() {
            return Err(Unreadable);
        }
        let session = tabs::for_backup(&self.load().ok().flatten().ok_or(Unreadable)?);
        let mut content = Content {
            version: CONTENT_VERSION,
            taken_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| Unreadable)?
                .as_secs(),
            categories,
            session: None,
            profiles: Vec::new(),
            settings: Default::default(),
        };
        for persisted in &session.profiles {
            let id = persisted.id;
            let mut profile = Profile::named(id, persisted.name.clone(), persisted.kind);
            if categories.passwords {
                let records = permit
                    .and_then(|permit| {
                        self.password_vault(id, |vault| vault.backup_records(permit).ok())
                    })
                    .ok_or(BackupRefusal::Passwords)?;
                profile.passwords = records
                    .into_iter()
                    .map(|record| Password {
                        origin: record.origin,
                        username: record.username,
                        password: Secret(record.password),
                        note: record.note,
                    })
                    .collect();
            }
            if categories.bookmarks {
                let conn = self.profile_conn(id).map_err(|_| Unreadable)?;
                profile.bookmarks = bookmarks::backup_bookmarks(conn).map_err(|_| Unreadable)?;
            }
            if categories.notes {
                let conn = self.profile_conn(id).map_err(|_| Unreadable)?;
                let (lists, tasks) = resources::backup_tasks(conn).map_err(|_| Unreadable)?;
                profile.task_lists = lists
                    .into_iter()
                    .map(|list| TaskListName {
                        id: list.id,
                        title: list.title,
                    })
                    .collect();
                profile.tasks = tasks;
            }
            if categories.history {
                let conn = self.profile_conn(id).map_err(|_| Unreadable)?;
                profile.history = visits(conn).map_err(|_| Unreadable)?;
            }
            content.profiles.push(profile);
        }
        if categories.settings {
            for &key in SETTINGS {
                match self.app_setting_readback(key) {
                    AppSettingReadback::Value(value) if setting_allowed(key, &value) => {
                        content.settings.insert(key.to_owned(), value);
                    }
                    AppSettingReadback::Value(_) | AppSettingReadback::Missing => {}
                    _ => return Err(Unreadable),
                }
            }
        }
        if categories.tabs {
            content.session = Some(session);
        }
        Ok(content)
    }

    /// Tells one state of the passwords and the history from another, for
    /// far less than collecting them: no password is opened.
    pub(crate) fn backup_digest(
        &mut self,
        passwords: bool,
        history: bool,
    ) -> Result<String, BackupRefusal> {
        use BackupRefusal::Unreadable;
        if self.recovery_required.is_some() {
            return Err(Unreadable);
        }
        let session = tabs::for_backup(&self.load().ok().flatten().ok_or(Unreadable)?);
        let mut digest = String::new();
        for profile in &session.profiles {
            if passwords {
                let vault = self
                    .password_vault(profile.id, |vault| vault.digest().ok())
                    .ok_or(BackupRefusal::Passwords)?;
                digest.extend(vault.iter().map(|byte| format!("{byte:02x}")));
            }
            if history {
                let conn = self.profile_conn(profile.id).map_err(|_| Unreadable)?;
                let (count, newest, latest): (i64, i64, i64) = conn
                    .query_row(
                        "SELECT count(*), ifnull(max(rowid),0), ifnull(max(visited_at),0) FROM history",
                        [],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .map_err(|_| Unreadable)?;
                digest.push_str(&format!("h{count}.{newest}.{latest};"));
            }
        }
        Ok(digest)
    }

    /// Matches the backup's profiles to this computer's and registers those it
    /// lacks, so that there is somewhere to put their data. Nothing that was
    /// here changes.
    ///
    /// The shell must be holding its session, which also writes it. Once this
    /// succeeds the stored session belongs to the restore: the shell's saves
    /// are ignored until the browser starts again, whether the restore then
    /// succeeds or not. A running shell does not know the new profiles.
    pub(crate) fn backup_profiles(&mut self, content: &Content) -> Option<BackupProfiles> {
        let local = zephium_core::session::canonicalize(self.load().ok()??);
        let theirs = named(content);
        let matched = tabs::match_profiles(&local.profiles, &theirs);
        let grown = tabs::with_profiles(&local, &theirs, &matched);
        if grown.profiles.len() > local.profiles.len() {
            self.commit_session(&grown).ok()?;
        }
        self.session_restoring = true;
        Some(BackupProfiles(matched))
    }

    /// Puts the chosen rows back. Additions come first and only add, so doing
    /// it again doubles nothing; settings and tabs, the things that replace
    /// what was here, come last in one transaction. A failure on the way
    /// leaves this computer's tabs and settings as they were.
    pub(crate) fn backup_restore(
        &mut self,
        content: Content,
        chosen: Categories,
        matched: &BackupProfiles,
    ) -> Option<BackupRestored> {
        if self.recovery_required.is_some() {
            return None;
        }
        // What can be refused is refused before the first write.
        let here = content
            .profiles
            .iter()
            .map(|profile| matched.get(profile.id).filter(|id| self.knows(*id)))
            .collect::<Option<Vec<_>>>()?;
        let pairs: Vec<_> = content
            .settings
            .into_iter()
            .filter(|(key, value)| chosen.settings && setting_allowed(key, value))
            .collect();
        let session = match content.session.filter(|_| chosen.tabs) {
            Some(theirs) => {
                let local = zephium_core::session::canonicalize(self.load().ok()??);
                let state = tabs::restored(&local, &theirs, &matched.0);
                let prepared = self.prepare_session(&state).ok()?;
                if self
                    .registry
                    .difference(&prepared.registry)
                    .next()
                    .is_some()
                {
                    return None;
                }
                self.validate_session_transition(&prepared.registry).ok()?;
                Some(prepared)
            }
            None => None,
        };
        let mut done = BackupRestored::default();
        for (profile, here) in content.profiles.into_iter().zip(here) {
            if chosen.passwords && !profile.passwords.is_empty() {
                let records: Vec<_> = profile
                    .passwords
                    .into_iter()
                    .map(|entry| BackupRecord {
                        origin: entry.origin,
                        username: entry.username,
                        password: entry.password.0,
                        note: entry.note,
                    })
                    .collect();
                let counts =
                    self.password_vault(here, |vault| vault.restore_records(records).ok())?;
                done.passwords += counts.add;
                done.passwords_kept += counts.duplicate;
            }
            if chosen.bookmarks && !profile.bookmarks.is_empty() {
                let conn = self.profile_conn(here).ok()?;
                done.bookmarks += bookmarks::restore_bookmarks(conn, &profile.bookmarks).ok()?;
            }
            if chosen.notes && !(profile.tasks.is_empty() && profile.task_lists.is_empty()) {
                let lists: Vec<_> = profile
                    .task_lists
                    .into_iter()
                    .map(|list| (list.id, list.title))
                    .collect();
                let conn = self.profile_conn(here).ok()?;
                done.tasks += resources::restore_tasks(conn, &lists, &profile.tasks).ok()?;
            }
            if chosen.history && !profile.history.is_empty() {
                let visits: Vec<_> = profile
                    .history
                    .into_iter()
                    .take(MAX_IMPORTED_VISITS)
                    .map(|visit| ImportedVisit {
                        url: visit.url,
                        title: visit.title,
                        visited_at: visit.visited_at,
                    })
                    .collect();
                done.visits += self.import_history(here, &visits)?;
            }
        }
        done.settings = pairs.len() as u32;
        match session {
            Some(prepared) => {
                done.tabs = prepared
                    .state
                    .items
                    .iter()
                    .filter(|item| {
                        matches!(item.kind, zephium_core::session::PersistedKind::Tab { .. })
                    })
                    .count() as u32;
                self.commit_prepared_session(prepared, None, &pairs).ok()?;
            }
            None if !pairs.is_empty() => {
                self.set_app_settings_atomic(&pairs).ok()?.then_some(())?;
            }
            None => {}
        }
        Some(done)
    }
}

fn named(content: &Content) -> Vec<tabs::Theirs> {
    content
        .profiles
        .iter()
        .map(|profile| (profile.id, profile.name.clone(), profile.kind))
        .collect()
}

fn visits(conn: &Connection) -> rusqlite::Result<Vec<Visit>> {
    conn.prepare("SELECT url, title, visited_at FROM history ORDER BY visited_at DESC LIMIT ?1")?
        .query_map([MAX_IMPORTED_VISITS as i64], |row| {
            Ok(Visit {
                url: row.get(0)?,
                title: row.get(1)?,
                visited_at: row.get(2)?,
            })
        })?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::bookmarks::{BookmarkReply, BookmarkRequest};
    use zephium_core::ids::{ItemId, SpaceId};
    use zephium_core::item::{Placement, SpaceSection};
    use zephium_core::profiles::ProfileKind;
    use zephium_core::resources::*;
    use zephium_core::session::{
        PersistedItem, PersistedKind, PersistedProfile, PersistedSpace, SessionState,
    };

    fn everything() -> Categories {
        Categories {
            passwords: false,
            history: true,
            ..Categories::default()
        }
    }

    /// A session of one tab in each named profile, the first the default.
    fn session(profiles: &[(&str, &str)]) -> SessionState {
        let mut state = SessionState::default();
        for (index, (name, url)) in profiles.iter().enumerate() {
            let profile = ProfileId::generate();
            let space = SpaceId::generate();
            state.profiles.push(PersistedProfile {
                id: profile,
                name: (*name).into(),
                kind: if index == 0 {
                    ProfileKind::Default
                } else {
                    ProfileKind::Named
                },
            });
            state.spaces.push(PersistedSpace {
                id: space,
                profile,
                name: "Home".into(),
                look: Default::default(),
            });
            state.items.push(PersistedItem {
                id: ItemId::generate(),
                parent: None,
                placement: Placement::Space {
                    space,
                    section: SpaceSection::Today,
                },
                kind: PersistedKind::Tab {
                    url: (*url).into(),
                    title: "Page".into(),
                    zoom: 1.0,
                    last_active_ms: None,
                    custom_title: None,
                },
            });
            state.active_space.get_or_insert(space);
        }
        zephium_core::session::canonicalize(state)
    }

    fn bookmark(hub: &mut Hub, profile: ProfileId, folder: &str, url: &str) {
        let top = hub.bookmarks(profile, BookmarkRequest::Children { parent: None });
        let BookmarkReply::Nodes(nodes) = top else {
            panic!("{top:?}");
        };
        let parent = match nodes.iter().find(|node| node.title == folder) {
            Some(node) => node.id,
            None => match hub.bookmarks(
                profile,
                BookmarkRequest::AddFolder {
                    parent: None,
                    title: folder.into(),
                },
            ) {
                BookmarkReply::Added(id) => id,
                other => panic!("{other:?}"),
            },
        };
        let added = hub.bookmarks(
            profile,
            BookmarkRequest::AddLink {
                parent: Some(parent),
                title: url.into(),
                url: url.into(),
                if_absent: false,
            },
        );
        assert!(matches!(added, BookmarkReply::Added(_)), "{added:?}");
    }

    fn links(hub: &mut Hub, profile: ProfileId) -> Vec<(Option<String>, String)> {
        let conn = hub.profile_conn(profile).unwrap();
        let list = bookmarks::backup_bookmarks(conn).unwrap();
        let mut links: Vec<_> = list
            .iter()
            .filter_map(|bookmark| {
                let folder = bookmark.parent.map(|at| list[at as usize].title.clone());
                bookmark.url.clone().map(|url| (folder, url))
            })
            .collect();
        links.sort();
        links
    }

    fn task(hub: &mut Hub, profile: ProfileId, title: &str) {
        let command = ResourceCommand {
            version: 1,
            request_id: format!("backup-test-{title:0>16}"),
            intent: ResourceIntent::Create {
                draft: ResourceDraft {
                    title: title.into(),
                    pinned: false,
                    content: ResourceContent::Task {
                        details: Default::default(),
                        description: String::new(),
                        completed: false,
                        due_date: None,
                        due_time: None,
                        status: TaskStatus::Open,
                        assignee: TaskActor::User,
                        origin: TaskActor::User,
                        context: None,
                        sort_key: None,
                        work: None,
                    },
                    related: vec![],
                },
            },
        };
        let conn = hub.profile_conn(profile).unwrap();
        let applied = resources::mutate(conn, profile, command).unwrap();
        assert!(
            matches!(applied, ResourceResponse::Applied { .. }),
            "{applied:?}"
        );
    }

    fn task_titles(hub: &mut Hub, profile: ProfileId) -> Vec<(String, String)> {
        let conn = hub.profile_conn(profile).unwrap();
        let (_, tasks) = resources::backup_tasks(conn).unwrap();
        tasks
            .into_iter()
            .map(|task| (task.id, task.draft.title))
            .collect()
    }

    fn tab_urls(state: &SessionState) -> Vec<String> {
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
    fn one_computer_comes_back_on_another_beside_what_was_there() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut first = Hub::open(old.path().to_path_buf()).unwrap();
        let theirs = session(&[
            ("Personal", "https://atlas.example/"),
            ("Study", "https://folio.example/"),
        ]);
        first.save(&theirs).unwrap();
        let (personal, study) = (theirs.profiles[0].id, theirs.profiles[1].id);
        bookmark(&mut first, personal, "Read", "https://atlas.example/a");
        bookmark(&mut first, study, "Books", "https://folio.example/b");
        task(&mut first, personal, "call");
        first.record_visit(personal, "https://atlas.example/seen", "Seen");
        assert!(first.set_app_setting("ui.density", "compact").unwrap());
        assert!(first.set_app_setting("network.proxy", "socks5").unwrap());

        let content = first.backup_collect(everything(), None).unwrap();
        assert_eq!(content.settings.len(), 1);
        // Through the bytes a backup is sealed from.
        let content = Content::decode(&content.encode().unwrap()).unwrap();

        let mut second = Hub::open(new.path().to_path_buf()).unwrap();
        let local = session(&[("Personal", "https://before.example/")]);
        second.save(&local).unwrap();
        let here = local.profiles[0].id;
        bookmark(&mut second, here, "Read", "https://own.example/");

        let matched = second.backup_profiles(&content).unwrap();
        assert_eq!(matched.get(personal).unwrap(), here);
        let added = matched.get(study).unwrap();
        assert_ne!(added, study);
        let registered = second.load().unwrap().unwrap();
        assert_eq!(registered.profiles.len(), 2);
        assert_eq!(tab_urls(&registered), ["https://before.example/"]);

        let done = second
            .backup_restore(content.clone(), everything(), &matched)
            .unwrap();
        assert_eq!(
            (
                done.bookmarks,
                done.tasks,
                done.visits,
                done.settings,
                done.tabs
            ),
            (2, 1, 1, 1, 2)
        );
        let state = second.load().unwrap().unwrap();
        assert_eq!(
            tab_urls(&state),
            ["https://atlas.example/", "https://folio.example/"]
        );
        assert_eq!(
            links(&mut second, here),
            [
                (Some("Read".into()), "https://atlas.example/a".into()),
                (Some("Read".into()), "https://own.example/".into()),
            ]
        );
        assert_eq!(links(&mut second, added).len(), 1);
        assert_eq!(
            task_titles(&mut second, here),
            task_titles(&mut first, personal)
        );
        assert_eq!(second.app_setting("ui.density").as_deref(), Some("compact"));
        assert_eq!(second.app_setting("network.proxy"), None);

        // Again: nothing is added twice.
        let again = second
            .backup_restore(content, everything(), &matched)
            .unwrap();
        assert_eq!((again.bookmarks, again.tasks, again.visits), (0, 0, 0));
    }

    #[test]
    fn only_the_chosen_rows_are_taken_and_put_back() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut first = Hub::open(old.path().to_path_buf()).unwrap();
        let theirs = session(&[("Personal", "https://atlas.example/")]);
        first.save(&theirs).unwrap();
        let personal = theirs.profiles[0].id;
        bookmark(&mut first, personal, "Read", "https://atlas.example/a");
        first.record_visit(personal, "https://atlas.example/seen", "Seen");

        // History is off unless asked for.
        let usual = Categories {
            passwords: false,
            ..Categories::default()
        };
        let content = first.backup_collect(usual, None).unwrap();
        assert!(content.profiles[0].history.is_empty());
        // Passwords cannot be read without the permit, so there is no copy.
        assert!(first.backup_collect(Categories::default(), None).is_err());

        let mut second = Hub::open(new.path().to_path_buf()).unwrap();
        let local = session(&[("Personal", "https://before.example/")]);
        second.save(&local).unwrap();
        let matched = second.backup_profiles(&content).unwrap();
        let chosen = Categories {
            tabs: false,
            ..usual
        };
        let done = second.backup_restore(content, chosen, &matched).unwrap();
        assert_eq!((done.bookmarks, done.tabs), (1, 0));
        assert_eq!(
            tab_urls(&second.load().unwrap().unwrap()),
            ["https://before.example/"]
        );
    }

    /// The running shell does not know the profiles a restore registers.
    #[test]
    fn after_registering_profiles_the_shells_saves_are_left_out() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut first = Hub::open(old.path().to_path_buf()).unwrap();
        first
            .save(&session(&[
                ("Personal", "https://atlas.example/"),
                ("Study", "https://folio.example/"),
            ]))
            .unwrap();
        let content = first.backup_collect(everything(), None).unwrap();

        let mut second = Hub::open(new.path().to_path_buf()).unwrap();
        let local = session(&[("Personal", "https://before.example/")]);
        second.save(&local).unwrap();
        second.backup_profiles(&content).unwrap();
        let registered = second.load().unwrap().unwrap();
        // Without the guard this is refused as a profile removal, every time.
        second.save(&local).unwrap();
        assert_eq!(second.load().unwrap().unwrap(), registered);
        assert_eq!(registered.profiles.len(), 2);
    }

    #[test]
    fn tabs_that_cannot_be_written_leave_the_settings_as_they_were() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut first = Hub::open(old.path().to_path_buf()).unwrap();
        first
            .save(&session(&[("Personal", "https://atlas.example/")]))
            .unwrap();
        assert!(first.set_app_setting("ui.density", "compact").unwrap());
        let content = first.backup_collect(everything(), None).unwrap();

        let mut second = Hub::open(new.path().to_path_buf()).unwrap();
        let local = session(&[("Personal", "https://before.example/")]);
        second.save(&local).unwrap();
        let matched = second.backup_profiles(&content).unwrap();
        second
            .meta
            .execute_batch(
                "CREATE TEMP TRIGGER no_tabs BEFORE UPDATE ON main.session_snapshot
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        assert!(second
            .backup_restore(content, everything(), &matched)
            .is_none());
        assert_eq!(second.app_setting("ui.density"), None);
        assert_eq!(
            tab_urls(&second.load().unwrap().unwrap()),
            ["https://before.example/"]
        );
    }

    #[test]
    fn a_task_leaves_its_tie_to_work_behind() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut first = Hub::open(old.path().to_path_buf()).unwrap();
        let theirs = session(&[("Personal", "https://atlas.example/")]);
        first.save(&theirs).unwrap();
        let personal = theirs.profiles[0].id;
        task(&mut first, personal, "tied");
        let tie = |draft: &mut ResourceDraft| {
            let ResourceContent::Task { work, .. } = &mut draft.content else {
                panic!("not a task");
            };
            *work = Some(ItemId::generate().to_string());
        };
        let conn = first.profile_conn(personal).unwrap();
        conn.execute(
            "UPDATE user_resources SET work=?1, body=json_set(body,'$.content.work',?1)",
            [ItemId::generate().to_string()],
        )
        .unwrap();
        let mut content = first.backup_collect(everything(), None).unwrap();
        let work = |draft: &ResourceDraft| match &draft.content {
            ResourceContent::Task { work, .. } => work.clone(),
            _ => panic!("not a task"),
        };
        assert_eq!(work(&content.profiles[0].tasks[0].draft), None);

        // Nor is one taken from a copy that says so.
        tie(&mut content.profiles[0].tasks[0].draft);
        let mut second = Hub::open(new.path().to_path_buf()).unwrap();
        let local = session(&[("Personal", "https://before.example/")]);
        second.save(&local).unwrap();
        let matched = second.backup_profiles(&content).unwrap();
        second
            .backup_restore(content, everything(), &matched)
            .unwrap();
        let conn = second.profile_conn(local.profiles[0].id).unwrap();
        let (_, tasks) = resources::backup_tasks(conn).unwrap();
        assert_eq!(work(&tasks[0].draft), None);
    }
}
