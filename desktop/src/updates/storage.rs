//! A unique, private directory per attempt. Never delete an unrecognized tree.
use super::{manifest::Release, private, transport, Failure};
use ring::digest::{Context, SHA256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

pub(super) struct Download {
    path: PathBuf,
    keep: bool,
}

fn regular(path: &Path, dir: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
            && if dir { m.is_dir() } else { m.is_file() }
    })
}

impl Drop for Download {
    fn drop(&mut self) {
        if !self.keep {
            if let Some(parent) = self.path.parent().filter(|p| regular(p, true)) {
                let _ = fs::remove_file(&self.path);
                let _ = fs::remove_dir(parent);
            }
        }
    }
}

fn capacity(size: u64, free: Option<u64>) -> Result<(), Failure> {
    match free {
        Some(n) if n >= size + 1024 * 1024 => Ok(()),
        Some(_) => Err(Failure::Space),
        None => Err(Failure::Storage),
    }
}

fn create(base: &Path, release: &Release) -> Result<(Download, File), Failure> {
    let disk = |_| Failure::Storage;
    fs::create_dir_all(base).map_err(disk)?;
    let root = base.join("updates");
    if !regular(base, true) {
        return Err(Failure::Storage);
    }
    if let Err(e) = private::create(&root) {
        if e.kind() != std::io::ErrorKind::AlreadyExists || !regular(&root, true) {
            return Err(Failure::Storage);
        }
    }
    capacity(release.size, private::free_space(&root))?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| Failure::Storage)?;
    let nonce = u128::from_le_bytes(random);
    let dir = root.join(format!("{nonce:032x}"));
    private::create(&dir).map_err(disk)?;
    let path = dir.join(&release.file);
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(&path)
        .map_err(disk)?;
    Ok((Download { path, keep: false }, file))
}

impl Download {
    fn verified(&self, release: &Release) -> Result<File, Failure> {
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&self.path)
            .map_err(|_| Failure::Storage)?;
        if !regular(&self.path, false)
            || file.metadata().map_err(|_| Failure::Storage)?.len() != release.size
        {
            return Err(Failure::Integrity);
        }
        let mut digest = Context::new(&SHA256);
        let mut buffer = [0; 64 * 1024];
        loop {
            let count = file.read(&mut buffer).map_err(|_| Failure::Storage)?;
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        use std::fmt::Write as _;
        let mut hex = String::with_capacity(64);
        for b in digest.finish().as_ref() {
            let _ = write!(hex, "{b:02x}");
        }
        if hex != release.sha256 {
            return Err(Failure::Integrity);
        }
        Ok(file)
    }

    pub(super) fn launch(mut self, release: &Release) -> Result<(), Failure> {
        let held = self.verified(release)?;
        let pending = super::handoff::Pending::new()?;
        let mut child = std::process::Command::new(&self.path)
            .arg("--update")
            .arg(std::process::id().to_string())
            .spawn()
            .map_err(|_| Failure::Launch)?;
        drop(held);
        self.keep = true;
        // The installer must open this PID before we exit.
        pending.wait(&mut child)
    }
}

pub(super) async fn download(
    base: PathBuf,
    release: Release,
    progress: impl Fn(u8),
) -> Result<Download, Failure> {
    let (attempt, file) = create(&base, &release)?;
    let mut file = std::io::BufWriter::with_capacity(256 * 1024, file);
    let mut response = transport::binary(&release)
        .await
        .map_err(|_| Failure::Network)?;
    if response
        .content_length()
        .is_some_and(|len| len != release.size)
    {
        return Err(Failure::Integrity);
    }
    let mut received = 0u64;
    let mut last = 0;
    while let Some(bytes) = response.chunk().await.map_err(|_| Failure::Network)? {
        received += bytes.len() as u64;
        if received > release.size {
            return Err(Failure::Integrity);
        }
        file.write_all(&bytes).map_err(|_| Failure::Storage)?;
        let percent = (received * 100 / release.size) as u8;
        if last != percent {
            progress(percent);
            last = percent;
        }
    }
    file.flush().map_err(|_| Failure::Storage)?;
    drop(file);
    if received != release.size {
        return Err(Failure::Integrity);
    }
    attempt.verified(&release)?;
    Ok(attempt)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Release {
        serde_json::from_value(
            serde_json::json!({"product":"app.richbrowser","channel":"stable",
            "version":"1.7.0","size":3,"file":"RichBrowser-Setup-1.7.0-unsigned.exe",
            "sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "published":1,"notes":{"ru":["тест"],"en":["test"]}}),
        )
        .unwrap()
    }
    #[test]
    fn size_digest_and_locked_second_read_reject_replacement() {
        let folder = tempfile::tempdir().unwrap();
        let release = fixture();
        let (attempt, mut file) = create(folder.path(), &release).unwrap();
        file.write_all(b"abc").unwrap();
        drop(file);
        let held = attempt.verified(&release).unwrap();
        assert!(fs::write(&attempt.path, b"bad").is_err());
        assert!(fs::remove_file(&attempt.path).is_err());
        drop(held);
        for bad in ["bad", "a", "abcd"] {
            fs::write(&attempt.path, bad).unwrap();
            assert!(matches!(
                attempt.verified(&release),
                Err(Failure::Integrity)
            ));
        }
    }
    #[test]
    fn interrupted_attempts_leave_no_partial_file_and_refuse_inaccessible_storage() {
        let folder = tempfile::tempdir().unwrap();
        let (attempt, mut file) = create(folder.path(), &fixture()).unwrap();
        file.write_all(b"a").unwrap();
        drop(file);
        let path = attempt.path.clone();
        drop(attempt);
        assert!(!path.exists());
        let denied = tempfile::NamedTempFile::new().unwrap();
        assert!(matches!(
            create(denied.path(), &fixture()),
            Err(Failure::Storage)
        ));
        assert_eq!(capacity(100, Some(90)), Err(Failure::Space));
        assert_eq!(capacity(100, None), Err(Failure::Storage));
    }
}
