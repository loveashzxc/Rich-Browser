//! What a Rich account keeps in the app's folder: one key header and the
//! copies. A copy carries its ids and time as properties, and the name of its
//! computer sealed like the copy itself.

use std::collections::BTreeMap;

use base64::Engine;
use zephium_backup::{schedule, BackupId, DataKey, MAX_CONTENT_BYTES};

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

/// The key header, and the file that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vault {
    /// Drive's id of the file.
    pub file: String,
    /// The header's bytes.
    pub header: Vec<u8>,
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
    pub async fn vault(&self) -> Result<Option<Vault>, DriveError> {
        let files = self.session.list().await?;
        let newest = files
            .into_iter()
            .filter(|file| file.name == VAULT)
            .max_by(|a, b| a.created_time.cmp(&b.created_time));
        let Some(file) = newest else {
            return Ok(None);
        };
        let header = self.session.download(&file.id, MAX_VAULT).await?;
        Ok(Some(Vault {
            file: file.id,
            header,
        }))
    }

    async fn headers(&self) -> Result<Vec<String>, DriveError> {
        let files = self.session.list().await?;
        Ok(files
            .into_iter()
            .filter(|file| file.name == VAULT)
            .map(|file| file.id)
            .collect())
    }

    async fn upload_vault(&self, header: &[u8]) -> Result<String, DriveError> {
        let entry = self
            .session
            .upload(VAULT, &BTreeMap::new(), "", header)
            .await?;
        Ok(entry.id)
    }

    /// Stores the account's first key header and says which file it is.
    /// `None` when the account already has one, also one that another computer
    /// stored while this one was on its way: replacing it would lock that
    /// computer's copies away.
    pub async fn create_vault_file(&self, header: &[u8]) -> Result<Option<String>, DriveError> {
        if !self.headers().await?.is_empty() {
            return Ok(None);
        }
        let new = self.upload_vault(header).await?;
        if self.headers().await?.iter().any(|file| *file != new) {
            self.session.delete(&new).await?;
            return Ok(None);
        }
        Ok(Some(new))
    }

    /// Stores a header in place of the one in `old`, which is removed only
    /// once the new one is verified there. The new one is in force from then
    /// on, so an old file that will not go is no failure.
    pub async fn replace_vault(&self, old: &str, header: &[u8]) -> Result<String, DriveError> {
        let new = self.upload_vault(header).await?;
        let _ = self.session.delete(old).await;
        Ok(new)
    }

    /// Removes the headers of `key` older than the one in `keep`, so that no
    /// old password or code goes on opening it. Another key's header is left
    /// alone, and so is one another computer stored since.
    pub async fn drop_old_vaults(&self, keep: &str, key: &DataKey) -> Result<(), DriveError> {
        let mut headers = self.session.list().await?;
        headers.retain(|file| file.name == VAULT);
        let Some(kept) = headers.iter().find(|file| file.id == keep) else {
            return Ok(());
        };
        for file in headers
            .iter()
            .filter(|file| file.id != keep && file.created_time <= kept.created_time)
        {
            let header = self.session.download(&file.id, MAX_VAULT).await?;
            if zephium_backup::belongs(&header, key) {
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

    /// Removes this computer's copies that have run out their time; another
    /// computer's are its own to remove. Call after a copy got through, so
    /// there is always a good one left.
    pub async fn prune(&self, computer: [u8; 16], now: u64) -> Result<u32, DriveError> {
        let aged: Vec<_> = self
            .copies()
            .await?
            .into_iter()
            .filter(|copy| copy.id.computer == computer)
            .map(|copy| (copy.file, copy.taken))
            .collect();
        let mut removed = 0;
        for file in schedule::expired(&aged, now) {
            self.session.delete(&file).await?;
            removed += 1;
        }
        Ok(removed)
    }

    /// Removes everything the account keeps: the copies, then the key header,
    /// so that nothing is ever left without the key that opens it.
    pub async fn delete_all(&self) -> Result<(), DriveError> {
        let mut files = self.session.list().await?;
        files.sort_by_key(|file| file.name == VAULT);
        for file in files {
            self.session.delete(&file.id).await?;
        }
        Ok(())
    }
}
