//! What the browser keeps outside its profile: Work data, saved passwords,
//! saved keys and its marks in the registry. Removed only when asked, only for this product's
//! identity, and only once the browser and its files are gone.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteKeyW, RegOpenKeyExW, RegQueryInfoKeyW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};

use crate::plan::Left;
use crate::product::IDENTIFIER;

/// `zephium-private-fs` keeps every build's Work data here, by identifier, and
/// its password vault beside it.
const NATIVE: &str = ".richbrowser-native-v1";
/// `zephium-core` marks running generations here, for every build together.
const MARKS: &str = r"Software\Rich Browser";
/// Each runtime's folder in the profile and its section of the marks.
const RUNTIMES: [(&str, &str); 2] = [
    ("private-runtime", "RawPrivateRuntimeGenerationsV1"),
    ("privileged-runtime", "PrivilegedRuntimeGenerationsV1"),
];
/// Every logical name `zephium-credentials` accepts starts with this. It puts
/// the identity in front, so no other build's keys are ever listed.
const KEYS: &str = "app.zephium.";
const TRIES: u32 = 20;

pub struct OwnData {
    /// Registry keys of generations that lie in this profile. Their names are
    /// random and say nothing about the build, so they are read before the
    /// profile goes.
    marks: Vec<String>,
    profiles: Vec<PathBuf>,
}

impl OwnData {
    pub fn find() -> Self {
        let profiles = ["APPDATA", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(|folder| PathBuf::from(folder).join(IDENTIFIER))
            .collect::<Vec<_>>();
        let marks = profiles
            .iter()
            .flat_map(|profile| marks_of(profile))
            .collect();
        Self { marks, profiles }
    }

    /// Removes everything and says what would not go.
    pub fn remove(self) -> Vec<Left> {
        let mut left = Vec::new();
        if self.profiles.iter().any(|folder| exists(folder)) {
            left.push(Left::Profile);
        }
        match std::env::var_os("USERPROFILE") {
            Some(user) => left.extend(remove_native(&PathBuf::from(user).join(NATIVE), IDENTIFIER)),
            None => left.extend([Left::Work, Left::Passwords]),
        }
        if remove_keys().is_err() {
            left.push(Left::Keys);
        }
        if remove_marks(MARKS, &self.marks).is_err() {
            left.push(Left::Registry);
        }
        left
    }
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// The sections and generations a profile's runtime folders name.
fn marks_of(profile: &Path) -> Vec<String> {
    let mut marks = Vec::new();
    for (folder, section) in RUNTIMES {
        let Ok(entries) = std::fs::read_dir(profile.join(folder)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type().is_ok_and(|kind| kind.is_dir())
                && !name.is_empty()
                && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
            {
                marks.push(format!(r"{section}\{name}"));
            }
        }
    }
    marks
}

/// One identity's Work data and password vault. Each goes on its own, so a
/// folder that stays does not keep the other one.
fn remove_native(shared: &Path, identifier: &str) -> Vec<Left> {
    let mut left = Vec::new();
    if remove_folder(shared, identifier).is_err() {
        left.push(Left::Work);
    }
    if remove_folder(shared, &format!("{identifier}.passwords")).is_err() {
        left.push(Left::Passwords);
    }
    left
}

/// Deletes one folder of an identity and then the shared one if nothing is left
/// in it. A link is removed itself; what it points at is not.
fn remove_folder(shared: &Path, name: &str) -> io::Result<()> {
    let own = shared.join(name);
    if !exists(&own) {
        return Ok(());
    }
    if shared.symlink_metadata()?.is_symlink() {
        // The browser never follows a link here, so this is not its folder.
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut tries = 0;
    loop {
        let removed = if own.symlink_metadata()?.is_symlink() {
            std::fs::remove_dir(&own)
        } else {
            std::fs::remove_dir_all(&own)
        };
        match removed {
            Ok(()) => break,
            Err(_) if !exists(&own) => break,
            Err(error) if tries == TRIES => return Err(error),
            // The last of the browser's processes may still be letting go.
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
        tries += 1;
    }
    // Refuses a folder with anything in it, which is the point.
    let _ = std::fs::remove_dir(shared);
    Ok(())
}

fn remove_keys() -> Result<(), zephium_credentials::VaultError> {
    zephium_credentials::set_windows_identity(IDENTIFIER)?;
    let mut result = Ok(());
    for name in zephium_credentials::list(KEYS)? {
        result = result.and(zephium_credentials::delete(&name));
    }
    result
}

fn remove_marks(parent: &str, marks: &[String]) -> io::Result<()> {
    let mut result = Ok(());
    for mark in marks {
        result = result.and(delete_empty_key(&format!(r"{parent}\{mark}"), true));
    }
    // These are shared with other builds and go only with nothing in them.
    for (_, section) in RUNTIMES {
        result = result.and(delete_empty_key(&format!(r"{parent}\{section}"), false));
    }
    result.and(delete_empty_key(parent, false))
}

/// Deletes a key without subkeys. With `own`, its values go too and subkeys
/// are an error; otherwise a key that holds anything simply stays.
fn delete_empty_key(path: &str, own: bool) -> io::Result<()> {
    let failed = |error: WIN32_ERROR| io::Error::from_raw_os_error(error.0 as i32);
    let path = HSTRING::from(path);
    let mut key = HKEY::default();
    let (mut subkeys, mut values) = (0_u32, 0_u32);
    // SAFETY: the opened key is closed once; every output is a live local.
    unsafe {
        match RegOpenKeyExW(HKEY_CURRENT_USER, &path, None, KEY_READ, &mut key) {
            ERROR_FILE_NOT_FOUND => return Ok(()),
            opened if opened.is_err() => return Err(failed(opened)),
            _ => {}
        }
        let asked = RegQueryInfoKeyW(
            key,
            None,
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        );
        let _ = RegCloseKey(key);
        if asked.is_err() {
            return Err(failed(asked));
        }
        if !own && (subkeys > 0 || values > 0) {
            return Ok(());
        }
        // Windows itself refuses to delete a key that has subkeys.
        match RegDeleteKeyW(HKEY_CURRENT_USER, &path) {
            deleted if deleted.is_ok() || deleted == ERROR_FILE_NOT_FOUND => Ok(()),
            deleted => Err(failed(deleted)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegCreateKeyW, RegDeleteTreeW};

    fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("rich-setup-data-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn work_data_goes_for_one_identity_and_never_through_a_link() {
        let root = scratch("work");
        let shared = root.join(NATIVE);
        let outside = root.join("outside");
        for folder in ["app.test/inner", "app.test.performance"] {
            std::fs::create_dir_all(shared.join(folder)).unwrap();
        }
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("kept"), b"kept").unwrap();
        std::fs::write(shared.join("app.test/inner/work.sqlite"), b"work").unwrap();
        let link = |at: PathBuf| {
            let made = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .args([at.as_os_str(), outside.as_os_str()])
                .output()
                .unwrap();
            assert!(made.status.success());
        };
        link(shared.join("app.test").join("link"));

        remove_folder(&shared, "app.test").unwrap();
        assert!(!shared.join("app.test").exists());
        assert!(shared.join("app.test.performance").is_dir());
        assert!(outside.join("kept").is_file());

        // The folder may be a link itself.
        link(shared.join("app.test"));
        remove_folder(&shared, "app.test").unwrap();
        assert!(!exists(&shared.join("app.test")));
        assert!(outside.join("kept").is_file());

        std::fs::remove_dir(shared.join("app.test.performance")).unwrap();
        std::fs::create_dir(shared.join("app.test")).unwrap();
        remove_folder(&shared, "app.test").unwrap();
        assert!(!shared.exists(), "the shared folder goes once it is empty");
        remove_folder(&shared, "app.test").unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_password_vault_goes_with_the_work_data_of_its_identity_only() {
        let root = scratch("vault");
        let shared = root.join(NATIVE);
        let outside = root.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("kept"), b"kept").unwrap();
        let make = |name: &str| {
            std::fs::create_dir_all(shared.join(name)).unwrap();
            std::fs::write(shared.join(name).join("invented"), b"invented").unwrap();
        };
        let there = |name: &str| exists(&shared.join(name));
        let others = ["app.test.performance", "app.test.performance.passwords"];
        for name in others {
            make(name);
        }

        // A vault without Work data, as most people have it.
        make("app.test.passwords");
        assert!(remove_native(&shared, "app.test").is_empty());
        assert!(!there("app.test.passwords"));

        make("app.test");
        make("app.test.passwords");
        assert!(remove_native(&shared, "app.test").is_empty());
        assert!(!there("app.test") && !there("app.test.passwords"));

        // A vault folder that is a link goes; what it points at stays.
        let made = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(shared.join("app.test.passwords"))
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(remove_native(&shared, "app.test").is_empty());
        assert!(!there("app.test.passwords"));
        assert!(outside.join("kept").is_file());

        // A file held open keeps its folder, is told, and keeps nothing else.
        make("app.test");
        make("app.test.passwords");
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(shared.join("app.test.passwords").join("invented"))
                .unwrap()
        };
        assert_eq!(remove_native(&shared, "app.test"), [Left::Passwords]);
        assert!(!there("app.test"));
        drop(held);

        for name in others {
            assert!(there(name), "{name}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_marks_of_this_profile_leave_the_shared_registry_key() {
        let profile = scratch("marks");
        for folder in [
            "private-runtime/OWN1",
            "privileged-runtime/OWN2",
            "privileged-runtime/not a mark",
        ] {
            std::fs::create_dir_all(profile.join(folder)).unwrap();
        }
        std::fs::write(profile.join("private-runtime/.lock"), b"").unwrap();
        let marks = marks_of(&profile);
        std::fs::remove_dir_all(&profile).unwrap();
        assert_eq!(
            marks,
            [
                r"RawPrivateRuntimeGenerationsV1\OWN1",
                r"PrivilegedRuntimeGenerationsV1\OWN2"
            ]
        );

        let parent = format!(r"Software\Rich Setup Tests {}", std::process::id());
        let make = |path: &str| {
            let mut key = HKEY::default();
            let path = HSTRING::from(format!(r"{parent}\{path}"));
            // SAFETY: a key under this test's own parent, closed once.
            unsafe {
                RegCreateKeyW(HKEY_CURRENT_USER, &path, &mut key)
                    .ok()
                    .unwrap();
                let _ = RegCloseKey(key);
            }
        };
        let there = |path: &str| {
            let mut key = HKEY::default();
            let path = HSTRING::from(format!(r"{parent}{path}"));
            // SAFETY: the key is closed once if it was opened.
            unsafe {
                let opened = RegOpenKeyExW(HKEY_CURRENT_USER, &path, None, KEY_READ, &mut key);
                opened.is_ok() && RegCloseKey(key).is_ok()
            }
        };
        for mark in &marks {
            make(mark);
        }
        make(r"PrivilegedRuntimeGenerationsV1\OTHER");
        remove_marks(&parent, &marks).unwrap();
        assert!(there(r"\PrivilegedRuntimeGenerationsV1\OTHER"));
        assert!(!there(r"\PrivilegedRuntimeGenerationsV1\OWN2"));
        assert!(!there(r"\RawPrivateRuntimeGenerationsV1"));

        remove_marks(&parent, &[r"PrivilegedRuntimeGenerationsV1\OTHER".into()]).unwrap();
        let gone = !there("");
        // SAFETY: this test's own key, if a failure left it behind.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&parent));
        }
        assert!(gone, "the shared key goes once it is empty");
    }
}
