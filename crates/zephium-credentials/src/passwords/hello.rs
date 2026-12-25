//! Native approval for one specific Rich Browser vault record.

use super::{dpapi, EntryRevision, PasswordKey, StoreIdentity};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{factory, HSTRING};
use windows::Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows_future::{AsyncStatus, IAsyncOperation};

/// The only time interval within which a native approval can complete.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(120);
const PERMIT_TTL: Duration = Duration::from_secs(20);
static PROMPT_PENDING: AtomicBool = AtomicBool::new(false);

/// Safe outcomes. Never include a password, account, HWND or native message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HelloError {
    /// Windows Hello or its desktop interop is not available.
    Unavailable,
    /// Another window-owned prompt is already pending.
    Busy,
    /// Windows refused verification.
    Denied,
    /// The person dismissed the prompt.
    Cancelled,
    /// Verification did not complete in time.
    Expired,
    /// The supplied owner is not this process's foreground UI window.
    InvalidOwner,
}

struct PromptLease;

impl PromptLease {
    fn acquire() -> Result<Self, HelloError> {
        PROMPT_PENDING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| HelloError::Busy)
    }
}

impl Drop for PromptLease {
    fn drop(&mut self) {
        PROMPT_PENDING.store(false, Ordering::Release);
    }
}

/// What every native Windows Hello request here is made of. Dropping it
/// (including on a timeout) asks Windows to dismiss the request.
struct Request {
    operation: Option<IAsyncOperation<UserConsentVerificationResult>>,
    started: Instant,
    _lease: PromptLease,
}

impl Request {
    /// Runs on the UI thread owning the supplied, already-authorized HWND.
    /// The message is the browser's own localized prompt, not site content.
    fn begin(owner: HWND, message: &str) -> Result<Self, HelloError> {
        let mut process = 0;
        // SAFETY: this queries only the current thread/process and the supplied
        // live browser window. No pointers leave this stack.
        let owns_prompt = unsafe {
            !owner.is_invalid()
                && GetForegroundWindow() == owner
                && GetWindowThreadProcessId(owner, Some(&mut process)) == GetCurrentThreadId()
                && process == GetCurrentProcessId()
        };
        if !owns_prompt {
            return Err(HelloError::InvalidOwner);
        }
        if message.is_empty() || message.len() > 512 || message.chars().any(char::is_control) {
            return Err(HelloError::Unavailable);
        }
        let lease = PromptLease::acquire()?;
        let started = Instant::now();
        let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
            .map_err(|_| HelloError::Unavailable)?;
        // SAFETY: the owner was just checked on its UI thread, and the requested
        // WinRT interface is the documented verification result operation.
        let operation = unsafe {
            verifier.RequestVerificationForWindowAsync::<IAsyncOperation<UserConsentVerificationResult>>(
                owner,
                &HSTRING::from(message),
            )
        }
        .map_err(|_| HelloError::Unavailable)?;
        Ok(Self {
            operation: Some(operation),
            started,
            _lease: lease,
        })
    }

    /// Waits on the real Windows API. When the person was recognized, or why not.
    async fn complete(mut self) -> Result<Instant, HelloError> {
        let operation = self
            .operation
            .as_ref()
            .ok_or(HelloError::Unavailable)?
            .clone();
        let result = match operation.clone().await {
            Ok(verification) => verification,
            Err(_) if operation.Status().ok() == Some(AsyncStatus::Canceled) => {
                return Err(HelloError::Cancelled)
            }
            Err(_) => return Err(HelloError::Unavailable),
        };
        self.operation.take();
        recognized(result.0, self.started, Instant::now())
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(operation) = self.operation.take() {
            let _ = operation.Cancel();
        }
    }
}

/// A Windows Hello request for one record. No secret is held while it runs.
pub struct PendingHello {
    request: Request,
    revision: EntryRevision,
}

impl PendingHello {
    /// Consume the revision retained when the user saw the account list.
    /// Must be started on the owning foreground thread.
    pub fn begin(owner: HWND, revision: EntryRevision, message: &str) -> Result<Self, HelloError> {
        Request::begin(owner, message).map(|request| Self { request, revision })
    }

    /// The caller must enforce HELLO_TIMEOUT and recheck the profile/window
    /// intent before consuming the permit.
    pub async fn complete(self) -> Result<VerifiedReveal, HelloError> {
        Ok(VerifiedReveal {
            verified_at: self.request.complete().await?,
            revision: self.revision,
        })
    }
}

/// A Windows Hello request for every record of one profile at once.
pub struct PendingExport {
    request: Request,
    scope: StoreIdentity,
}

impl PendingExport {
    /// Must be started on the owning foreground thread.
    pub fn begin(owner: HWND, scope: StoreIdentity, message: &str) -> Result<Self, HelloError> {
        Request::begin(owner, message).map(|request| Self { request, scope })
    }

    /// As [`PendingHello::complete`].
    pub async fn complete(self) -> Result<VerifiedExport, HelloError> {
        Ok(VerifiedExport {
            verified_at: self.request.complete().await?,
            scope: self.scope,
        })
    }
}

/// As [`VerifiedReveal`], consumed only by one export. No approval for a
/// single record can stand in for it, or the other way round.
pub struct VerifiedExport {
    scope: StoreIdentity,
    verified_at: Instant,
}

impl VerifiedExport {
    #[cfg(test)]
    pub(super) fn given(scope: StoreIdentity, verified_at: Instant) -> Self {
        Self { scope, verified_at }
    }

    pub(super) fn authorize(self, scope: &StoreIdentity, now: Instant) -> bool {
        &self.scope == scope && fresh(self.verified_at, now)
    }
}

const BACKUP_PURPOSE: &[u8] = b"rich-backup passwords v1";

/// A Windows Hello request for putting passwords into the backup.
pub struct PendingBackupGrant {
    request: Request,
    vault: [u8; 16],
}

impl PendingBackupGrant {
    /// Must be started on the owning foreground thread. `vault` is the backup
    /// the passwords may go into and no other.
    pub fn begin(owner: HWND, vault: [u8; 16], message: &str) -> Result<Self, HelloError> {
        Request::begin(owner, message).map(|request| Self { request, vault })
    }

    /// As [`PendingHello::complete`].
    pub async fn complete(self) -> Result<BackupPermit, HelloError> {
        self.request.complete().await?;
        Ok(BackupPermit { vault: self.vault })
    }
}

/// The person's standing permission to copy passwords into one backup, given
/// once through Windows Hello. It opens no other way to read them. It is kept
/// sealed to this Windows user and forgotten when the person turns passwords
/// off or signs out.
pub struct BackupPermit {
    vault: [u8; 16],
}

impl BackupPermit {
    /// Stands in for Windows Hello in another crate's tests.
    #[cfg(any(test, all(debug_assertions, feature = "approval-for-tests")))]
    pub fn approved_for_tests(vault: [u8; 16]) -> Self {
        Self { vault }
    }

    /// The bytes to keep on this computer.
    pub fn sealed(&self) -> Result<Vec<u8>, super::StoreError> {
        dpapi::seal(&self.vault, BACKUP_PURPOSE)
    }

    /// A kept permission, if it is this Windows user's and for this backup.
    pub fn unseal(sealed: &[u8], vault: [u8; 16]) -> Option<Self> {
        let kept = dpapi::unseal(sealed, BACKUP_PURPOSE).ok()?;
        (kept.as_slice() == vault).then_some(Self { vault })
    }
}

fn fresh(verified_at: Instant, now: Instant) -> bool {
    now.checked_duration_since(verified_at)
        .is_some_and(|age| age <= PERMIT_TTL)
}

/// A short-lived, native-only approval. It cannot be constructed, copied,
/// serialized or reused by a downstream caller.
pub struct VerifiedReveal {
    revision: EntryRevision,
    verified_at: Instant,
}

impl VerifiedReveal {
    /// Stands in for Windows Hello in another crate's tests.
    #[cfg(all(debug_assertions, feature = "approval-for-tests"))]
    pub fn approved_for_tests(revision: EntryRevision) -> Self {
        Self {
            revision,
            verified_at: Instant::now(),
        }
    }

    /// Consumes the approval for its exact account and profile.
    pub(super) fn authorize(
        self,
        scope: &StoreIdentity,
        key: &PasswordKey,
        now: Instant,
    ) -> Option<EntryRevision> {
        (&self.revision.scope == scope && &self.revision.key == key && fresh(self.verified_at, now))
            .then_some(self.revision)
    }
}

fn recognized(result: i32, started: Instant, now: Instant) -> Result<Instant, HelloError> {
    if now
        .checked_duration_since(started)
        .is_none_or(|age| age > HELLO_TIMEOUT)
    {
        return Err(HelloError::Expired);
    }
    match UserConsentVerificationResult(result) {
        UserConsentVerificationResult::Verified => Ok(now),
        UserConsentVerificationResult::DeviceBusy => Err(HelloError::Busy),
        UserConsentVerificationResult::RetriesExhausted => Err(HelloError::Denied),
        UserConsentVerificationResult::Canceled => Err(HelloError::Cancelled),
        _ => Err(HelloError::Unavailable),
    }
}
/// Mutation selected before the OS prompt. Neither approval can reveal a password.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChangeAction {
    /// Update the selected revision.
    Edit,
    /// Remove the selected revision.
    Delete,
}

/// Binds a native prompt to exactly one edit or deletion.
pub struct PendingChange(PendingHello, ChangeAction);
/// Consumed only by the mutation path.
pub struct VerifiedChange(VerifiedReveal, ChangeAction);

impl PendingChange {
    /// Must be started on the owning foreground thread.
    pub fn begin(
        owner: HWND,
        revision: EntryRevision,
        action: ChangeAction,
        message: &str,
    ) -> Result<Self, HelloError> {
        PendingHello::begin(owner, revision, message).map(|pending| Self(pending, action))
    }
    /// Dropping this future cancels the OS request.
    pub async fn complete(self) -> Result<VerifiedChange, HelloError> {
        Ok(VerifiedChange(self.0.complete().await?, self.1))
    }
}
impl VerifiedChange {
    pub(super) fn consume(self, scope: &StoreIdentity) -> Option<(EntryRevision, ChangeAction)> {
        let key = self.0.revision.key.clone();
        Some((self.0.authorize(scope, &key, Instant::now())?, self.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn verify_completion(
        result: i32,
        started: Instant,
        now: Instant,
        revision: EntryRevision,
    ) -> Result<VerifiedReveal, HelloError> {
        recognized(result, started, now).map(|verified_at| VerifiedReveal {
            revision,
            verified_at,
        })
    }

    #[test]
    fn change_approval_is_bound_to_the_action_and_original_revision() {
        use super::super::{PasswordStore, SaveMode, StoreError};
        let temp = tempfile::tempdir().unwrap();
        let (scope, key) = intent();
        let mut vault = PasswordStore::open(&temp.path().join("test.sqlite"), scope).unwrap();
        vault
            .save(
                key.origin().as_str(),
                key.username(),
                zeroize::Zeroizing::new("fixture".to_owned()),
                "",
                SaveMode::Add,
            )
            .unwrap();
        let grant = |vault: &PasswordStore, action| {
            let (_, revision) = vault.settings_entries().unwrap().pop().unwrap();
            let now = Instant::now();
            VerifiedChange(verify_completion(0, now, now, revision).unwrap(), action)
        };
        let stale = grant(&vault, ChangeAction::Delete);
        vault
            .confirm_change(grant(&vault, ChangeAction::Edit), "changed", None)
            .unwrap();
        assert_eq!(
            vault.confirm_change(stale, "", None),
            Err(StoreError::Invalid)
        );
        assert_eq!(
            vault.confirm_change(grant(&vault, ChangeAction::Delete), "wrong", None),
            Err(StoreError::Invalid)
        );
        assert_eq!(vault.list("").unwrap()[0].note.as_deref(), Some("changed"));
        vault
            .confirm_change(grant(&vault, ChangeAction::Delete), "", None)
            .unwrap();
        assert!(vault.list("").unwrap().is_empty());
    }
    fn intent() -> (StoreIdentity, PasswordKey) {
        (
            StoreIdentity::new("synthetic-vault-A").unwrap(),
            PasswordKey::new("https://vault.example.test", "synthetic-account").unwrap(),
        )
    }

    fn synthetic_revision(scope: StoreIdentity, key: PasswordKey) -> EntryRevision {
        EntryRevision {
            scope,
            key,
            id: [7; 12],
        }
    }

    #[test]
    fn only_a_current_verified_result_can_create_a_one_use_permit() {
        let now = Instant::now();
        for (result, expected) in [
            (0, None),
            (1, Some(HelloError::Unavailable)),
            (2, Some(HelloError::Unavailable)),
            (3, Some(HelloError::Unavailable)),
            (4, Some(HelloError::Busy)),
            (5, Some(HelloError::Denied)),
            (6, Some(HelloError::Cancelled)),
            (1234, Some(HelloError::Unavailable)),
        ] {
            let (scope, key) = intent();
            assert_eq!(
                verify_completion(result, now, now, synthetic_revision(scope, key)).err(),
                expected
            );
        }
        let (scope, key) = intent();
        assert_eq!(
            verify_completion(
                0,
                now,
                now + Duration::from_secs(121),
                synthetic_revision(scope, key)
            )
            .err(),
            Some(HelloError::Expired)
        );
    }

    #[test]
    fn only_a_bound_permit_can_open_the_synthetic_vault_record() {
        use super::super::{PasswordStore, SaveMode, StoreError};
        use zeroize::Zeroizing;
        let temp = tempfile::tempdir().unwrap();
        let (scope, key) = intent();
        let mut vault =
            PasswordStore::open(&temp.path().join("synthetic-vault.sqlite"), scope.clone())
                .unwrap();
        vault
            .save(
                key.origin().as_str(),
                key.username(),
                Zeroizing::new("not-a-real-password".to_owned()),
                "",
                SaveMode::Add,
            )
            .unwrap();
        let now = Instant::now();
        let wrong = PasswordKey::new("https://other.example.test", key.username()).unwrap();
        let wrong_permit =
            verify_completion(0, now, now, synthetic_revision(scope.clone(), wrong)).unwrap();
        assert_eq!(
            vault.reveal(&key, wrong_permit).err(),
            Some(StoreError::Scope)
        );
        let (_, revision) = vault.edit_snapshot(&key).unwrap();
        let correct_permit = verify_completion(0, now, now, revision).unwrap();
        let revealed = vault.reveal(&key, correct_permit).unwrap();
        assert!(revealed.as_str() == "not-a-real-password");
    }

    #[test]
    fn a_login_alone_needs_the_same_current_permit() {
        use super::super::{PasswordStore, SaveMode, StoreError};
        let temp = tempfile::tempdir().unwrap();
        let (scope, key) = intent();
        let mut vault =
            PasswordStore::open(&temp.path().join("test.sqlite"), scope.clone()).unwrap();
        let mut save = |mode| {
            let secret = zeroize::Zeroizing::new("fixture".to_owned());
            let origin = key.origin().as_str();
            vault
                .save(origin, key.username(), secret, "", mode)
                .unwrap();
            vault.edit_snapshot(&key).unwrap().1
        };
        let now = Instant::now();
        let permit = |revision| verify_completion(0, now, now, revision).unwrap();
        let old = save(SaveMode::Add);
        let new = save(SaveMode::Update);
        assert_eq!(
            vault.confirm_login(&key, permit(old)),
            Err(StoreError::Invalid)
        );
        let other = PasswordKey::new("https://vault.example.test", "other").unwrap();
        assert_eq!(
            vault.confirm_login(&other, permit(new.clone())),
            Err(StoreError::Scope)
        );
        assert_eq!(vault.confirm_login(&key, permit(new)), Ok(()));
        let gone = permit(vault.edit_snapshot(&key).unwrap().1);
        vault.delete(&key).unwrap();
        assert_eq!(vault.confirm_login(&key, gone), Err(StoreError::Missing));
    }
    #[test]
    fn replacing_an_account_during_hello_requires_a_fresh_choice_even_after_reopen() {
        use super::super::{PasswordStore, SaveMode, StoreError};
        use zeroize::Zeroizing;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("synthetic-vault.sqlite");
        let (scope, key) = intent();
        let mut vault = PasswordStore::open(&path, scope.clone()).unwrap();
        vault
            .save(
                key.origin().as_str(),
                key.username(),
                Zeroizing::new("fixture-a".to_owned()),
                "",
                SaveMode::Add,
            )
            .unwrap();
        let selected = vault.fill_candidates(key.origin()).unwrap().pop().unwrap();
        assert_eq!(selected.account(), &key);
        drop(vault);
        let started = Instant::now();
        let mut vault = PasswordStore::open(&path, scope.clone()).unwrap();
        vault
            .save(
                key.origin().as_str(),
                key.username(),
                Zeroizing::new("fixture-b".to_owned()),
                "",
                SaveMode::Update,
            )
            .unwrap();
        drop(vault);
        let stale = verify_completion(0, started, Instant::now(), selected).unwrap();
        let vault = PasswordStore::open(&path, scope).unwrap();
        assert_eq!(vault.reveal(&key, stale).err(), Some(StoreError::Invalid));
        let fresh = vault.fill_candidates(key.origin()).unwrap().pop().unwrap();
        let permit = verify_completion(0, started, Instant::now(), fresh).unwrap();
        assert!(vault.reveal(&key, permit).unwrap().as_str() == "fixture-b");
    }

    #[test]
    fn a_permit_cannot_approve_another_profile_account_or_late_reveal() {
        let now = Instant::now();
        let other_scope = StoreIdentity::new("synthetic-vault-B").unwrap();
        let other_key = PasswordKey::new("https://vault.example.test", "other-synthetic").unwrap();
        let (scope, key) = intent();
        let fresh = || {
            verify_completion(0, now, now, synthetic_revision(scope.clone(), key.clone())).unwrap()
        };
        assert!(fresh().authorize(&scope, &key, now).is_some());
        assert!(fresh().authorize(&other_scope, &key, now).is_none());
        assert!(fresh().authorize(&scope, &other_key, now).is_none());
        assert!(fresh()
            .authorize(&scope, &key, now + Duration::from_secs(21))
            .is_none());
    }
}
