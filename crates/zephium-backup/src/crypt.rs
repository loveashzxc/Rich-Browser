//! The few `ring` calls both file kinds share.

use ring::{aead, digest, hkdf, rand};
use zeroize::Zeroizing;

use crate::BackupError;

pub(crate) const VERSION: u16 = 1;
pub(crate) const MAGIC_BYTES: usize = 8;
pub(crate) const ID_BYTES: usize = 16;
pub(crate) const SALT_BYTES: usize = 32;
pub(crate) const KEY_BYTES: usize = 32;
pub(crate) const TAG_BYTES: usize = 16;
pub(crate) const CHECKSUM_BYTES: usize = 32;

/// Where random bytes come from. Tests pass their own to pin the format.
pub(crate) type Fill<'a> = &'a mut dyn FnMut(&mut [u8]) -> Result<(), BackupError>;

pub(crate) fn system_random(out: &mut [u8]) -> Result<(), BackupError> {
    rand::SecureRandom::fill(&rand::SystemRandom::new(), out).map_err(|_| BackupError::Crypto)
}

pub(crate) fn random<const N: usize>(fill: Fill<'_>) -> Result<[u8; N], BackupError> {
    let mut out = [0; N];
    fill(&mut out)?;
    Ok(out)
}

/// The `N` bytes at `at`. The caller has already checked the length.
pub(crate) fn array<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    let mut out = [0; N];
    out.copy_from_slice(&bytes[at..at + N]);
    out
}

pub(crate) fn append_checksum(file: &mut Vec<u8>) {
    let checksum = digest::digest(&digest::SHA256, file);
    file.extend_from_slice(checksum.as_ref());
}

/// Checks magic, checksum and version, in that order, and returns the file
/// without its checksum.
pub(crate) fn verified<'a>(
    file: &'a [u8],
    magic: &[u8; MAGIC_BYTES],
) -> Result<&'a [u8], BackupError> {
    if file.len() < MAGIC_BYTES + 2 + CHECKSUM_BYTES || !file.starts_with(magic) {
        return Err(BackupError::Damaged);
    }
    let (body, checksum) = file.split_at(file.len() - CHECKSUM_BYTES);
    if digest::digest(&digest::SHA256, body).as_ref() != checksum {
        return Err(BackupError::Damaged);
    }
    match u16::from_le_bytes(array(body, MAGIC_BYTES)) {
        VERSION => Ok(body),
        newer if newer > VERSION => Err(BackupError::NewerVersion),
        _ => Err(BackupError::Damaged),
    }
}

/// HKDF-SHA256 to an AES-256-GCM key.
pub(crate) fn derived_key(
    secret: &[u8],
    salt: &[u8],
    purpose: &[u8],
) -> Result<aead::LessSafeKey, BackupError> {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(secret);
    let info = [purpose];
    let okm = prk
        .expand(&info, &aead::AES_256_GCM)
        .map_err(|_| BackupError::Crypto)?;
    Ok(aead::LessSafeKey::new(aead::UnboundKey::from(okm)))
}

pub(crate) fn key_from_bytes(
    bytes: &Zeroizing<[u8; KEY_BYTES]>,
) -> Result<aead::LessSafeKey, BackupError> {
    let key = aead::UnboundKey::new(&aead::AES_256_GCM, bytes.as_slice())
        .map_err(|_| BackupError::Crypto)?;
    Ok(aead::LessSafeKey::new(key))
}
