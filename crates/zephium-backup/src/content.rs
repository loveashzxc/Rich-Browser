//! What a backup holds: the browser data of every ordinary profile, bounded and
//! versioned apart from the sealed file around it. Nothing here names a cookie,
//! a site's storage, a permission, a certificate exception, a download, a full
//! path on the computer or anything of Work. A note keeps its place inside the
//! notes folder.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zephium_core::ids::ProfileId;
use zephium_core::profiles::ProfileKind;
use zephium_core::resources::ResourceRecord;
use zephium_core::session::SessionState;
use zeroize::Zeroizing;

use crate::{BackupError, MAX_CONTENT_BYTES};

/// The content format this build writes and the newest it reads.
pub const CONTENT_VERSION: u32 = 1;

const MAX_PASSWORDS: usize = 4096;
const MAX_TASK_LISTS: usize = 256;
const MAX_TASKS: usize = 20_000;
const MAX_NOTES: usize = 20_000;
const MAX_VISITS: usize = 50_000;
const MAX_EXTENSIONS: usize = 512;

/// The settings that travel, by key. Whatever belongs to one computer, to
/// Work or to its protection (proxy, SmartScreen, background running, the
/// default browser, folders, the new-tab picture) stays where it is.
pub const SETTINGS: &[&str] = &[
    "appearance",
    "focus.blocked",
    "focus.breaks",
    "focus.goal",
    "focus.minutes",
    "keymap",
    "launcher.double-tap",
    "launcher.shortcut",
    "notes.enabled",
    "performance.after",
    "performance.custom",
    "performance.exceptions",
    "performance.memory",
    "performance.sleep",
    "search.custom-url",
    "search.engine",
    "search.history",
    "search.shortcuts",
    "search.suggestions",
    "sidebar.mode",
    "sidebar.shown",
    "sidebar.width",
    "tabs.after-close",
    "tabs.archive",
    "tabs.auto-folders",
    "tabs.automatic-pip",
    "tabs.close-button",
    "tabs.external-position",
    "tabs.home",
    "tabs.new-page",
    "tabs.new-position",
    "tabs.startup",
    "tabs.startup-pages",
    "tabs.switch-to-open",
    "tabs.video-window-off",
    "tasks.enabled",
    "time.enabled",
    "time.retention",
    "time.track",
    "ui.accent",
    "ui.address-layout",
    "ui.button-bookmarks",
    "ui.button-downloads",
    "ui.button-extensions",
    "ui.button-passwords",
    "ui.button-tabs",
    "ui.code-font",
    "ui.contrast",
    "ui.density",
    "ui.folio-accent",
    "ui.folio-colors",
    "ui.font",
    "ui.font-size",
    "ui.language",
    "ui.material",
    "ui.newtab-clock",
    "ui.newtab-clock-format",
    "ui.newtab-dim",
    "ui.newtab-focus",
    "ui.newtab-greeting",
    "ui.newtab-name",
    "ui.newtab-search-position",
    "ui.newtab-tasks",
    "ui.newtab-trackers",
    "ui.newtab-wordmark",
    "ui.reduce-motion",
    "ui.tab-layout",
    "ui.text-size",
    "ui.theme",
    "ui.theme-contrast",
    "ui.theme-custom",
    "ui.window-tint",
    "zoom.default",
];

/// Whether a setting may go into a backup or come out of one.
pub fn setting_allowed(key: &str, value: &str) -> bool {
    SETTINGS.contains(&key)
        && match key {
            // Read back through their own parsers, which drop what they
            // cannot use.
            "keymap" => value.len() <= 64 * 1024,
            "launcher.shortcut" | "launcher.double-tap" => value.len() <= 64,
            _ => zephium_core::preferences::value_allowed(key, value),
        }
}

/// What the person chose to keep: one row of the interface each.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Categories {
    /// Saved passwords.
    pub passwords: bool,
    /// Tabs, folders and spaces.
    pub tabs: bool,
    /// Bookmarks.
    pub bookmarks: bool,
    /// Settings and appearance.
    pub settings: bool,
    /// Notes and tasks.
    pub notes: bool,
    /// The list of extensions, never the extensions themselves.
    pub extensions: bool,
    /// Browsing history.
    pub history: bool,
}

impl Default for Categories {
    fn default() -> Self {
        Self {
            passwords: true,
            tabs: true,
            bookmarks: true,
            settings: true,
            notes: true,
            extensions: true,
            history: false,
        }
    }
}

/// A password in the content: wiped when dropped, and never printable.
#[derive(Clone)]
pub struct Secret(pub Zeroizing<String>);

impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|text| Self(Zeroizing::new(text)))
    }
}

/// One saved account.
#[derive(Clone, Serialize, Deserialize)]
pub struct Password {
    /// The site's origin.
    pub origin: String,
    /// The login, possibly empty.
    pub username: String,
    /// The password.
    pub password: Secret,
    /// The note, if any.
    pub note: Option<String>,
}

/// A bookmark or a bookmark folder.
#[derive(Clone, Serialize, Deserialize)]
pub struct Bookmark {
    /// Its folder, as a place earlier in the same list.
    pub parent: Option<u32>,
    /// Its title.
    pub title: String,
    /// `None` for a folder.
    pub url: Option<String>,
    /// Unix seconds.
    pub added_at: i64,
}

/// One note file.
#[derive(Clone, Serialize, Deserialize)]
pub struct Note {
    /// The note's id.
    pub id: String,
    /// Its place inside the notes folder, so its folders come back; never a
    /// full path.
    #[serde(default)]
    pub path: String,
    /// The file's Markdown.
    pub markdown: String,
    /// Whether it is pinned.
    pub pinned: bool,
    /// Whether it is in the trash.
    pub trashed: bool,
    /// Milliseconds since the Unix epoch.
    pub modified: i64,
}

/// A task list's name.
#[derive(Clone, Serialize, Deserialize)]
pub struct TaskListName {
    /// The list's id.
    pub id: String,
    /// Its title.
    pub title: String,
}

/// One visit in the history.
#[derive(Clone, Serialize, Deserialize)]
pub struct Visit {
    /// The address.
    pub url: String,
    /// The page's title.
    pub title: String,
    /// Unix seconds.
    pub visited_at: i64,
}

/// An installed extension, for the person to install again.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Extension {
    /// The store's id.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// What belongs to one profile.
#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    /// The id it had on the computer that made the copy.
    pub id: ProfileId,
    /// Its name.
    pub name: String,
    /// The first profile or one the person added.
    pub kind: ProfileKind,
    /// Saved accounts.
    #[serde(default)]
    pub passwords: Vec<Password>,
    /// Bookmarks, each folder before its contents.
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    /// Notes.
    #[serde(default)]
    pub notes: Vec<Note>,
    /// Task lists.
    #[serde(default)]
    pub task_lists: Vec<TaskListName>,
    /// Tasks.
    #[serde(default)]
    pub tasks: Vec<ResourceRecord>,
    /// History, only when the person turned it on.
    #[serde(default)]
    pub history: Vec<Visit>,
    /// Installed extensions.
    #[serde(default)]
    pub extensions: Vec<Extension>,
}

impl Profile {
    /// An empty profile under its name.
    pub fn named(id: ProfileId, name: String, kind: ProfileKind) -> Self {
        Self {
            id,
            name,
            kind,
            passwords: Vec::new(),
            bookmarks: Vec::new(),
            notes: Vec::new(),
            task_lists: Vec::new(),
            tasks: Vec::new(),
            history: Vec::new(),
            extensions: Vec::new(),
        }
    }
}

/// Everything one backup holds.
#[derive(Clone, Serialize, Deserialize)]
pub struct Content {
    /// [`CONTENT_VERSION`] of the build that wrote it.
    pub version: u32,
    /// Unix seconds.
    pub taken_at: u64,
    /// Which rows were on: tells an empty list from one left out.
    pub categories: Categories,
    /// Tabs, folders and spaces, without the recently closed.
    pub session: Option<SessionState>,
    /// The ordinary profiles.
    pub profiles: Vec<Profile>,
    /// Settings by key, only those of [`SETTINGS`].
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

struct Counter(usize);

impl std::io::Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Content {
    /// The bytes to seal. Refused over the size a backup may have.
    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>, BackupError> {
        self.check()?;
        let mut size = Counter(0);
        serde_json::to_writer(&mut size, self).map_err(|_| BackupError::Damaged)?;
        if size.0 > MAX_CONTENT_BYTES {
            return Err(BackupError::TooLarge);
        }
        // One allocation, so no earlier copy of a password is left behind.
        let mut bytes = Zeroizing::new(Vec::with_capacity(size.0));
        serde_json::to_writer(&mut *bytes, self).map_err(|_| BackupError::Damaged)?;
        Ok(bytes)
    }

    /// Reads an opened backup whole, or refuses it whole.
    pub fn decode(bytes: &[u8]) -> Result<Self, BackupError> {
        #[derive(Deserialize)]
        struct Head {
            version: u32,
        }
        if bytes.len() > MAX_CONTENT_BYTES {
            return Err(BackupError::TooLarge);
        }
        let head: Head = serde_json::from_slice(bytes).map_err(|_| BackupError::Damaged)?;
        if head.version > CONTENT_VERSION {
            return Err(BackupError::NewerVersion);
        }
        let content: Self = serde_json::from_slice(bytes).map_err(|_| BackupError::Damaged)?;
        content.check()?;
        Ok(content)
    }

    fn check(&self) -> Result<(), BackupError> {
        let bounded = self.version == CONTENT_VERSION
            && self.profiles.len() <= zephium_core::session::MAX_SESSION_PROFILES
            && self.settings.len() <= SETTINGS.len()
            && self.profiles.iter().all(|profile| {
                profile.kind != ProfileKind::Incognito
                    && profile.passwords.len() <= MAX_PASSWORDS
                    && profile.bookmarks.len() <= zephium_core::bookmarks::MAX_BOOKMARKS as usize
                    && profile.notes.len() <= MAX_NOTES
                    && profile.task_lists.len() <= MAX_TASK_LISTS
                    && profile.tasks.len() <= MAX_TASKS
                    && profile.history.len() <= MAX_VISITS
                    && profile.extensions.len() <= MAX_EXTENSIONS
                    && folders_come_first(&profile.bookmarks)
            });
        if bounded {
            Ok(())
        } else {
            Err(BackupError::Damaged)
        }
    }

    /// What tells two copies apart: not when they were taken, nor which tab
    /// happened to be in front.
    pub fn fingerprint(&self) -> Result<[u8; 32], BackupError> {
        let mut same = self.clone();
        same.taken_at = 0;
        if let Some(session) = &mut same.session {
            session.active_space = None;
            session.active_item = None;
            for item in &mut session.items {
                if let zephium_core::session::PersistedKind::Tab { last_active_ms, .. } =
                    &mut item.kind
                {
                    *last_active_ms = None;
                }
            }
        }
        let bytes = same.encode()?;
        let mut digest = [0; 32];
        digest.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref());
        Ok(digest)
    }
}

/// Every parent is an earlier folder of the same list, so the list is a tree.
fn folders_come_first(bookmarks: &[Bookmark]) -> bool {
    bookmarks.iter().enumerate().all(|(index, bookmark)| {
        bookmark.parent.is_none_or(|parent| {
            (parent as usize) < index && bookmarks[parent as usize].url.is_none()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::ids::{ItemId, SpaceId};
    use zephium_core::item::{Placement, SpaceSection};
    use zephium_core::session::{PersistedItem, PersistedKind};

    fn content() -> Content {
        let mut profile = Profile::named(
            ProfileId::generate(),
            "Personal".into(),
            ProfileKind::Default,
        );
        profile.passwords.push(Password {
            origin: "https://atlas.example".into(),
            username: "anna".into(),
            password: Secret(Zeroizing::new("one \"two\" \u{416}".into())),
            note: None,
        });
        Content {
            version: CONTENT_VERSION,
            taken_at: 1_700_000_000,
            categories: Categories::default(),
            session: None,
            profiles: vec![profile],
            settings: [("ui.density".into(), "compact".into())].into(),
        }
    }

    #[test]
    fn what_is_written_reads_back() {
        let read = Content::decode(&content().encode().unwrap()).unwrap();
        assert_eq!(read.taken_at, 1_700_000_000);
        assert_eq!(
            *read.profiles[0].passwords[0].password.0,
            "one \"two\" \u{416}"
        );
        assert_eq!(read.settings["ui.density"], "compact");
        assert!(!read.categories.history);
    }

    #[test]
    fn a_later_or_broken_content_is_refused_whole() {
        let refused = |bytes: &[u8]| Content::decode(bytes).err();
        assert_eq!(
            refused(br#"{"version":2,"anything":true}"#),
            Some(BackupError::NewerVersion)
        );
        assert_eq!(refused(br#"{"version":1}"#), Some(BackupError::Damaged));
        assert_eq!(refused(b"not json"), Some(BackupError::Damaged));
        let mut looped = content();
        looped.profiles[0].bookmarks.push(Bookmark {
            parent: Some(0),
            title: "itself".into(),
            url: None,
            added_at: 0,
        });
        assert_eq!(looped.encode().err(), Some(BackupError::Damaged));
        let mut private = content();
        private.profiles[0].kind = ProfileKind::Incognito;
        assert_eq!(private.encode().err(), Some(BackupError::Damaged));
    }

    #[test]
    fn only_listed_settings_travel() {
        for key in SETTINGS {
            let own = matches!(*key, "keymap") || key.starts_with("launcher.");
            assert!(
                own || zephium_core::preferences::KEYS.contains(key),
                "{key}"
            );
        }
        for key in [
            "network.proxy",
            "network.proxy-address",
            "privacy.smartscreen",
            "app.background",
            "work.enabled",
            "work.screenshots",
            "downloads.path",
            "ui.newtab-image",
            "ui.newtab-background",
            "onboarding",
        ] {
            assert!(!setting_allowed(key, "true"), "{key}");
        }
        assert!(setting_allowed("ui.density", "compact"));
        assert!(!setting_allowed("ui.density", "file:///c:/"));
    }

    #[test]
    fn looking_at_another_tab_is_not_a_change() {
        let tab = |id, last_active_ms| PersistedItem {
            id,
            parent: None,
            placement: Placement::Space {
                space: SpaceId::generate(),
                section: SpaceSection::Today,
            },
            kind: PersistedKind::Tab {
                url: "https://atlas.example/".into(),
                title: "Atlas".into(),
                zoom: 1.0,
                last_active_ms,
                custom_title: None,
            },
        };
        let id = ItemId::generate();
        let mut before = content();
        before.session = Some(SessionState {
            items: vec![tab(id, Some(1_000))],
            ..SessionState::default()
        });
        let mut after = before.clone();
        after.taken_at += 100;
        let session = after.session.as_mut().unwrap();
        session.active_item = Some(id);
        if let PersistedKind::Tab { last_active_ms, .. } = &mut session.items[0].kind {
            *last_active_ms = Some(2_000);
        }
        assert_eq!(before.fingerprint().unwrap(), after.fingerprint().unwrap());
        after.settings.insert("ui.font-size".into(), "15".into());
        assert_ne!(before.fingerprint().unwrap(), after.fingerprint().unwrap());
    }
}
