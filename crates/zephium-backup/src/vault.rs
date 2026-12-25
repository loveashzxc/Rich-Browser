//! The vault header: one data key, wrapped by the password and by the code.

use std::num::NonZeroU32;
use std::ops::RangeInclusive;

use ring::{aead, pbkdf2};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::code::{self, RecoveryCode};
#[cfg(test)]
use crate::crypt::CHECKSUM_BYTES;
use crate::crypt::{self, array, Fill};
use crate::crypt::{ID_BYTES, KEY_BYTES, MAGIC_BYTES, SALT_BYTES, TAG_BYTES};
use crate::BackupError;

/// The longest password accepted, in bytes of UTF-8, both as typed and in NFC.
pub const MAX_PASSWORD_BYTES: usize = 1024;

const MAGIC: &[u8; MAGIC_BYTES] = b"RICHVLT\0";
const CODE_PURPOSE: &[u8] = b"rich-backup v1 recovery code";

const WRAPPED_BYTES: usize = KEY_BYTES + TAG_BYTES;
const VAULT_AT: usize = MAGIC_BYTES + 2;
const PASSES_AT: usize = VAULT_AT + ID_BYTES;
const PASSWORD_SALT_AT: usize = PASSES_AT + 4;
const PASSWORD_WRAP_AT: usize = PASSWORD_SALT_AT + SALT_BYTES;
const CODE_SALT_AT: usize = PASSWORD_WRAP_AT + WRAPPED_BYTES;
const CODE_WRAP_AT: usize = CODE_SALT_AT + SALT_BYTES;
const BODY_BYTES: usize = CODE_WRAP_AT + WRAPPED_BYTES;
#[cfg(test)]
pub(crate) const HEADER_BYTES: usize = BODY_BYTES + CHECKSUM_BYTES;

/// Password passes: what a new vault gets and what a header may ask for. Only
/// this crate's tests can use other numbers.
#[derive(Clone, Copy)]
pub(crate) struct Passes {
    pub(crate) new: u32,
    pub(crate) least: u32,
    pub(crate) most: u32,
}

pub(crate) const PASSES: Passes = Passes {
    new: 1_000_000,
    least: 600_000,
    most: 10_000_000,
};

impl Passes {
    fn allowed(self) -> RangeInclusive<u32> {
        self.least..=self.most
    }
}

/// The key every backup of one vault hangs from. The app keeps it under the
/// system's own protection so that backups can run without the password.
pub struct DataKey {
    pub(crate) vault: [u8; ID_BYTES],
    pub(crate) key: Zeroizing<[u8; KEY_BYTES]>,
}

impl DataKey {
    /// Which vault this key belongs to.
    pub fn vault(&self) -> [u8; ID_BYTES] {
        self.vault
    }

    /// Vault id and key, for the caller to protect before it is stored.
    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(ID_BYTES + KEY_BYTES));
        out.extend_from_slice(&self.vault);
        out.extend_from_slice(self.key.as_slice());
        out
    }

    /// The reverse of [`DataKey::to_bytes`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, BackupError> {
        if bytes.len() != ID_BYTES + KEY_BYTES {
            return Err(BackupError::Damaged);
        }
        let mut key = Zeroizing::new([0; KEY_BYTES]);
        key.copy_from_slice(&bytes[ID_BYTES..]);
        Ok(Self {
            vault: array(bytes, 0),
            key,
        })
    }
}

impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataKey(..)")
    }
}

/// What [`create_vault`] makes.
#[derive(Debug)]
pub struct NewVault {
    /// The header to store beside the backups. Holds no readable secret.
    pub header: Vec<u8>,
    /// To show to the person once.
    pub code: RecoveryCode,
    /// The new data key.
    pub key: DataKey,
}

/// Makes a data key and a header that the password and a new recovery code
/// both open.
pub fn create_vault(password: &str) -> Result<NewVault, BackupError> {
    create_with(password, PASSES, &mut crypt::system_random)
}

/// Opens a header with the password.
pub fn open_with_password(header: &[u8], password: &str) -> Result<DataKey, BackupError> {
    open_with_password_within(header, password, PASSES)
}

/// Opens a header with the recovery code, as typed.
pub fn open_with_code(header: &[u8], code: &str) -> Result<DataKey, BackupError> {
    let body = parsed(header)?;
    let secret = code::parse(code)?;
    let salt = &body[CODE_SALT_AT..CODE_WRAP_AT];
    let wrapping = crypt::derived_key(secret.as_slice(), salt, CODE_PURPOSE)?;
    unwrap_key(body, &wrapping, &code_aad(body), CODE_WRAP_AT).ok_or(BackupError::WrongCode)
}

/// Whether `key` is the key of the vault this header opens.
pub fn belongs(header: &[u8], key: &DataKey) -> bool {
    header_of(header, key).is_ok()
}

/// A header with the same data key and recovery code under a new password. The
/// old header still opens with the old one: the caller has to delete it.
pub fn change_password(
    header: &[u8],
    key: &DataKey,
    new_password: &str,
) -> Result<Vec<u8>, BackupError> {
    change_password_with(header, key, new_password, PASSES, &mut crypt::system_random)
}

/// A header with the same data key and password under a new recovery code. The
/// old header still opens with the old code: the caller has to delete it.
pub fn new_recovery_code(
    header: &[u8],
    key: &DataKey,
) -> Result<(Vec<u8>, RecoveryCode), BackupError> {
    let mut out = header_of(header, key)?;
    let code = wrap_under_code(&mut out, key, &mut crypt::system_random)?;
    crypt::append_checksum(&mut out);
    Ok((out, code))
}

pub(crate) fn create_with(
    password: &str,
    passes: Passes,
    fill: Fill<'_>,
) -> Result<NewVault, BackupError> {
    let mut key = DataKey {
        vault: crypt::random(fill)?,
        key: Zeroizing::new([0; KEY_BYTES]),
    };
    fill(key.key.as_mut_slice())?;
    let mut header = vec![0; BODY_BYTES];
    header[..MAGIC_BYTES].copy_from_slice(MAGIC);
    header[MAGIC_BYTES..VAULT_AT].copy_from_slice(&crypt::VERSION.to_le_bytes());
    header[VAULT_AT..PASSES_AT].copy_from_slice(&key.vault);
    wrap_under_password(&mut header, &key, password, passes.new, fill)?;
    let code = wrap_under_code(&mut header, &key, fill)?;
    crypt::append_checksum(&mut header);
    Ok(NewVault { header, code, key })
}

pub(crate) fn open_with_password_within(
    header: &[u8],
    password: &str,
    passes: Passes,
) -> Result<DataKey, BackupError> {
    let body = parsed(header)?;
    let count = u32::from_le_bytes(array(body, PASSES_AT));
    if !passes.allowed().contains(&count) {
        return Err(BackupError::Damaged);
    }
    let salt = &body[PASSWORD_SALT_AT..PASSWORD_WRAP_AT];
    let wrapping = password_key(password, salt, count)?;
    unwrap_key(body, &wrapping, &password_aad(body), PASSWORD_WRAP_AT)
        .ok_or(BackupError::WrongPassword)
}

pub(crate) fn change_password_with(
    header: &[u8],
    key: &DataKey,
    new_password: &str,
    passes: Passes,
    fill: Fill<'_>,
) -> Result<Vec<u8>, BackupError> {
    let mut out = header_of(header, key)?;
    wrap_under_password(&mut out, key, new_password, passes.new, fill)?;
    crypt::append_checksum(&mut out);
    Ok(out)
}

fn parsed(header: &[u8]) -> Result<&[u8], BackupError> {
    let body = crypt::verified(header, MAGIC)?;
    if body.len() != BODY_BYTES {
        return Err(BackupError::Damaged);
    }
    Ok(body)
}

/// A copy of the header, without its checksum, to rewrite one slot of.
fn header_of(header: &[u8], key: &DataKey) -> Result<Vec<u8>, BackupError> {
    let body = parsed(header)?;
    if body[VAULT_AT..PASSES_AT] != key.vault {
        return Err(BackupError::OtherVault);
    }
    Ok(body.to_vec())
}

fn password_key(
    password: &str,
    salt: &[u8],
    passes: u32,
) -> Result<aead::LessSafeKey, BackupError> {
    let password = normalized(password)?;
    let passes = NonZeroU32::new(passes).ok_or(BackupError::Damaged)?;
    let mut bytes = Zeroizing::new([0; KEY_BYTES]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA512,
        passes,
        salt,
        password.as_bytes(),
        bytes.as_mut_slice(),
    );
    crypt::key_from_bytes(&bytes)
}

/// The password in NFC, so that the same letters typed on another system give
/// the same key. Case and spaces stay as typed.
fn normalized(password: &str) -> Result<Zeroizing<String>, BackupError> {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES {
        return Err(BackupError::UnusablePassword);
    }
    // NFC at most triples UTF-8; sized once so that no copy is left behind.
    let mut out = Zeroizing::new(String::with_capacity(password.len() * 3));
    out.extend(password.nfc());
    if out.len() > MAX_PASSWORD_BYTES {
        return Err(BackupError::UnusablePassword);
    }
    Ok(out)
}

/// Magic, version, vault, passes and salt.
fn password_aad(header: &[u8]) -> Vec<u8> {
    header[..PASSWORD_WRAP_AT].to_vec()
}

/// Magic, version, vault and the code's salt: nothing a password change moves.
fn code_aad(header: &[u8]) -> Vec<u8> {
    [&header[..PASSES_AT], &header[CODE_SALT_AT..CODE_WRAP_AT]].concat()
}

fn wrap_under_password(
    header: &mut [u8],
    key: &DataKey,
    password: &str,
    passes: u32,
    fill: Fill<'_>,
) -> Result<(), BackupError> {
    header[PASSES_AT..PASSWORD_SALT_AT].copy_from_slice(&passes.to_le_bytes());
    fill(&mut header[PASSWORD_SALT_AT..PASSWORD_WRAP_AT])?;
    let wrapping = password_key(
        password,
        &header[PASSWORD_SALT_AT..PASSWORD_WRAP_AT],
        passes,
    )?;
    let aad = password_aad(header);
    wrap_key(header, key, &wrapping, &aad, PASSWORD_WRAP_AT)
}

fn wrap_under_code(
    header: &mut [u8],
    key: &DataKey,
    fill: Fill<'_>,
) -> Result<RecoveryCode, BackupError> {
    let mut secret = Zeroizing::new([0; code::SECRET_SYMBOLS]);
    fill(secret.as_mut_slice())?;
    secret.iter_mut().for_each(|symbol| *symbol &= 31);
    fill(&mut header[CODE_SALT_AT..CODE_WRAP_AT])?;
    let salt = &header[CODE_SALT_AT..CODE_WRAP_AT];
    let wrapping = crypt::derived_key(secret.as_slice(), salt, CODE_PURPOSE)?;
    let aad = code_aad(header);
    wrap_key(header, key, &wrapping, &aad, CODE_WRAP_AT)?;
    Ok(RecoveryCode::from_secret(&secret))
}

/// Every wrapping key comes from a fresh salt and seals one thing, so its
/// nonce is all zeros.
fn zero_nonce() -> aead::Nonce {
    aead::Nonce::assume_unique_for_key([0; aead::NONCE_LEN])
}

fn wrap_key(
    header: &mut [u8],
    key: &DataKey,
    wrapping: &aead::LessSafeKey,
    aad: &[u8],
    at: usize,
) -> Result<(), BackupError> {
    let slot = &mut header[at..at + WRAPPED_BYTES];
    let (secret, tag_out) = slot.split_at_mut(KEY_BYTES);
    secret.copy_from_slice(key.key.as_slice());
    let tag = wrapping
        .seal_in_place_separate_tag(zero_nonce(), aead::Aad::from(aad), secret)
        .map_err(|_| BackupError::Crypto)?;
    tag_out.copy_from_slice(tag.as_ref());
    Ok(())
}

fn unwrap_key(
    header: &[u8],
    wrapping: &aead::LessSafeKey,
    aad: &[u8],
    at: usize,
) -> Option<DataKey> {
    let mut slot = Zeroizing::new(array::<WRAPPED_BYTES>(header, at));
    let opened = wrapping
        .open_in_place(zero_nonce(), aead::Aad::from(aad), slot.as_mut_slice())
        .ok()?;
    let mut key = Zeroizing::new([0; KEY_BYTES]);
    key.copy_from_slice(opened);
    Some(DataKey {
        vault: array(header, VAULT_AT),
        key,
    })
}
