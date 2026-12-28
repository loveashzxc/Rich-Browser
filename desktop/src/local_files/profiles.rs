//! Each document has a dedicated browser process and a private, disposable profile.
use super::ordinary_directory;
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};
use windows::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
};

pub(super) fn create(base: &Path) -> Option<tempfile::TempDir> {
    let parent = base.join("document-views");
    fs::create_dir_all(&parent).ok()?;
    if !ordinary_directory(&parent) {
        return None;
    }
    let folder = tempfile::Builder::new()
        .prefix("view-")
        .rand_bytes(24)
        .tempdir_in(parent)
        .ok()?;
    fs::write(folder.path().join(".rich-view"), b"1").ok()?;
    Some(folder)
}

pub(super) fn release(folder: tempfile::TempDir, pid: u32, close: impl FnOnce()) {
    // Bind the live WebView process before Close; PIDs can be reused afterwards.
    // SAFETY: the worker owns this process handle and only waits for its exit.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
        .ok()
        .map(|h| h.0 as usize);
    close();
    let path = folder.keep();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(raw) = handle {
            let process = windows::Win32::Foundation::HANDLE(raw as _);
            // SAFETY: sole owner of the handle obtained above.
            let exited = unsafe {
                let result = WaitForSingleObject(process, 30_000);
                let _ = CloseHandle(process);
                result == WAIT_OBJECT_0
            };
            if !exited {
                return;
            }
        } else if pid != 0 {
            return;
        }
        for _ in 0..8 {
            if !ordinary_directory(&path) || fs::remove_dir_all(&path).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

fn owned(dir: &Path) -> bool {
    let Some(suffix) = dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("view-"))
    else {
        return false;
    };
    if !suffix.bytes().all(|c| c.is_ascii_alphanumeric()) || !ordinary_directory(dir) {
        return false;
    }
    if suffix.len() == 24 {
        let marker = dir.join(".rich-view");
        return fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == 1)
            && fs::read(marker).is_ok_and(|v| v == b"1");
    }
    // Older tempfile profiles had exactly six random characters and only EBWebView.
    suffix.len() == 6
        && ordinary_directory(&dir.join("EBWebView"))
        && fs::read_dir(dir)
            .is_ok_and(|mut list| list.all(|e| e.is_ok_and(|p| p.file_name() == "EBWebView")))
}
pub(crate) fn cleanup(base: &Path, started: SystemTime) {
    let parent = base.join("document-views");
    if !ordinary_directory(&parent) {
        return;
    }
    let Ok(list) = fs::read_dir(parent) else {
        return;
    };
    for entry in list.flatten() {
        if entry
            .metadata()
            .and_then(|m| m.created())
            .is_ok_and(|t| t < started)
            && owned(&entry.path())
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_previous_view_profiles_are_cleaned() {
        let base = tempfile::tempdir().unwrap();
        let ours = create(base.path()).unwrap().keep();
        let parent = ours.parent().unwrap();
        let foreign = parent.join("view-foreign");
        fs::create_dir(&foreign).unwrap();
        let old = parent.join("view-aBc123");
        fs::create_dir_all(old.join("EBWebView")).unwrap();
        cleanup(base.path(), SystemTime::UNIX_EPOCH);
        assert!(ours.exists());
        cleanup(base.path(), SystemTime::now() + Duration::from_secs(2));
        assert!(foreign.exists() && !ours.exists() && !old.exists());
    }
}
