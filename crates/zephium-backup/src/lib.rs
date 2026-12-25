//! Encrypted backups for a Rich account: the key vault and the backup file,
//! format 1, and what goes inside it. No network, no interface, no access to a
//! profile.
//!
//! A random 256-bit data key protects every backup. The vault header holds it
//! twice: under a key from the password (PBKDF2-HMAC-SHA512) and under a key
//! from the recovery code (HKDF-SHA256). All integers are little-endian except
//! the chunk number inside a nonce.
//!
//! The password is taken as the UTF-8 of its NFC form, with case and spaces as
//! typed. The recovery code is 27 random symbols of Crockford's base32 and one
//! check symbol; what goes into HKDF is the 27 symbol values, one byte each.
//!
//! Vault header, 222 bytes:
//! `"RICHVLT\0"`, version u16, vault id 16, passes u32, password salt 32,
//! data key under the password 48, code salt 32, data key under the code 48,
//! SHA-256 of everything before it 32.
//!
//! Backup file:
//! `"RICHBAK\0"`, version u16, vault id 16, computer id 16, backup id 16,
//! salt 32, then the content in AES-256-GCM chunks of 1 MiB (each followed by
//! its 16-byte tag), then SHA-256 of everything before it 32.
//!
//! The checksum is not a protection against anyone: the tags are. It tells a
//! damaged file apart from a wrong password, and every later format has to keep
//! the magic, the version and the trailing checksum where they are, so that an
//! old browser can say "update me" instead of "damaged".
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod backup;
mod code;
pub mod content;
mod crypt;
pub mod schedule;
pub mod tabs;
mod vault;

#[cfg(test)]
mod tests;

pub use backup::{open_backup, seal_backup, BackupId, MAX_CONTENT_BYTES};
pub use code::RecoveryCode;
pub use vault::{
    belongs, change_password, create_vault, new_recovery_code, open_with_code, open_with_password,
    DataKey, NewVault, MAX_PASSWORD_BYTES,
};

/// Why a vault or a backup was refused. Carries nothing from the file or the
/// secrets.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum BackupError {
    /// The file is cut short, altered or not one of ours.
    #[error("the file is damaged")]
    Damaged,
    /// Written by a later format: the browser has to be updated.
    #[error("the file was written by a newer version")]
    NewerVersion,
    /// The file is intact and the password does not open it.
    #[error("wrong password")]
    WrongPassword,
    /// The code is well formed and does not open this vault.
    #[error("wrong recovery code")]
    WrongCode,
    /// The code cannot be one of ours: a character is missing or mistyped.
    #[error("the recovery code is mistyped")]
    MistypedCode,
    /// The backup or the key belongs to a different vault.
    #[error("this belongs to a different vault")]
    OtherVault,
    /// The backup is not the one that was asked for.
    #[error("this is a different backup")]
    OtherBackup,
    /// The password is empty or longer than [`MAX_PASSWORD_BYTES`].
    #[error("the password cannot be used")]
    UnusablePassword,
    /// More than [`MAX_CONTENT_BYTES`].
    #[error("the backup is too large")]
    TooLarge,
    /// The system gave no random bytes, or a key operation failed.
    #[error("encryption failed")]
    Crypto,
}
