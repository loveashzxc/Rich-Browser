//! The backup file: a clear header of random ids, the content in chunks.

use ring::aead;
use zeroize::Zeroizing;

use crate::crypt::{self, array, Fill};
use crate::crypt::{CHECKSUM_BYTES, ID_BYTES, MAGIC_BYTES, SALT_BYTES, TAG_BYTES};
use crate::{BackupError, DataKey};

/// The most one backup holds.
pub const MAX_CONTENT_BYTES: usize = 64 * 1024 * 1024;

const MAGIC: &[u8; MAGIC_BYTES] = b"RICHBAK\0";
const PURPOSE: &[u8] = b"rich-backup v1 backup";
pub(crate) const CHUNK_BYTES: usize = 1024 * 1024;
const SEALED_CHUNK_BYTES: usize = CHUNK_BYTES + TAG_BYTES;

const VAULT_AT: usize = MAGIC_BYTES + 2;
const COMPUTER_AT: usize = VAULT_AT + ID_BYTES;
const BACKUP_AT: usize = COMPUTER_AT + ID_BYTES;
const SALT_AT: usize = BACKUP_AT + ID_BYTES;
pub(crate) const HEADER_BYTES: usize = SALT_AT + SALT_BYTES;
const MAX_SEALED_BYTES: usize =
    HEADER_BYTES + MAX_CONTENT_BYTES + MAX_CONTENT_BYTES / CHUNK_BYTES * TAG_BYTES + CHECKSUM_BYTES;

/// Which computer made a backup and which one of its backups it is. Both are
/// random and readable by whoever stores the file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackupId {
    /// One per installation.
    pub computer: [u8; 16],
    /// One per backup.
    pub backup: [u8; 16],
}

/// Encrypts `content` as one backup file.
pub fn seal_backup(key: &DataKey, id: BackupId, content: &[u8]) -> Result<Vec<u8>, BackupError> {
    seal_with(key, id, content, &mut crypt::system_random)
}

/// Decrypts the backup asked for. Nothing is returned unless every chunk of it
/// is authentic.
pub fn open_backup(
    key: &DataKey,
    expected: BackupId,
    file: &[u8],
) -> Result<Zeroizing<Vec<u8>>, BackupError> {
    let body = crypt::verified(file, MAGIC)?;
    // After the version check: a later format may well hold more.
    if file.len() > MAX_SEALED_BYTES {
        return Err(BackupError::TooLarge);
    }
    if body.len() < HEADER_BYTES + TAG_BYTES {
        return Err(BackupError::Damaged);
    }
    let (header, mut sealed) = body.split_at(HEADER_BYTES);
    if header[VAULT_AT..COMPUTER_AT] != key.vault {
        return Err(BackupError::OtherVault);
    }
    let found = BackupId {
        computer: array(header, COMPUTER_AT),
        backup: array(header, BACKUP_AT),
    };
    if found != expected {
        return Err(BackupError::OtherBackup);
    }
    let cipher = crypt::derived_key(key.key.as_slice(), &header[SALT_AT..], PURPOSE)?;
    // Sized once: growing would leave plaintext behind in freed memory.
    let mut content = Zeroizing::new(Vec::with_capacity(sealed.len()));
    for number in 0.. {
        let last = sealed.len() <= SEALED_CHUNK_BYTES;
        let (chunk, rest) = sealed.split_at(sealed.len().min(SEALED_CHUNK_BYTES));
        let start = content.len();
        content.extend_from_slice(chunk);
        let length = cipher
            .open_in_place(
                nonce(number),
                aead::Aad::from(chunk_aad(header, number, last)),
                &mut content[start..],
            )
            .map_err(|_| BackupError::Damaged)?
            .len();
        content.truncate(start + length);
        if last {
            break;
        }
        sealed = rest;
    }
    Ok(content)
}

pub(crate) fn seal_with(
    key: &DataKey,
    id: BackupId,
    content: &[u8],
    fill: Fill<'_>,
) -> Result<Vec<u8>, BackupError> {
    if content.len() > MAX_CONTENT_BYTES {
        return Err(BackupError::TooLarge);
    }
    let chunks = content.len().div_ceil(CHUNK_BYTES).max(1);
    let size = HEADER_BYTES + content.len() + chunks * TAG_BYTES + CHECKSUM_BYTES;
    let mut file = Zeroizing::new(Vec::with_capacity(size));
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&crypt::VERSION.to_le_bytes());
    file.extend_from_slice(&key.vault);
    file.extend_from_slice(&id.computer);
    file.extend_from_slice(&id.backup);
    file.extend_from_slice(&crypt::random::<SALT_BYTES>(fill)?);
    let cipher = crypt::derived_key(key.key.as_slice(), &file[SALT_AT..], PURPOSE)?;
    let header: [u8; HEADER_BYTES] = array(&file, 0);
    for number in 0..chunks as u64 {
        let from = number as usize * CHUNK_BYTES;
        let to = content.len().min(from + CHUNK_BYTES);
        let start = file.len();
        file.extend_from_slice(&content[from..to]);
        let aad = chunk_aad(&header, number, number + 1 == chunks as u64);
        let tag = cipher
            .seal_in_place_separate_tag(nonce(number), aead::Aad::from(aad), &mut file[start..])
            .map_err(|_| BackupError::Crypto)?;
        file.extend_from_slice(tag.as_ref());
    }
    crypt::append_checksum(&mut file);
    Ok(std::mem::take(&mut *file))
}

/// The key is fresh for every file, so the chunk number is enough.
fn nonce(number: u64) -> aead::Nonce {
    let mut nonce = [0; aead::NONCE_LEN];
    nonce[4..].copy_from_slice(&number.to_be_bytes());
    aead::Nonce::assume_unique_for_key(nonce)
}

/// The whole header (format, vault, computer, backup), the chunk number and
/// whether it is the last one, so that no chunk can be moved, dropped or
/// borrowed.
fn chunk_aad(header: &[u8], number: u64, last: bool) -> Vec<u8> {
    [header, &number.to_le_bytes(), &[u8::from(last)]].concat()
}
