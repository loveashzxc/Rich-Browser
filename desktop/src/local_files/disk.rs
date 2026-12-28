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
            GetDriveTypeW, GetFileType, GetFinalPathNameByHandleW, QueryDosDeviceW,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
            GETFINALPATHNAMEBYHANDLE_FLAGS,
        },
    },
};
use zephium_core::local_file::candidate;

// WebView2 drains custom document streams in full. Read once on a worker, not
// inside WebResourceRequested. Bound the allocation even for sparse files.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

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
fn checked(file: &File, dir: bool) -> Option<String> {
    let meta = file.metadata().ok()?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        || !(if dir { meta.is_dir() } else { meta.is_file() })
    {
        return None;
    }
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
    let path = input.replace('/', r"\");
    if !local_drive(&path) {
        return None;
    }
    let mut parents = Vec::new();
    let parts = Path::new(&path).parent()?.ancestors().collect::<Vec<_>>();
    if parts.len() > 128 {
        return None;
    }
    for part in parts.into_iter().rev() {
        let folder = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0)
            .open(part)
            .ok()?;
        if !same_path(&checked(&folder, true)?, part.to_str()?) {
            return None;
        }
        parents.push(folder);
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(&path)
        .ok()?;
    let actual = checked(&file, false)?;
    if !same_path(&actual, &path) || candidate(&actual)? != mime || !local_drive(&actual) {
        return None;
    }
    let size = file.metadata().ok()?.len();
    if !(1..=MAX_BYTES).contains(&size) {
        return None;
    }
    let mut data = Vec::new();
    data.try_reserve_exact(size as usize).ok()?;
    file.take(size + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 != size {
        return None;
    }
    Some(Document {
        mime,
        path: actual,
        data,
    })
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
}
