//! What a Rich account keeps in the app's folder: one key header and the
//! copies. A copy carries its ids and time as properties, and the name of its
//! computer sealed like the copy itself.

use std::collections::BTreeMap;

use base64::Engine;
use zephium_backup::{schedule, BackupId, MAX_CONTENT_BYTES};

use crate::{DriveError, Entry, Session};

const VAULT: &str = "rich-vault-1";
const COPY: &str = "rich-backup-1";
const MAX_VAULT: usize = 4 * 1024;
/// A sealed copy is its content and a little around it.
const MAX_COPY: usize = MAX_CONTENT_BYTES + 64 * 1024;

/// One copy on the Drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyEntry {
    /// Drive's id of the file.
    pub file: String,
    /// Which computer and which backup, as sealed inside it.
    pub id: BackupId,
    /// Unix seconds.
    pub taken: u64,
    /// Bytes.
    pub size: u64,
    /// The computer's name, sealed with the account's key.
    pub computer: Vec<u8>,
}

fn hex(id: [u8; 16]) -> String {
    format!("{:032x}", u128::from_be_bytes(id))
}

fn unhex(text: &str) -> Option<[u8; 16]> {
    (text.len() == 32)
        .then(|| u128::from_str_radix(text, 16).ok())?
        .map(u128::to_be_bytes)
}

fn copy(entry: &Entry) -> Option<CopyEntry> {
    let property = |key: &str| entry.app_properties.get(key).map(String::as_str);
    Some(CopyEntry {
        file: entry.id.clone(),
        id: BackupId {
            computer: unhex(property("computer")?)?,
            backup: unhex(property("backup")?)?,
        },
        taken: property("taken")?.parse().ok()?,
        size: entry.size,
        computer: base64::engine::general_purpose::STANDARD
            .decode(&entry.description)
            .unwrap_or_default(),
    })
}

/// The account's folder.
pub struct Cloud<'a> {
    session: &'a Session,
}

impl<'a> Cloud<'a> {
    /// The folder of a signed-in person.
    pub fn new(session: &'a Session) -> Self {
        Self { session }
    }

    /// The newest key header, `None` for a person who has none yet.
    pub async fn vault(&self) -> Result<Option<Vec<u8>>, DriveError> {
        let files = self.session.list().await?;
        let newest = files
            .iter()
            .filter(|file| file.name == VAULT)
            .max_by(|a, b| a.created_time.cmp(&b.created_time));
        match newest {
            Some(file) => self.session.download(&file.id, MAX_VAULT).await.map(Some),
            None => Ok(None),
        }
    }

    /// Stores a key header in place of any before it. The old one is removed
    /// only once the new one is verified there.
    pub async fn put_vault(&self, header: &[u8]) -> Result<(), DriveError> {
        let new = self
            .session
            .upload(VAULT, &BTreeMap::new(), "", header)
            .await?;
        for file in self.session.list().await? {
            if file.name == VAULT && file.id != new.id {
                self.session.delete(&file.id).await?;
            }
        }
        Ok(())
    }

    /// The copies, newest first.
    pub async fn copies(&self) -> Result<Vec<CopyEntry>, DriveError> {
        let mut copies: Vec<CopyEntry> = self
            .session
            .list()
            .await?
            .iter()
            .filter(|file| file.name == COPY)
            .filter_map(copy)
            .collect();
        copies.sort_by_key(|copy| std::cmp::Reverse(copy.taken));
        Ok(copies)
    }

    /// Sends a sealed copy. It exists for the person only when this returns.
    pub async fn put_copy(
        &self,
        id: BackupId,
        taken: u64,
        sealed: &[u8],
        computer: &[u8],
    ) -> Result<CopyEntry, DriveError> {
        let properties = [
            ("computer", hex(id.computer)),
            ("backup", hex(id.backup)),
            ("taken", taken.to_string()),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
        let name = base64::engine::general_purpose::STANDARD.encode(computer);
        let entry = self
            .session
            .upload(COPY, &properties, &name, sealed)
            .await?;
        Ok(CopyEntry {
            file: entry.id,
            id,
            taken,
            size: entry.size,
            computer: computer.to_vec(),
        })
    }

    /// The bytes of a copy.
    pub async fn copy(&self, copy: &CopyEntry) -> Result<Vec<u8>, DriveError> {
        self.session.download(&copy.file, MAX_COPY).await
    }

    /// Removes the copies that have run out their time. Call after a copy got
    /// through, so there is always a good one left.
    pub async fn prune(&self, now: u64) -> Result<u32, DriveError> {
        let aged: Vec<_> = self
            .copies()
            .await?
            .into_iter()
            .map(|copy| (copy.file, copy.taken))
            .collect();
        let mut removed = 0;
        for file in schedule::expired(&aged, now) {
            self.session.delete(&file).await?;
            removed += 1;
        }
        Ok(removed)
    }

    /// Removes everything the account keeps: the copies and the key header.
    pub async fn delete_all(&self) -> Result<(), DriveError> {
        for file in self.session.list().await? {
            self.session.delete(&file.id).await?;
        }
        Ok(())
    }
}
