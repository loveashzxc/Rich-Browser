//! The person's own Google Drive as the place a Rich account keeps backups:
//! sign-in, the few Drive calls it takes, and the layout of the app's hidden
//! folder. Everything that leaves this crate for Google is sealed already, and
//! the only scope asked for is that folder.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod account;
mod client;
mod files;
mod oauth;
pub mod rich;

#[cfg(any(test, feature = "fake-server"))]
pub mod fake;

// The stand-in's addresses are plain HTTP on this computer: a build that ships
// cannot hold them by mistake.
#[cfg(all(feature = "fake-server", not(debug_assertions)))]
const _: () = assert!(
    option_env!("RICH_TEST_BUILD").is_some(),
    "fake-server is for test builds: set RICH_TEST_BUILD to build one"
);

#[cfg(test)]
mod tests;

pub use account::{Cloud, CopyEntry, Vault};
pub use client::{set_proxy, App, Endpoints, Session};
pub use files::{Account, Entry};
pub use oauth::{SignIn, SIGN_IN_TIME};

/// Why Google Drive could not do what was asked. Carries nothing secret.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DriveError {
    /// No connection, or it broke on the way.
    #[error("no connection to Google")]
    Offline,
    /// The sign-in is gone: revoked, expired or never finished.
    #[error("signed out of Google")]
    SignedOut,
    /// Signed in without the permission to the app's folder.
    #[error("access to the app's folder was not given")]
    NoAccess,
    /// The person's Drive has no room.
    #[error("Google Drive is full")]
    Full,
    /// Google asks to come back later, and kept asking.
    #[error("Google is busy")]
    Busy,
    /// The file is not there.
    #[error("no such file")]
    Missing,
    /// What Google says it received is not what was sent.
    #[error("the upload could not be verified")]
    Unverified,
    /// Larger than a backup may be.
    #[error("too large")]
    TooLarge,
    /// The person did not finish signing in, or said no.
    #[error("sign-in was not finished")]
    Cancelled,
    /// This computer could not wait for the answer.
    #[error("sign-in could not be started")]
    Local,
    /// Any other answer.
    #[error("Google refused the request ({0})")]
    Refused(u16),
}
