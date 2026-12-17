//! Reads the open-session files of other browsers, never their cookie,
//! login, history, or recently closed tabs stores.
use crate::{mozlz4, Browser, ImportError};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const MAX_OPEN_TABS: usize = 500;
const MAX_ENCODED: usize = 32 * 1024 * 1024;
const MAX_DIR_RECORDS: usize = 256;
const MAX_COMMANDS: usize = 300_000;
const MAX_REPLAY_TABS: usize = 10_000;
const MAX_URL_BYTES: usize = 16_384;
const MAX_TITLE_CHARS: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTab {
    pub url: String,
    pub title: String,
}

pub struct OpenTabs {
    pub sites: Vec<OpenTab>,
    pub partial: bool,
}

impl OpenTab {
    fn new(raw_url: &str, title: &str) -> Option<Self> {
        if raw_url.len() > MAX_URL_BYTES || !zephium_core::navigation::is_allowed_str(raw_url) {
            return None;
        }
        let url = url::Url::parse(raw_url).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        Some(Self {
            url: url.into(),
            title: title.chars().take(MAX_TITLE_CHARS).collect(),
        })
    }
}

/// Looks only at names/metadata during discovery. Encrypted-only sources
/// are offered so an explicit request can report why they cannot be read.
pub(crate) fn available(root: &Path, browser: Browser) -> bool {
    match browser {
        Browser::Zen => {
            available_path(mozilla_path(root, true)) || available_path(mozilla_path(root, false))
        }
        browser if browser.is_firefox_family() => available_path(mozilla_path(root, false)),
        Browser::Zephium => false,
        _ => available_path(chromium_path(root)) || encrypted_directory(root),
    }
}

fn available_path(path: Result<Option<PathBuf>, ImportError>) -> bool {
    !matches!(path, Ok(None))
}

pub(crate) fn read(root: &Path, browser: Browser) -> Result<OpenTabs, ImportError> {
    let sites = match browser {
        Browser::Zen => {
            let zen = mozilla_path(root, true)?;
            let gecko = mozilla_path(root, false)?;
            if zen.is_none() && gecko.is_none() {
                return Err(ImportError::Missing);
            }
            // Some releases keep the sidebar and the window list separately.
            let mut rows = Vec::new();
            for path in [zen, gecko].into_iter().flatten() {
                rows.extend(mozilla(&read_bounded(root, &path, false)?)?);
            }
            rows
        }
        browser if browser.is_firefox_family() => {
            let path = mozilla_path(root, false)?.ok_or(ImportError::Missing)?;
            mozilla(&read_bounded(root, &path, false)?)?
        }
        Browser::Zephium => return Err(ImportError::Missing),
        _ => {
            let path = chromium_path(root)?.ok_or_else(|| {
                if encrypted_directory(root) {
                    ImportError::Encrypted
                } else {
                    ImportError::Missing
                }
            })?;
            chromium(&read_bounded(root, &path, true)?)?
        }
    };
    let mut seen = HashSet::new();
    let mut sites = sites.into_iter().filter(|tab| seen.insert(tab.url.clone()));
    let limited = sites.by_ref().take(MAX_OPEN_TABS).collect();
    Ok(OpenTabs {
        sites: limited,
        partial: sites.next().is_some(),
    })
}

fn encrypted_directory(root: &Path) -> bool {
    // Metadata alone. Never inspect the files in this directory.
    root.join("Sessions_Encrypted").is_dir()
}

fn exists_as_file(path: &Path) -> Result<bool, ImportError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(meta) if meta.file_type().is_symlink() => Err(ImportError::Unreadable),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn session_directory(root: &Path, directory: &Path) -> Result<bool, ImportError> {
    match fs::symlink_metadata(directory) {
        Ok(meta) if meta.is_dir() => {
            let root = root.canonicalize()?;
            if !directory.canonicalize()?.starts_with(root) {
                return Err(ImportError::Unreadable);
            }
            Ok(true)
        }
        Ok(meta) if meta.file_type().is_symlink() => Err(ImportError::Unreadable),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn latest<K: Ord>(
    root: &Path,
    directory: &Path,
    key: impl Fn(&str) -> Option<K>,
) -> Result<Option<PathBuf>, ImportError> {
    if !session_directory(root, directory)? {
        return Ok(None);
    }
    let mut selected: Option<(K, PathBuf)> = None;
    for (count, entry) in fs::read_dir(directory)?.enumerate() {
        if count >= MAX_DIR_RECORDS {
            return Err(ImportError::Unreadable);
        }
        let entry = entry?;
        let name = entry.file_name();
        let Some(key) = name.to_str().and_then(&key) else {
            continue;
        };
        if selected
            .as_ref()
            .is_none_or(|(existing, _)| &key > existing)
            && exists_as_file(&entry.path())?
        {
            selected = Some((key, entry.path()));
        }
    }
    Ok(selected.map(|(_, path)| path))
}

fn chromium_path(root: &Path) -> Result<Option<PathBuf>, ImportError> {
    // Chromium's Tabs_* files persist the separately managed recently-closed
    // list. They are intentionally not a fallback for the window/session file.
    latest(root, &root.join("Sessions"), |name| {
        let stamp = name.strip_prefix("Session_")?;
        stamp
            .bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| stamp.parse::<u64>().ok())
            .flatten()
    })
}

fn mozilla_path(root: &Path, zen: bool) -> Result<Option<PathBuf>, ImportError> {
    let (main, backups, fixed) = if zen {
        (
            "zen-sessions.jsonlz4",
            "zen-sessions-backup",
            &["clean.jsonlz4", "recovery.baklz4"][..],
        )
    } else {
        (
            "sessionstore.jsonlz4",
            "sessionstore-backups",
            &["recovery.jsonlz4", "recovery.baklz4", "previous.jsonlz4"][..],
        )
    };
    let main = root.join(main);
    if exists_as_file(&main)? {
        return Ok(Some(main));
    }
    let backups = root.join(backups);
    if !session_directory(root, &backups)? {
        return Ok(None);
    }
    for name in fixed {
        let path = backups.join(name);
        if exists_as_file(&path)? {
            return Ok(Some(path));
        }
    }
    latest(root, &backups, |name| {
        let stamp = if zen {
            name.strip_prefix("zen-sessions-")?
                .strip_suffix(".jsonlz4")?
        } else {
            name.strip_prefix("upgrade.jsonlz4-")?
        };
        (!stamp.is_empty()
            && stamp.len() <= 32
            && stamp.bytes().all(|c| c.is_ascii_digit() || c == b'-'))
        .then(|| stamp.to_owned())
    })
}

fn read_bounded(root: &Path, path: &Path, snss: bool) -> Result<Vec<u8>, ImportError> {
    if !exists_as_file(path)? {
        return Err(ImportError::Missing);
    }
    let path = path.canonicalize()?;
    if !path.starts_with(root.canonicalize()?) {
        return Err(ImportError::Unreadable);
    }
    let mut file = File::open(path)?;
    if file.metadata()?.len() > MAX_ENCODED as u64 {
        return Err(ImportError::Unreadable);
    }
    let mut bytes = Vec::new();
    if snss {
        // Decide from the fixed header. Never load the body of an encrypted file.
        let mut header = [0; 8];
        file.read_exact(&mut header)?;
        chromium_version(&header)?;
        bytes.extend(header);
    }
    file.take((MAX_ENCODED + 1 - bytes.len()) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_ENCODED {
        return Err(ImportError::Unreadable);
    }
    Ok(bytes)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MozSession {
    windows: Option<Vec<MozWindow>>,
    tabs: Option<Vec<MozTab>>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct MozWindow {
    is_private: bool,
    tabs: Vec<MozTab>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct MozTab {
    is_private: bool,
    index: Option<u32>,
    entries: Vec<MozEntry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MozEntry {
    url: String,
    title: Option<String>,
}

fn mozilla(bytes: &[u8]) -> Result<Vec<OpenTab>, ImportError> {
    let decoded = mozlz4::decode(bytes).ok_or(ImportError::Unreadable)?;
    let session: MozSession =
        serde_json::from_slice(&decoded).map_err(|_| ImportError::Unreadable)?;
    if session.windows.is_none() && session.tabs.is_none() {
        return Err(ImportError::Unreadable);
    }
    let tabs = session.tabs.into_iter().flatten().chain(
        session
            .windows
            .into_iter()
            .flatten()
            .filter(|window| !window.is_private)
            .flat_map(|window| window.tabs),
    );
    let mut rows = Vec::new();
    for (count, tab) in tabs.enumerate() {
        if count >= MAX_REPLAY_TABS {
            return Err(ImportError::Unreadable);
        }
        if tab.is_private {
            continue;
        }
        let selected = match tab.index {
            Some(index) => index
                .checked_sub(1)
                .and_then(|index| tab.entries.get(index as usize)),
            None => tab.entries.last(),
        };
        if let Some(row) = selected
            .and_then(|entry| OpenTab::new(&entry.url, entry.title.as_deref().unwrap_or_default()))
        {
            rows.push(row);
        }
    }
    Ok(rows)
}

fn chromium_version(bytes: &[u8]) -> Result<u32, ImportError> {
    let bytes = bytes.strip_prefix(b"SNSS").ok_or(ImportError::Unreadable)?;
    match u32::from_le_bytes(
        bytes
            .get(..4)
            .and_then(|word| word.try_into().ok())
            .ok_or(ImportError::Unreadable)?,
    ) {
        1 => Ok(1), // historical cleartext format
        3 => Ok(3), // complete initial state is marked by command 255
        2 | 4 | 5 => Err(ImportError::Encrypted),
        _ => Err(ImportError::Unreadable),
    }
}

#[derive(Default)]
struct ChromeTab {
    window: Option<i32>,
    order: Option<i32>,
    selected: i32,
    nav: BTreeMap<i32, Option<OpenTab>>,
}

impl ChromeTab {
    /// Apply deletion of a contiguous range in the existing navigation list.
    fn prune(&mut self, from: i32, count: i32) -> Option<()> {
        let end = from.checked_add(count)?;
        if from < 0 || count <= 0 {
            return None;
        }
        if self.selected >= end {
            self.selected -= count;
        } else if self.selected >= from {
            self.selected = from - 1;
        }
        self.nav = std::mem::take(&mut self.nav)
            .into_iter()
            .filter_map(|(index, row)| {
                if index < from {
                    Some((index, row))
                } else if index >= end {
                    Some((index - count, row))
                } else {
                    None
                }
            })
            .collect();
        Some(())
    }
}

fn number(bytes: &mut &[u8]) -> Option<i32> {
    let (value, rest) = bytes.split_at_checked(4)?;
    *bytes = rest;
    Some(i32::from_le_bytes(value.try_into().ok()?))
}

fn pickle_string<'a>(bytes: &mut &'a [u8], width: usize) -> Option<&'a [u8]> {
    let count = usize::try_from(number(bytes)?).ok()?.checked_mul(width)?;
    let (field, rest) = bytes.split_at_checked(count.checked_add(3)? & !3)?;
    *bytes = rest;
    field.get(..count)
}

fn navigation(data: &[u8]) -> Option<(i32, i32, Option<OpenTab>)> {
    let mut bytes = data;
    let size = usize::try_from(number(&mut bytes)?).ok()?;
    if bytes.len() != size {
        return None;
    }
    let id = number(&mut bytes)?;
    let index = number(&mut bytes)?;
    let raw_url = std::str::from_utf8(pickle_string(&mut bytes, 1)?).ok()?;
    let title = pickle_string(&mut bytes, 2)?;
    // No parsing of the serialization tail (page state, referrer, form state).
    let title: String = char::decode_utf16(
        title
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]])),
    )
    .take(MAX_TITLE_CHARS)
    .map(|ch| ch.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect();
    Some((id, index, OpenTab::new(raw_url, &title)))
}

fn chromium(bytes: &[u8]) -> Result<Vec<OpenTab>, ImportError> {
    let version = chromium_version(bytes)?;
    replay_chromium(bytes.get(8..).ok_or(ImportError::Unreadable)?, version)
        .ok_or(ImportError::Unreadable)
}

fn replay_chromium(mut bytes: &[u8], version: u32) -> Option<Vec<OpenTab>> {
    let mut open: HashMap<i32, ChromeTab> = HashMap::new();
    let mut closed_windows = HashSet::new();
    let mut marker = version == 1;
    let mut records = 0;
    while !bytes.is_empty() {
        records += 1;
        if records > MAX_COMMANDS || open.len() > MAX_REPLAY_TABS {
            return None;
        }
        let (size, rest) = bytes.split_at_checked(2)?;
        let size = usize::from(u16::from_le_bytes(size.try_into().ok()?));
        let (record, rest) = rest.split_at_checked(size)?;
        bytes = rest;
        let (&kind, mut body) = record.split_first()?;
        // Only SessionService's open-window membership, order, selected
        // navigation and removals are needed from its replay format.
        match kind {
            0 => {
                let window = number(&mut body)?;
                let tab = number(&mut body)?;
                open.entry(tab).or_default().window = Some(window);
            }
            2 => {
                let id = number(&mut body)?;
                open.entry(id).or_default().order = Some(number(&mut body)?);
            }
            5 => {
                let id = number(&mut body)?;
                let index = number(&mut body)?;
                open.entry(id)
                    .or_default()
                    .nav
                    .retain(|key, _| *key < index);
            }
            6 => {
                let (id, index, row) = navigation(body)?;
                if index < 0 {
                    return None;
                }
                open.entry(id).or_default().nav.insert(index, row);
            }
            7 => {
                let id = number(&mut body)?;
                open.entry(id).or_default().selected = number(&mut body)?;
            }
            11 | 24 => {
                let id = number(&mut body)?;
                let (from, count) = if kind == 11 {
                    (0, number(&mut body)?)
                } else {
                    (number(&mut body)?, number(&mut body)?)
                };
                open.entry(id).or_default().prune(from, count)?;
            }
            16 => {
                open.remove(&number(&mut body)?);
            }
            17 => {
                closed_windows.insert(number(&mut body)?);
            }
            255 if body.is_empty() => {
                marker = true;
            }
            255 => return None,
            _ => {}
        }
    }
    if !marker {
        return None;
    }
    let mut rows = Vec::new();
    for (id, mut tab) in open {
        let Some(window) = tab
            .window
            .filter(|&window| window > 0 && !closed_windows.contains(&window))
        else {
            continue;
        };
        if id > 0 {
            if let Some(Some(row)) = tab.nav.remove(&tab.selected) {
                rows.push((window, tab.order.unwrap_or(i32::MAX), id, row));
            }
        }
    }
    rows.sort_unstable_by_key(|(window, order, id, _)| (*window, *order, *id));
    Some(rows.into_iter().map(|(_, _, _, row)| row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn cmd(file: &mut Vec<u8>, id: u8, data: &[u8]) {
        file.extend((u16::try_from(data.len()).unwrap() + 1).to_le_bytes());
        file.push(id);
        file.extend(data);
    }

    fn ints(file: &mut Vec<u8>, id: u8, values: &[i32]) {
        let data: Vec<u8> = values.iter().flat_map(|x| x.to_le_bytes()).collect();
        cmd(file, id, &data);
    }

    fn nav(file: &mut Vec<u8>, tab: i32, index: i32, url: &str, title: &str) {
        let mut data = Vec::new();
        data.extend(tab.to_le_bytes());
        data.extend(index.to_le_bytes());
        data.extend(u32::try_from(url.len()).unwrap().to_le_bytes());
        data.extend(url.as_bytes());
        data.resize(data.len().next_multiple_of(4), 0);
        let title: Vec<u16> = title.encode_utf16().collect();
        data.extend(u32::try_from(title.len()).unwrap().to_le_bytes());
        data.extend(title.into_iter().flat_map(|c| c.to_le_bytes()));
        data.resize(data.len().next_multiple_of(4), 0);
        let mut body = u32::try_from(data.len()).unwrap().to_le_bytes().to_vec();
        body.extend(data);
        cmd(file, 6, &body);
    }

    fn header(version: u32) -> Vec<u8> {
        [b"SNSS".as_slice(), &version.to_le_bytes()].concat()
    }

    fn chromium_fixture() -> Vec<u8> {
        let mut data = header(3);
        for (window, tab) in [(7, 11), (7, 12), (7, 13), (8, 14), (7, 15)] {
            ints(&mut data, 0, &[window, tab]);
            ints(&mut data, 2, &[tab, 20 - tab]);
            ints(&mut data, 7, &[tab, 0]);
        }
        nav(&mut data, 11, 0, "https://prior.example", "Prior");
        nav(&mut data, 11, 1, "https://current.example", "Bástion 🦁");
        ints(&mut data, 7, &[11, 1]);
        nav(&mut data, 12, 0, "https://first.example", "First");
        nav(&mut data, 13, 0, "https://closed.example", "Closed tab");
        nav(&mut data, 14, 0, "https://window.example", "Closed window");
        nav(&mut data, 15, 0, "https://ok.example", "Old page");
        nav(
            &mut data,
            15,
            1,
            "chrome://settings/",
            "Internal current page",
        );
        ints(&mut data, 7, &[15, 1]);
        cmd(&mut data, 255, &[]);
        ints(&mut data, 16, &[13, 0, 0, 0]);
        ints(&mut data, 17, &[8, 0, 0, 0]);
        data
    }

    fn moz_bytes(data: &serde_json::Value) -> Vec<u8> {
        let json = serde_json::to_vec(data).unwrap();
        let size = u32::try_from(json.len()).unwrap();
        let mut result = b"mozLz40\0".to_vec();
        result.extend(size.to_le_bytes());
        result.push((size.min(15) as u8) << 4);
        if size >= 15 {
            let count = size - 15;
            result.extend(std::iter::repeat_n(255, (count / 255) as usize));
            result.push((count % 255) as u8);
        }
        result.extend(json);
        result
    }

    #[test]
    fn open_tabs_chromium_replays_window_state_without_importing_history_or_closed_tabs() {
        let tabs = chromium(&chromium_fixture()).unwrap();
        assert_eq!(
            tabs,
            [
                OpenTab {
                    url: "https://first.example/".into(),
                    title: "First".into()
                },
                OpenTab {
                    url: "https://current.example/".into(),
                    title: "Bástion 🦁".into()
                },
            ]
        );
    }

    #[test]
    fn open_tabs_chromium_rejects_encrypted_truncated_and_unfinished_files() {
        assert!(matches!(chromium(&header(5)), Err(ImportError::Encrypted)));
        assert!(matches!(chromium(&header(3)), Err(ImportError::Unreadable)));
        let mut bad = chromium_fixture();
        bad.pop();
        assert!(matches!(chromium(&bad), Err(ImportError::Unreadable)));
        assert!(matches!(chromium(&[0; 11]), Err(ImportError::Unreadable)));
    }

    #[test]
    fn open_tabs_chromium_uses_only_numeric_session_names_and_last_state() {
        let root = tempfile::tempdir().unwrap();
        let sessions = root.path().join("Sessions");
        fs::create_dir(&sessions).unwrap();
        fs::write(sessions.join("Tabs_100"), chromium_fixture()).unwrap();
        fs::write(sessions.join("Session_99.txt"), chromium_fixture()).unwrap();
        assert!(!available(root.path(), Browser::Comet));
        assert!(matches!(
            read(root.path(), Browser::Comet),
            Err(ImportError::Missing)
        ));
        fs::create_dir(root.path().join("Sessions_Encrypted")).unwrap();
        assert!(available(root.path(), Browser::Comet));
        assert!(matches!(
            read(root.path(), Browser::Comet),
            Err(ImportError::Encrypted)
        ));
        fs::write(sessions.join("Session_9"), header(3)).unwrap();
        fs::write(sessions.join("Session_10"), chromium_fixture()).unwrap();
        assert_eq!(read(root.path(), Browser::Comet).unwrap().sites.len(), 2);
    }

    #[test]
    fn open_tabs_mozilla_selects_current_entries_and_skips_private_and_closed() {
        let data = json!({
            "windows": [{
                "tabs": [
                    {"index": 2, "entries": [
                        {"url":"https://prior.example"}, {"url":"https://present.example", "title":"Now"}
                    ], "formdata": {"ignored":"not imported"}},
                    {"index": 2, "entries": [{"url":"https://not-current.example"}, {"url":"about:config"}]},
                    {"index": 1, "entries": [{"url":"https://user:dummy@example.invalid"}]}
                ],
                "_closedTabs": [{"state": {"entries":[{"url":"https://closed.example"}]}}]
            }, {
                "isPrivate": true, "tabs":[{"entries":[{"url":"https://private.example"}]}]
            }],
            "_closedWindows": [{"tabs":[{"entries":[{"url":"https://closedwindow.example"}]}]}]
        });
        let file = tempfile::tempdir().unwrap();
        fs::write(file.path().join("sessionstore.jsonlz4"), moz_bytes(&data)).unwrap();
        assert_eq!(
            read(file.path(), Browser::Firefox).unwrap().sites,
            [OpenTab {
                url: "https://present.example/".into(),
                title: "Now".into()
            }]
        );
    }

    #[test]
    fn open_tabs_zen_merges_current_sidebar_with_firefox_windows_without_duplicates() {
        let root = tempfile::tempdir().unwrap();
        let z = root.path().join("zen-sessions-backup");
        fs::create_dir(&z).unwrap();
        fs::write(
            z.join("clean.jsonlz4"),
            moz_bytes(&json!({"tabs": [
                {"index":1, "entries":[{"url":"https://sidebar.example", "title":"Sidebar"}]},
                {"index":1, "entries":[{"url":"https://shared.example/"}]}
            ]})),
        )
        .unwrap();
        let f = root.path().join("sessionstore-backups");
        fs::create_dir(&f).unwrap();
        fs::write(
            f.join("recovery.jsonlz4"),
            moz_bytes(&json!({"windows":[{"tabs":[
                {"index":1, "entries":[{"url":"https://shared.example"}]},
                {"index":1, "entries":[{"url":"https://firefox.example"}]}
            ]}]})),
        )
        .unwrap();
        assert_eq!(
            read(root.path(), Browser::Zen)
                .unwrap()
                .sites
                .iter()
                .map(|tab| tab.url.as_str())
                .collect::<Vec<_>>(),
            [
                "https://sidebar.example/",
                "https://shared.example/",
                "https://firefox.example/"
            ]
        );
    }

    #[test]
    fn open_tabs_file_bounds_reject_oversized_and_damaged_inputs() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("sessionstore.jsonlz4");
        fs::write(&file, b"wrong bytes").unwrap();
        assert!(matches!(
            read(root.path(), Browser::Firefox),
            Err(ImportError::Unreadable)
        ));
        fs::File::create(&file)
            .unwrap()
            .set_len(MAX_ENCODED as u64 + 1)
            .unwrap();
        assert!(matches!(
            read(root.path(), Browser::Firefox),
            Err(ImportError::Unreadable)
        ));
        let mut excess = b"mozLz40\0".to_vec();
        excess.extend((mozlz4::MAX_DECODED as u32 + 1).to_le_bytes());
        fs::write(&file, excess).unwrap();
        assert!(matches!(
            read(root.path(), Browser::Firefox),
            Err(ImportError::Unreadable)
        ));
    }
}
