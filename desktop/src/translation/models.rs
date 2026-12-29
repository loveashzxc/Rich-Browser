//! The browser owns the entire catalogue. The UI can select language codes
//! only. Never accept an address, filename, length or digest from a caller.
use super::Job;
use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, LazyLock},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Asset {
    kind: String,
    name: String,
    size: usize,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Pair {
    pub source: String,
    pub target: String,
    version: String,
    files: Vec<Asset>,
}
pub(super) static CATALOG: LazyLock<Vec<Pair>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("models.json")).expect("built-in translation catalogue")
});
pub(super) type Route = Vec<&'static Pair>;
pub(super) type Files = HashMap<String, Vec<u8>>;

pub(super) fn route(from: &str, to: &str) -> Option<Route> {
    let pair = |s: &str, t: &str| CATALOG.iter().find(|p| p.source == s && p.target == t);
    if from == to {
        return None;
    }
    if from == "en" || to == "en" {
        return Some(vec![pair(from, to)?]);
    }
    Some(vec![pair(from, "en")?, pair("en", to)?])
}

impl Asset {
    fn valid(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size
            && digest(&SHA256, bytes)
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
                == self.sha256
    }
    fn read(&self, dir: &Path) -> Option<Vec<u8>> {
        let path = dir.join(&self.name);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() != self.size as u64 {
            return None;
        }
        let mut bytes = Vec::with_capacity(self.size);
        fs::File::open(path)
            .ok()?
            .take(self.size as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        self.valid(&bytes).then_some(bytes)
    }
    async fn install(&self, dir: &Path, job: &Job) -> Option<()> {
        let mut response = crate::updates::transport::language_asset(&self.name)
            .await
            .ok()?;
        if response
            .content_length()
            .is_some_and(|n| n != self.size as u64)
        {
            return None;
        }
        let mut bytes = Vec::with_capacity(self.size);
        while let Some(chunk) = response.chunk().await.ok()? {
            if chunk.len() > self.size - bytes.len() || !job.active() {
                return None;
            }
            bytes.extend_from_slice(&chunk);
            job.received.fetch_add(chunk.len(), Ordering::Relaxed);
        }
        if !self.valid(&bytes) || !job.active() {
            return None;
        }
        let mut file = tempfile::NamedTempFile::new_in(dir).ok()?;
        file.write_all(&bytes).ok()?;
        file.as_file().sync_all().ok()?;
        if !job.active() {
            return None;
        }
        file.persist(dir.join(&self.name)).ok()?;
        Some(())
    }
}

fn directory(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}
pub(super) async fn missing(dir: PathBuf, route: Route) -> Option<Vec<&'static Asset>> {
    tauri::async_runtime::spawn_blocking(move || {
        if dir.exists() && !directory(&dir) {
            return None;
        }
        Some(
            route
                .into_iter()
                .flat_map(|p| &p.files)
                .filter(|a| a.read(&dir).is_none())
                .collect(),
        )
    })
    .await
    .ok()?
}
pub(super) fn total(assets: &[&Asset]) -> usize {
    assets.iter().map(|a| a.size).sum()
}
pub(super) async fn install(dir: &Path, files: Vec<&Asset>, job: &Job) -> Option<()> {
    fs::create_dir_all(dir).ok()?;
    if !directory(dir) {
        return None;
    }
    for asset in files {
        if !job.active() {
            return None;
        }
        tokio::select! {
            _ = job.cancelled.notified() => return None,
            result = asset.install(dir,job) => result?,
        }
    }
    Some(())
}
pub(super) async fn load(dir: PathBuf, route: Route) -> Option<Files> {
    tauri::async_runtime::spawn_blocking(move || {
        if !directory(&dir) {
            return None;
        }
        route
            .into_iter()
            .flat_map(|p| &p.files)
            .map(|a| Some((format!("/models/{}", a.name), a.read(&dir)?)))
            .collect()
    })
    .await
    .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_pinned_direct_or_english_pivot_routes() {
        assert_eq!(CATALOG.len(), 71);
        assert_eq!(CATALOG.iter().filter(|p| p.target == "en").count(), 59);
        let files = CATALOG.iter().flat_map(|p| &p.files).collect::<Vec<_>>();
        assert_eq!(files.len(), 218);
        assert_eq!(total(&files), 2_339_731_092);
        for f in files {
            assert_eq!(f.sha256.len(), 64);
            assert!(
                f.name.ends_with(".bin")
                    && !f.name.contains("..")
                    && f.name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
            );
        }
        assert_eq!(route("en", "ru").unwrap().len(), 1);
        assert_eq!(route("de", "ru").unwrap().len(), 2);
        for (s, t) in [
            ("ru", "ru"),
            ("en", "../de"),
            ("https://example.org", "ru"),
            ("de", "pl"),
        ] {
            assert!(route(s, t).is_none());
        }
    }
    #[test]
    fn rejects_missing_truncated_and_same_length_corruption_before_worker() {
        let folder = tempfile::tempdir().unwrap();
        let asset = Asset {
            kind: "model".into(),
            name: "test.bin".into(),
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        assert!(asset.read(folder.path()).is_none());
        for body in ["ab", "abd", "abcd", "abc"] {
            fs::write(folder.path().join(&asset.name), body).unwrap();
            assert_eq!(asset.read(folder.path()).is_some(), body == "abc");
        }
    }
}
