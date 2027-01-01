//! Resolve one local drive file without ever traversing a junction or opening a UNC share.
use std::{
    fs::{File, OpenOptions},
    io::Read,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            GetDriveTypeW, GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW,
            QueryDosDeviceW, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
            GETFINALPATHNAMEBYHANDLE_FLAGS,
        },
    },
};
use zephium_core::local_file::{candidate, Neighbour, Refusal};

// WebView2 drains custom document streams in full. Read once on a worker, not
// inside WebResourceRequested. Bound the allocation even for sparse files.
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_NEIGHBOUR_BYTES: u64 = 16 * 1024 * 1024;

pub(super) struct Document {
    pub mime: &'static str,
    pub path: String,
    pub data: Vec<u8>,
}
fn device_ok(kind: u32, device: &str) -> bool {
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK. Exclude SUBST,
    // DOS aliases, MUP and redirected drive letters before opening any component.
    matches!(kind, 2 | 3 | 5 | 6)
        && [r"\Device\HarddiskVolume", r"\Device\CdRom"]
            .iter()
            .any(|prefix| {
                device
                    .strip_prefix(prefix)
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            })
}
fn local_drive(path: &str) -> bool {
    let mut buffer = [0; 1024];
    // SAFETY: candidate has checked the ASCII drive prefix. Both API strings
    // are terminated and the output slice is alive for the duration.
    unsafe {
        let drive = HSTRING::from(&path[..2]);
        if QueryDosDeviceW(&drive, Some(&mut buffer)) == 0 {
            return false;
        }
        let Some(end) = buffer.iter().position(|v| *v == 0) else {
            return false;
        };
        let root = HSTRING::from(&path[..3]);
        device_ok(
            GetDriveTypeW(&root),
            &String::from_utf16_lossy(&buffer[..end]),
        )
    }
}
fn checked(file: &File, dir: bool) -> Result<String, Refusal> {
    let meta = file.metadata().map_err(|_| Refusal::Missing)?;
    // Reading one of these would fetch it from the network.
    let cloud = FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_OFFLINE;
    if !dir && meta.file_attributes() & cloud.0 != 0 {
        return Err(Refusal::Cloud);
    }
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(Refusal::Link);
    }
    if !(if dir { meta.is_dir() } else { meta.is_file() }) {
        return Err(Refusal::Missing);
    }
    final_path(file).ok_or(Refusal::Link)
}
fn final_path(file: &File) -> Option<String> {
    let handle = HANDLE(file.as_raw_handle());
    let mut buffer = vec![0; 32768];
    // SAFETY: file owns the live handle and the slice supplies the exact capacity.
    let len = unsafe {
        if GetFileType(handle) != FILE_TYPE_DISK {
            return None;
        }
        GetFinalPathNameByHandleW(handle, &mut buffer, GETFINALPATHNAMEBYHANDLE_FLAGS(0))
    } as usize;
    let path = String::from_utf16(buffer.get(..len)?).ok()?;
    path.strip_prefix(r"\\?\").map(str::to_owned)
}

fn same_path(left: &str, right: &str) -> bool {
    use windows::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
    let a: Vec<_> = left.encode_utf16().collect();
    let b: Vec<_> = right.encode_utf16().collect();
    // SAFETY: both UTF-16 slices live for the duration of this ordinal comparison.
    unsafe { CompareStringOrdinal(&a, &b, true) == CSTR_EQUAL }
}

pub(super) fn read(input: &str) -> Option<Document> {
    let mime = candidate(input)?;
    let (path, data) = load(&input.replace('/', r"\"), MAX_BYTES, false).ok()?;
    (candidate(&path)? == mime && !data.is_empty()).then_some(Document { mime, path, data })
}

/// Reads one file a page named, by the same walk as the page itself. `left` is
/// what the page may still take in all.
pub(super) fn beside(folder: &str, file: &Neighbour, left: u64) -> Result<Vec<u8>, Refusal> {
    let path = format!(r"{}\{}", folder.trim_end_matches('\\'), file.path);
    load(&path, MAX_NEIGHBOUR_BYTES, true).and_then(|(_, data)| {
        if data.len() as u64 > left {
            return Err(Refusal::Limit);
        }
        Ok(data)
    })
}

/// Opens `path` folder by folder, following nothing, and holds every folder
/// while it reads. `single` refuses a file that has another name elsewhere.
fn load(path: &str, most: u64, single: bool) -> Result<(String, Vec<u8>), Refusal> {
    if !local_drive(path) {
        return Err(Refusal::Link);
    }
    let gone = |_: std::io::Error| Refusal::Missing;
    let mut parents = Vec::new();
    let parts = Path::new(path)
        .parent()
        .ok_or(Refusal::Missing)?
        .ancestors()
        .collect::<Vec<_>>();
    if parts.len() > 128 {
        return Err(Refusal::Missing);
    }
    for part in parts.into_iter().rev() {
        let folder = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0)
            .open(part)
            .map_err(gone)?;
        if !same_path(
            &checked(&folder, true)?,
            part.to_str().ok_or(Refusal::Missing)?,
        ) {
            return Err(Refusal::Link);
        }
        parents.push(folder);
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .map_err(gone)?;
    let actual = checked(&file, false)?;
    if !same_path(&actual, path) || !local_drive(&actual) || (single && !only_name(&file)) {
        return Err(Refusal::Link);
    }
    let size = file.metadata().map_err(gone)?.len();
    if size > most {
        return Err(Refusal::Large);
    }
    let mut data = Vec::new();
    data.try_reserve_exact(size as usize)
        .map_err(|_| Refusal::Large)?;
    file.take(size + 1).read_to_end(&mut data).map_err(gone)?;
    if data.len() as u64 != size {
        return Err(Refusal::Missing);
    }
    Ok((actual, data))
}
fn only_name(file: &File) -> bool {
    let mut facts = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the live handle and the record outlives the call.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut facts) }.is_ok()
        && facts.nNumberOfLinks == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redirected_drives_devices_and_mount_aliases_are_never_followed() {
        for (kind, path) in [
            (4, r"\Device\HarddiskVolume1"),
            (3, r"\Device\Mup\host"),
            (3, r"\??\D:\folder"),
            (3, r"\Device\LanmanRedirector\host"),
            (1, r"\Device\HarddiskVolume1"),
            (3, r"\Device\HarddiskVolume1\folder"),
        ] {
            assert!(!device_ok(kind, path));
        }
    }
    #[test]
    fn one_bounded_read_survives_replacement_and_refuses_directories() {
        let folder = tempfile::tempdir().unwrap();
        let name = folder.path().join("Тест.html");
        let text = name.to_str().unwrap();
        assert!(read(text).is_none());
        std::fs::write(&name, "first").unwrap();
        let doc = read(text).unwrap();
        assert_eq!(
            read(&text.replace("Тест.html", "тЕСТ.HTML")).unwrap().data,
            b"first"
        );
        std::fs::write(&name, "later").unwrap();
        assert_eq!(doc.data, b"first");
        assert_eq!(doc.mime, "text/html");
        std::fs::create_dir(folder.path().join("dir.png")).unwrap();
        assert!(read(folder.path().join("dir.png").to_str().unwrap()).is_none());
        std::fs::write(&name, []).unwrap();
        assert!(read(text).is_none());
        File::create(&name).unwrap().set_len(MAX_BYTES + 1).unwrap();
        assert!(read(text).is_none());
    }

    fn named(path: &str) -> Neighbour {
        let address = path.replace('\\', "/");
        zephium_core::local_file::neighbour(
            "https://x.invalid/p/",
            &format!("https://x.invalid/p/{address}"),
        )
        .unwrap()
    }
    #[test]
    fn a_file_beside_the_page_is_read_by_the_same_walk() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_str().unwrap();
        let get = |path: &str| beside(root, &named(path), u64::MAX);
        std::fs::create_dir_all(folder.path().join("Страница_files")).unwrap();
        std::fs::write(folder.path().join(r"Страница_files\a.css"), "a{}").unwrap();
        assert_eq!(get(r"Страница_files\a.css").unwrap(), b"a{}");
        assert_eq!(get(r"страница_FILES\A.css").unwrap(), b"a{}");
        assert_eq!(get("none.css"), Err(Refusal::Missing));
        assert_eq!(get(r"none\a.css"), Err(Refusal::Missing));
        std::fs::write(folder.path().join("empty.js"), "").unwrap();
        assert_eq!(get("empty.js").unwrap(), b"");
        std::fs::create_dir(folder.path().join("folder.png")).unwrap();
        assert!(get("folder.png").is_err());
        File::create(folder.path().join("big.png"))
            .unwrap()
            .set_len(MAX_NEIGHBOUR_BYTES + 1)
            .unwrap();
        assert_eq!(get("big.png"), Err(Refusal::Large));
        assert_eq!(
            beside(root, &named(r"Страница_files\a.css"), 2),
            Err(Refusal::Limit)
        );
    }
    #[test]
    fn a_file_that_also_lives_elsewhere_is_not_given() {
        let folder = tempfile::tempdir().unwrap();
        let (site, other) = (folder.path().join("site"), folder.path().join("other"));
        std::fs::create_dir(&site).unwrap();
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("secret.png"), "x").unwrap();
        // A junction needs no rights, unlike a symbolic link.
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(site.join("inside"))
            .arg(&other)
            .output()
            .unwrap();
        assert!(made.status.success());
        let root = site.to_str().unwrap();
        assert!(beside(other.to_str().unwrap(), &named("secret.png"), 9).is_ok());
        assert_eq!(
            beside(root, &named(r"inside\secret.png"), 9),
            Err(Refusal::Link)
        );
        std::fs::hard_link(other.join("secret.png"), site.join("copy.png")).unwrap();
        assert_eq!(beside(root, &named("copy.png"), 9), Err(Refusal::Link));
        std::fs::remove_dir(site.join("inside")).unwrap();
    }
}
