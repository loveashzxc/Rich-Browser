//! What the window asks Windows: the installed browser, its processes, the
//! disk, and a private folder to unpack into.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::Cryptography::{
    BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptGenRandom, BCryptHashData,
    BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{CreateDirectoryW, GetDiskFreeSpaceExW, FILE_SHARE_READ};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::plan::{check_folder_name, same_path, FolderRefusal};
use crate::product::{PRODUCT, PROGRAM, PUBLISHER};
use crate::text::Language;

/// Every private folder starts with this, and only such folders are deleted.
const PRIVATE_PREFIX: &str = "RichBrowser-Setup-";
/// Versions 1.1.3 and 1.1.4 kept the remembered folder under this name. The
/// NSIS installer (desktop/windows/installer-hooks.nsh) removes that key.
const OLD_PUBLISHER: &str = "Rich";
/// The identity of the Evergreen WebView2 runtime in Edge's updater.
const WEBVIEW2: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

pub(crate) fn failed(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(error.code().0 & 0xffff)
}

pub struct Sha256(BCRYPT_HASH_HANDLE);

impl Sha256 {
    pub fn new() -> io::Result<Self> {
        let mut handle = BCRYPT_HASH_HANDLE::default();
        // SAFETY: the pseudo-handle names the algorithm; CNG owns the object.
        unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut handle, None, None, 0) }
            .ok()
            .map_err(failed)?;
        Ok(Self(handle))
    }

    pub fn update(&mut self, bytes: &[u8]) -> io::Result<()> {
        // SAFETY: the hash is live and the slice outlives the call.
        unsafe { BCryptHashData(self.0, bytes, 0) }
            .ok()
            .map_err(failed)
    }

    pub fn finish(self) -> io::Result<[u8; 32]> {
        let mut digest = [0_u8; 32];
        // SAFETY: SHA-256 fills exactly these 32 bytes.
        unsafe { BCryptFinishHash(self.0, &mut digest, 0) }
            .ok()
            .map_err(failed)?;
        Ok(digest)
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: the handle was created by `new` and is destroyed once.
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

pub fn language() -> Language {
    // SAFETY: no arguments and no failure.
    Language::for_windows(unsafe { GetUserDefaultUILanguage() })
}

fn read_text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let mut buffer = [0_u16; 1024];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: the buffer is writable for `bytes`; the API ends it with a zero.
    unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    }
    .ok()
    .ok()?;
    let end = buffer.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end])).filter(|text| !text.is_empty())
}

/// Windows' own setting for apps.
pub fn dark_theme() -> bool {
    let mut light = 1_u32;
    let mut bytes = 4;
    // SAFETY: a DWORD value is written into a DWORD.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut bytes),
        )
    };
    read.is_ok() && light == 0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub version: String,
    pub folder: PathBuf,
}

/// The browser this user has installed, as the NSIS installer recorded it.
pub fn installed() -> Option<Installed> {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{PRODUCT}");
    let folder = read_text(HKEY_CURRENT_USER, &key, "InstallLocation")?;
    Some(Installed {
        version: read_text(HKEY_CURRENT_USER, &key, "DisplayVersion").unwrap_or_default(),
        folder: folder.trim_matches('"').into(),
    })
}

// Tauri's NSIS template writes DisplayVersion before the shortcut and
// post-install steps. Never create an uninstall key during recovery.
pub(crate) fn restore_version(old: &Installed) -> io::Result<()> {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegSetValueExW, KEY_SET_VALUE, REG_SZ,
    };
    if !rollback_version_needed(old, installed().as_ref(), crate::product::VERSION)? {
        return Ok(());
    }
    let path = HSTRING::from(format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{PRODUCT}"
    ));
    let mut key = HKEY::default();
    let data: Vec<u8> = old
        .version
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    // SAFETY: only the current user's existing product key is opened, the
    // UTF-16 string is terminated and the owned handle is closed exactly once.
    unsafe {
        RegOpenKeyExW(HKEY_CURRENT_USER, &path, Some(0), KEY_SET_VALUE, &mut key).ok()?;
        let result = RegSetValueExW(key, w!("DisplayVersion"), Some(0), REG_SZ, Some(&data));
        let _ = RegCloseKey(key);
        result.ok()?;
    }
    Ok(())
}

fn rollback_version_needed(
    old: &Installed,
    current: Option<&Installed>,
    attempted: &str,
) -> io::Result<bool> {
    let Some(now) = current else {
        return Err(io::Error::other("installation no longer present"));
    };
    if !crate::plan::same_path(&old.folder, &now.folder) || old.version.is_empty() {
        return Err(io::Error::other("installation changed"));
    }
    if now.version == old.version {
        return Ok(false);
    }
    if now.version != attempted {
        return Err(io::Error::other("another version installed"));
    }
    Ok(true)
}

#[test]
fn rollback_only_updates_our_attempted_version_at_the_original_location() {
    let old = Installed {
        folder: PathBuf::from(r"D:\Example"),
        version: "1.6.0".into(),
    };
    let mut next = Installed {
        version: "1.7.0".into(),
        ..old.clone()
    };
    assert!(rollback_version_needed(&old, Some(&next), "1.7.0").unwrap());
    assert!(!rollback_version_needed(&old, Some(&old), "1.7.0").unwrap());
    assert!(rollback_version_needed(&old, None, "1.7.0").is_err());
    assert!(rollback_version_needed(&old, Some(&next), "1.8.0").is_err());
    next.folder = PathBuf::from(r"D:\Other");
    assert!(rollback_version_needed(&old, Some(&next), "1.7.0").is_err());
}

/// Where a fresh install goes: the folder used before, or the user's own.
pub fn usual_folder() -> PathBuf {
    [PUBLISHER, OLD_PUBLISHER]
        .iter()
        .find_map(|publisher| {
            read_text(
                HKEY_CURRENT_USER,
                &format!(r"Software\{publisher}\{PRODUCT}"),
                "",
            )
        })
        .map(PathBuf::from)
        .filter(|folder| folder_refusal(folder).is_none())
        .unwrap_or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(PRODUCT)
        })
}

/// The same places the NSIS installer looks in.
pub fn webview2_installed() -> bool {
    [
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients",
        ),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\EdgeUpdate\Clients"),
    ]
    .iter()
    .any(|(root, key)| read_text(*root, &format!(r"{key}\{WEBVIEW2}"), "pv").is_some())
}

fn system_path(read: impl Fn(Option<&mut [u16]>) -> u32) -> Option<PathBuf> {
    let mut buffer = [0_u16; 260];
    let length = read(Some(&mut buffer)) as usize;
    (length > 0 && length < buffer.len())
        .then(|| std::ffi::OsString::from_wide(&buffer[..length]).into())
}

pub fn system_folder() -> Option<PathBuf> {
    // SAFETY: the slice carries its own length.
    system_path(|buffer| unsafe { GetSystemDirectoryW(buffer) })
}

/// Follows links in the part of the path that already exists, so a link
/// cannot lead into a folder its own name hides.
fn real_path(folder: &Path) -> PathBuf {
    for existing in folder.ancestors() {
        if let Ok(real) = existing.canonicalize() {
            return match folder.strip_prefix(existing) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    folder.to_owned()
}

/// Why the browser cannot live in a folder, judging by its path.
pub fn folder_refusal(folder: &Path) -> Option<FolderRefusal> {
    // SAFETY: the slice carries its own length.
    let windows = system_path(|buffer| unsafe { GetWindowsDirectoryW(buffer) });
    let system = windows.iter().map(PathBuf::as_path).collect::<Vec<_>>();
    check_folder_name(folder, &system)
        .and_then(|()| check_folder_name(&real_path(folder), &system))
        .err()
}

/// Proves a folder can be written to and leaves nothing of the proof behind.
pub fn writable(folder: &Path) -> bool {
    let created = folder
        .ancestors()
        .take_while(|part| !part.exists())
        .map(Path::to_owned)
        .collect::<Vec<_>>();
    let works = std::fs::create_dir_all(folder).is_ok() && {
        let probe = folder.join(format!(".rich-setup-{}", std::process::id()));
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
            .is_ok();
        written && std::fs::remove_file(&probe).is_ok()
    };
    // Only folders made here, and only while they are empty.
    for folder in created {
        let _ = std::fs::remove_dir(folder);
    }
    works
}

/// Free bytes for this user where `folder` is or will be.
/// Whether nothing else has the file open. It is opened as a replacement needs
/// it and closed again, unchanged.
pub fn unused(file: &Path) -> io::Result<()> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(file)
        .map(drop)
}

pub fn free_space(folder: &Path) -> Option<u64> {
    let existing = folder.ancestors().find(|part| part.is_dir())?;
    let mut free = 0;
    // SAFETY: one output number is written.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(existing), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Bytes in a folder, with files another program is still writing.
pub fn folder_size(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| std::fs::metadata(entry.path()).ok())
        .filter(std::fs::Metadata::is_file)
        .map(|file| file.len())
        .sum()
}

/// Whether the browser in `folder` runs. Only a program with exactly this path
/// counts, so another browser is never mistaken for it.
pub fn browser_open(folder: &Path) -> bool {
    let program = folder.join(PROGRAM);
    // SAFETY: the snapshot is closed once, and the entry states its own size
    // as the API requires.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut open = false;
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more && !open {
            let end = entry
                .szExeFile
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end]).eq_ignore_ascii_case(PROGRAM) {
                open = image_path(entry.th32ProcessID).is_some_and(|path| {
                    same_path(&path, &program) || same_path(&real_path(&path), &real_path(&program))
                });
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        open
    }
}

pub(crate) fn image_path(process: u32) -> Option<PathBuf> {
    let mut buffer = vec![0_u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: the handle is closed once and the buffer is as long as stated.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let read = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        read.ok()?;
    }
    Some(std::ffi::OsString::from_wide(&buffer[..length as usize]).into())
}

/// A new folder with a random name that only this user and Windows can open.
pub struct PrivateFolder {
    path: PathBuf,
    keep: bool,
}

impl PrivateFolder {
    pub fn create() -> io::Result<Self> {
        Self::inside(&std::env::temp_dir())
    }

    pub fn inside(parent: &Path) -> io::Result<Self> {
        let mut random = [0_u8; 16];
        // SAFETY: the system generator fills the slice.
        unsafe { BCryptGenRandom(None, &mut random, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
            .ok()
            .map_err(failed)?;
        let name: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let path = parent.join(format!("{PRIVATE_PREFIX}{name}"));
        let rules = format!(
            "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{})",
            current_user().map_err(failed)?
        );
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the descriptor is allocated here, used for one creation that
        // fails if the name exists, and freed once.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(rules),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .map_err(failed)?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let created = CreateDirectoryW(&HSTRING::from(path.as_path()), Some(&attributes));
            LocalFree(Some(HLOCAL(descriptor.0)));
            created.map_err(failed)?;
        }
        Ok(Self { path, keep: false })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Leaves the folder to the program started from it.
    pub fn hand_over(mut self) {
        self.keep = true;
    }

    pub fn new_file(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(self.path.join(name))
    }

    /// Opens a file so that others may read it, and so run it, but nobody can
    /// change or replace it meanwhile.
    pub fn hold(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(self.path.join(name))
    }
}

impl Drop for PrivateFolder {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// The private folder this program itself runs from, if it does.
pub fn own_private_folder() -> Option<PathBuf> {
    let folder = std::env::current_exe().ok()?.parent()?.to_owned();
    let ours = folder
        .file_name()?
        .to_string_lossy()
        .starts_with(PRIVATE_PREFIX);
    (ours && same_path(folder.parent()?, &std::env::temp_dir())).then_some(folder)
}

fn current_user() -> windows::core::Result<String> {
    // SAFETY: the token is closed once; the buffer is sized by the API itself
    // and aligned for the structure read from it; the string is freed once.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut length = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut length);
        let mut buffer = vec![0_u64; (length as usize).div_ceil(8).max(8)];
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            (buffer.len() * 8) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn sha256_is_the_standard_one() {
        let mut hash = Sha256::new().unwrap();
        hash.update(b"a").unwrap();
        hash.update(b"bc").unwrap();
        let digest = hash.finish().unwrap();
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_private_folder_is_new_and_gone_afterwards() {
        let first = PrivateFolder::create().unwrap();
        let second = PrivateFolder::create().unwrap();
        assert_ne!(first.path(), second.path());
        let name = "installer.exe";
        first.new_file(name).unwrap().write_all(b"checked").unwrap();
        assert!(first.new_file(name).is_err());
        let held = first.hold(name).unwrap();
        assert!(std::fs::write(first.path().join(name), b"other").is_err());
        assert!(std::fs::remove_file(first.path().join(name)).is_err());
        drop(held);
        let path = first.path().to_owned();
        drop(first);
        assert!(!path.exists());
    }

    #[test]
    fn checking_a_folder_leaves_nothing_behind() {
        let root = PrivateFolder::create().unwrap();
        let folder = root.path().join("a").join("b");
        assert!(writable(&folder));
        assert!(!root.path().join("a").exists());
        assert!(free_space(&folder).is_some_and(|free| free > 0));
        assert!(!browser_open(&folder));
    }

    #[test]
    fn the_windows_folders_are_refused() {
        assert_eq!(
            folder_refusal(&system_folder().unwrap()),
            Some(FolderRefusal::System)
        );
        assert_eq!(folder_refusal(&std::env::temp_dir().join("new")), None);
    }
}
