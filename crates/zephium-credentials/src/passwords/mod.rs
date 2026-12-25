//! The local website password manager. Its records and navigation scope
//! are unrelated to Work tokens and passkey authorization.
#[cfg(windows)]
mod backup;
#[cfg(windows)]
mod desk;
#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
mod export;
#[cfg(windows)]
mod generator;
#[cfg(windows)]
mod hello;
#[cfg(windows)]
mod import;
#[cfg(windows)]
mod keep;
mod origin;
#[cfg(windows)]
mod record;
#[cfg(windows)]
mod store;
#[cfg(windows)]
mod strength;

pub use origin::SiteOrigin;

#[cfg(windows)]
pub use backup::BackupRecord;
#[cfg(windows)]
pub use desk::{Approved, PasswordDesk, Place, Submitted, OFFER_LIFE};

#[cfg(windows)]
pub use generator::generate_password;
/// What a clear password travels in.
#[cfg(windows)]
pub use zeroize::Zeroizing;

#[cfg(windows)]
pub use hello::{
    BackupPermit, ChangeAction, HelloError, PendingBackupGrant, PendingChange, PendingExport,
    PendingHello, VerifiedChange, VerifiedExport, VerifiedReveal, HELLO_TIMEOUT,
};
#[cfg(windows)]
pub use import::{prepare_csv, ImportCounts, ImportError, ImportPlan};
#[cfg(windows)]
pub use keep::{keep, kept};
#[cfg(windows)]
pub use record::{PasswordKey, PasswordMetadata};

#[cfg(windows)]
pub use store::{
    EntryRevision, PasswordStore, PasswordWarning, PendingSave, SaveMode, ScopedPreview,
    StoreError, StoreIdentity,
};
