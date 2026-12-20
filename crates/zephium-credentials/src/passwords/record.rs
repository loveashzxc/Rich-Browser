use super::SiteOrigin;
use zeroize::Zeroizing;

const MAX_LOGIN_BYTES: usize = 512;
pub(super) const MAX_PASSWORD_BYTES: usize = 2048;
const MAX_NOTE_BYTES: usize = 4096;

/// A password entry's identity *within one browser profile*. Usernames
/// remain case-sensitive and are never normalized into another account.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PasswordKey {
    origin: SiteOrigin,
    username: Box<str>,
}

impl PasswordKey {
    /// Validates storage identity without examining any password.
    pub fn new(url: &str, username: &str) -> Option<Self> {
        if username.len() > MAX_LOGIN_BYTES || username.chars().any(char::is_control) {
            return None;
        }
        Some(Self {
            origin: SiteOrigin::parse(url)?,
            username: username.into(),
        })
    }

    /// The canonical authenticated web origin.
    pub fn origin(&self) -> &SiteOrigin {
        &self.origin
    }

    /// The exact username supplied by the profile owner.
    pub fn username(&self) -> &str {
        &self.username
    }
}

/// Display metadata, intentionally incapable of carrying the password field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PasswordMetadata {
    /// The scoped identity of the account.
    pub key: PasswordKey,
    /// Optional local note.
    pub note: Option<Box<str>>,
}

/// A proposed website password; it has no debug or serialization interface.
pub(crate) struct Draft {
    pub(crate) metadata: PasswordMetadata,
    pub(crate) secret: Zeroizing<String>,
}

pub(super) fn valid_note(note: &str) -> bool {
    note.len() <= MAX_NOTE_BYTES
        && !note
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
}

impl Draft {
    pub(crate) fn new(key: PasswordKey, secret: Zeroizing<String>, note: &str) -> Option<Self> {
        if secret.is_empty()
            || secret.len() > MAX_PASSWORD_BYTES
            || secret.chars().any(char::is_control)
            || !valid_note(note)
        {
            return None;
        }
        Some(Self {
            metadata: PasswordMetadata {
                key,
                note: (!note.is_empty()).then(|| note.into()),
            },
            secret,
        })
    }
}
