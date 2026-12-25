//! An isolated SQLite database containing only this manager's own records.
//! Website passwords are protected by Windows before reaching SQLite.
use super::dpapi;
use super::record::Draft;
use super::{prepare_csv, ImportCounts, ImportError, ImportPlan, PasswordKey, PasswordMetadata};
use ring::rand::SecureRandom;
use ring::{aead, hmac, rand};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;
use zeroize::Zeroizing;

const MAX_RECORDS: u32 = 4096;
const MAX_QUERY_BYTES: usize = 4096;
const APP_ID: i32 = 0x52425057; // RBPW
const SCHEMA: &str = "
    CREATE TABLE vault_scope(
        id INTEGER PRIMARY KEY CHECK(id=1),
        wrapped BLOB NOT NULL CHECK(length(wrapped) BETWEEN 1 AND 8192)
    ) STRICT;
    CREATE TABLE saved_passwords(
        id BLOB PRIMARY KEY CHECK(length(id)=12),
        metadata BLOB NOT NULL CHECK(length(metadata) BETWEEN 17 AND 5200),
        sealed BLOB NOT NULL CHECK(length(sealed) BETWEEN 1 AND 8192)
    ) STRICT, WITHOUT ROWID;
";

/// The immutable ID of one **trusted caller's** profile, not a path and
/// not a value to accept from a website or untrusted frontend.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoreIdentity(Box<str>);

impl StoreIdentity {
    /// Accepts a bounded persisted ASCII profile identifier.
    pub fn new(id: &str) -> Option<Self> {
        if id.is_empty()
            || id.len() > 96
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        Some(Self(id.into()))
    }

    fn entropy(&self, key: &PasswordKey) -> Zeroizing<Vec<u8>> {
        let origin = key.origin().as_str();
        let username = key.username();
        let mut bytes = Zeroizing::new(Vec::with_capacity(1200));
        bytes.extend_from_slice(b"RichBrowser.PasswordStore.v2\0");
        for part in [self.0.as_ref(), origin, username] {
            bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
            bytes.extend_from_slice(part.as_bytes());
        }
        bytes
    }
}

/// Caller-visible failures with no raw credential, path, or OS diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreError {
    /// Invalid record fields or unsupported database identity.
    Invalid,
    /// Attempted to update a non-existent entry.
    Missing,
    /// Attempted to add an existing entry.
    Exists,
    /// A preview or database belongs to another profile.
    Scope,
    /// Storage unavailable, locked or corrupt.
    Unavailable,
    /// Windows cryptographic protection could not be applied or validated.
    Protection,
    /// The vault reached its record bound.
    Capacity,
    /// The selected file was refused before writing anything.
    Csv(ImportError),
}

impl From<rusqlite::Error> for StoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}

/// Explicit user decision; a new record can never silently replace an old one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SaveMode {
    /// Create a new origin/username pair.
    Add,
    /// Update the explicitly selected origin/username pair.
    Update,
}

/// Native-only handle to the exact version selected for editing or Windows Hello. Do not send
/// this to content or use it as a substitute for checking current profile scope.
#[derive(Clone)]
pub struct EntryRevision {
    pub(super) scope: StoreIdentity,
    pub(super) key: PasswordKey,
    pub(super) id: RowId,
}

impl EntryRevision {
    /// Display only this identity. Keep the revision in the trusted host.
    pub fn account(&self) -> &PasswordKey {
        &self.key
    }
}

/// One native review. Only the key and action may be projected to the
/// trusted UI. Dropping the review cancels it without opening a transaction.
pub struct PendingSave {
    scope: StoreIdentity,
    key: PasswordKey,
    expected: Option<RowId>,
    sealed: Vec<u8>,
}

impl PendingSave {
    /// Exact account presented for confirmation.
    pub fn key(&self) -> &PasswordKey {
        &self.key
    }

    pub(super) fn belongs_to(&self, scope: &StoreIdentity) -> bool {
        self.scope == *scope
    }

    /// The decision must not silently change while the prompt is open.
    pub fn mode(&self) -> SaveMode {
        if self.expected.is_some() {
            SaveMode::Update
        } else {
            SaveMode::Add
        }
    }
}

/// One preview tied to its source profile. It is not serializable or cloneable.
pub struct ScopedPreview {
    scope: StoreIdentity,
    plan: ImportPlan,
}

impl ScopedPreview {
    pub(super) fn of(scope: StoreIdentity, plan: ImportPlan) -> Self {
        Self { scope, plan }
    }

    /// Safe preview counts for trusted Chrome.
    pub fn counts(&self) -> ImportCounts {
        self.plan.counts()
    }
}

/// A warning about an account, with no password or stable fingerprint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PasswordWarning {
    /// The scoped identity of the affected account.
    pub key: PasswordKey,
    /// Basic local password-strength heuristic flagged this password.
    pub weak: bool,
    /// Another entry in this profile uses this same password.
    pub reused: bool,
}

/// Profile-scoped database, for use by a blocking native caller. No case of
/// this API reads any other browser's slots, files, or credentials.
pub struct PasswordStore {
    db: Connection,
    cipher: aead::LessSafeKey,
    scope: StoreIdentity,
}

impl PasswordStore {
    /// Opens a trusted browser-owned path, never a path supplied by web
    /// content or an import file. Refuses wrong database type or profile ID.
    pub fn open(path: &Path, scope: StoreIdentity) -> Result<Self, StoreError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut db = Connection::open_with_flags(path, flags)?;
        db.busy_timeout(Duration::from_secs(2))?;
        db.pragma_update(None, "trusted_schema", false)?;

        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let app_id: i32 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
        let version: u32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let context = format!("RichBrowser.VaultKey.v2/{}", scope.0);
        let raw_key = if (app_id, version) == (0, 0) {
            let objects: u32 =
                tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
            if objects != 0 {
                return Err(StoreError::Invalid);
            }
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "application_id", APP_ID)?;
            tx.pragma_update(None, "user_version", 2)?;
            let mut raw = Zeroizing::new(vec![0_u8; 32]);
            rand::SystemRandom::new()
                .fill(&mut raw)
                .map_err(|_| StoreError::Protection)?;
            let wrapped = dpapi::seal(&raw, context.as_bytes())?;
            tx.execute(
                "INSERT INTO vault_scope(id,wrapped) VALUES (1,?1)",
                [wrapped],
            )?;
            raw
        } else if (app_id, version) == (APP_ID, 2) {
            let wrapped: Vec<u8> = tx.query_row(
                "SELECT wrapped FROM vault_scope WHERE id=1 AND length(wrapped) BETWEEN 1 AND 8192",
                [],
                |row| row.get(0),
            )?;
            dpapi::unseal(&wrapped, context.as_bytes()).map_err(|_| StoreError::Scope)?
        } else {
            // No in-place upgrade: the prototype stored cleartext metadata.
            return Err(StoreError::Invalid);
        };
        let cipher = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &raw_key)
                .map_err(|_| StoreError::Protection)?,
        );
        tx.commit()?;
        Ok(Self { db, scope, cipher })
    }

    /// Whose records these are, for an approval that covers all of them.
    pub fn identity(&self) -> &StoreIdentity {
        &self.scope
    }

    /// Tells one state of the stored records from another without opening
    /// any of them.
    pub fn digest(&self) -> Result<[u8; 32], StoreError> {
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        let mut statement = self
            .db
            .prepare("SELECT id,metadata,sealed FROM saved_passwords ORDER BY id")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            for column in 0..3 {
                let bytes = row
                    .get_ref(column)?
                    .as_blob()
                    .map_err(|_| StoreError::Invalid)?;
                hash.update(&(bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
        }
        hash.finish()
            .as_ref()
            .try_into()
            .map_err(|_| StoreError::Protection)
    }

    /// Every record in the order of the list, each password still sealed.
    pub(super) fn sealed_records(&self) -> Result<Vec<SealedRecord>, StoreError> {
        let mut sealed = HashMap::new();
        let rows = scan(&self.db, &self.cipher, |key, secret| {
            sealed.insert(key.clone(), secret.to_vec());
            Ok(())
        })?;
        rows.into_iter()
            .map(|(key, (_, note))| {
                let secret = sealed.remove(&key).ok_or(StoreError::Invalid)?;
                Ok((key, note, secret))
            })
            .collect()
    }

    /// One clear password. Only for a caller that holds an approval for it.
    pub(super) fn open_secret(
        &self,
        key: &PasswordKey,
        sealed: &[u8],
    ) -> Result<Zeroizing<String>, StoreError> {
        let bytes = dpapi::unseal(sealed, &self.scope.entropy(key))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| StoreError::Protection)?;
        if text.is_empty()
            || text.len() > super::record::MAX_PASSWORD_BYTES
            || text.chars().any(char::is_control)
        {
            return Err(StoreError::Protection);
        }
        Ok(Zeroizing::new(text.to_owned()))
    }

    /// Display metadata and native-only revisions from one authenticated scan.
    pub fn settings_entries(&self) -> Result<Vec<(PasswordMetadata, EntryRevision)>, StoreError> {
        Ok(scan(&self.db, &self.cipher, |_, _| Ok(()))?
            .into_iter()
            .map(|(key, (id, note))| {
                let revision = EntryRevision {
                    scope: self.scope.clone(),
                    key: key.clone(),
                    id,
                };
                (PasswordMetadata { key, note }, revision)
            })
            .collect())
    }

    /// The native caller moves its chosen operation into the Hello request.
    /// No replacement password or edit payload is kept in the permit.
    pub fn confirm_change(
        &mut self,
        permit: super::VerifiedChange,
        note: &str,
        replacement: Option<String>,
    ) -> Result<(), StoreError> {
        let replacement = replacement.map(Zeroizing::new);
        let (revision, action) = permit.consume(&self.scope).ok_or(StoreError::Scope)?;
        match action {
            super::ChangeAction::Edit => self.edit_entry(revision, note, replacement),
            super::ChangeAction::Delete if note.is_empty() && replacement.is_none() => {
                self.delete_entry(revision)
            }
            _ => Err(StoreError::Invalid),
        }
    }

    /// Lists display metadata without decrypting credentials.
    pub fn list(&self, query: &str) -> Result<Vec<PasswordMetadata>, StoreError> {
        if query.len() > MAX_QUERY_BYTES {
            return Err(StoreError::Invalid);
        }
        let query = query.trim().to_lowercase();
        Ok(scan(&self.db, &self.cipher, |_, _| Ok(()))?
            .into_iter()
            .filter_map(|(key, (_, note))| {
                let matches = [
                    key.origin().as_str(),
                    key.username(),
                    note.as_deref().unwrap_or(""),
                ]
                .into_iter()
                .any(|field| field.to_lowercase().contains(&query));
                matches.then_some(PasswordMetadata { key, note })
            })
            .collect())
    }

    /// Lists only account identities for an already verified site. This does
    /// not authorize filling a document or decrypt any password.
    pub fn accounts_for_origin(
        &self,
        origin: &super::SiteOrigin,
    ) -> Result<Vec<PasswordKey>, StoreError> {
        Ok(self
            .fill_candidates(origin)?
            .into_iter()
            .map(|row| row.key)
            .collect())
    }

    /// Take one snapshot before showing the chooser. A later selection must
    /// consume the original revision, never resolve the login a second time.
    /// The caller still owns native profile, top document and gesture checks.
    pub fn fill_candidates(
        &self,
        origin: &super::SiteOrigin,
    ) -> Result<Vec<EntryRevision>, StoreError> {
        Ok(scan(&self.db, &self.cipher, |_, _| Ok(()))?
            .into_iter()
            .filter(|(key, _)| key.origin() == origin)
            .map(|(key, (id, _))| EntryRevision {
                scope: self.scope.clone(),
                key,
                id,
            })
            .collect())
    }

    /// Capture display metadata and its write precondition in one read.
    pub fn edit_snapshot(
        &self,
        key: &PasswordKey,
    ) -> Result<(PasswordMetadata, EntryRevision), StoreError> {
        let (id, note) = scan(&self.db, &self.cipher, |_, _| Ok(()))?
            .remove(key)
            .ok_or(StoreError::Missing)?;
        Ok((
            PasswordMetadata {
                key: key.clone(),
                note,
            },
            EntryRevision {
                scope: self.scope.clone(),
                key: key.clone(),
                id,
            },
        ))
    }

    /// Keep the existing DPAPI ciphertext on note-only edits. Never reveal
    /// the saved password to the editor or silently recreate a missing row.
    pub fn edit_entry(
        &mut self,
        revision: EntryRevision,
        note: &str,
        replacement: Option<Zeroizing<String>>,
    ) -> Result<(), StoreError> {
        if !super::record::valid_note(note) {
            return Err(StoreError::Invalid);
        }
        self.mutate_entry(revision, Some((note, replacement)))
    }

    /// Remove only the revision explicitly shown for confirmation.
    pub fn delete_entry(&mut self, revision: EntryRevision) -> Result<(), StoreError> {
        self.mutate_entry(revision, None)
    }

    fn mutate_entry(
        &mut self,
        revision: EntryRevision,
        edit: Option<(&str, Option<Zeroizing<String>>)>,
    ) -> Result<(), StoreError> {
        if revision.scope != self.scope {
            return Err(StoreError::Scope);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut previous = None;
        let rows = scan(&tx, &self.cipher, |key, sealed| {
            if key == &revision.key {
                previous = Some(sealed.to_vec());
            }
            Ok(())
        })?;
        let (current, _) = rows.get(&revision.key).ok_or(StoreError::Missing)?;
        if *current != revision.id {
            return Err(StoreError::Invalid);
        }
        remove(&tx, current)?;
        if let Some((note, replacement)) = edit {
            if let Some(secret) = replacement {
                let draft = Draft::new(revision.key, secret, note).ok_or(StoreError::Invalid)?;
                insert(&tx, &self.cipher, &self.scope, &draft)?;
            } else {
                insert_sealed(
                    &tx,
                    &self.cipher,
                    &revision.key,
                    Some(note),
                    previous.as_deref().ok_or(StoreError::Missing)?,
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Removes only the explicitly confirmed account in the active vault.
    pub fn delete(&mut self, key: &PasswordKey) -> Result<(), StoreError> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = scan(&tx, &self.cipher, |_, _| Ok(()))?;
        remove(&tx, &rows.get(key).ok_or(StoreError::Missing)?.0)?;
        tx.commit()?;
        Ok(())
    }

    /// Persists an explicitly approved create or update.
    pub fn save(
        &mut self,
        url: &str,
        username: &str,
        secret: Zeroizing<String>,
        note: &str,
        mode: SaveMode,
    ) -> Result<PasswordKey, StoreError> {
        let key = PasswordKey::new(url, username).ok_or(StoreError::Invalid)?;
        let draft = Draft::new(key.clone(), secret, note).ok_or(StoreError::Invalid)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = scan(&tx, &self.cipher, |_, _| Ok(()))?;
        match (mode, rows.get(&key)) {
            (SaveMode::Add, Some(_)) => return Err(StoreError::Exists),
            (SaveMode::Add, None) if rows.len() >= MAX_RECORDS as usize => {
                return Err(StoreError::Capacity)
            }
            (SaveMode::Add, None) => {}
            (SaveMode::Update, None) => return Err(StoreError::Missing),
            (SaveMode::Update, Some((id, _))) => remove(&tx, id)?,
        }
        insert(&tx, &self.cipher, &self.scope, &draft)?;
        tx.commit()?;
        Ok(key)
    }

    /// Called only after native document admission. Never retain the clear
    /// password while awaiting the user's choice, or write on dismissal.
    pub fn review_save(
        &self,
        key: PasswordKey,
        secret: Zeroizing<String>,
    ) -> Result<PendingSave, StoreError> {
        let draft = Draft::new(key, secret, "").ok_or(StoreError::Invalid)?;
        let key = draft.metadata.key;
        let expected = scan(&self.db, &self.cipher, |_, _| Ok(()))?
            .get(&key)
            .map(|row| row.0);
        let sealed = dpapi::seal(draft.secret.as_bytes(), &self.scope.entropy(&key))?;
        Ok(PendingSave {
            scope: self.scope.clone(),
            key,
            expected,
            sealed,
        })
    }

    /// [`Self::review_save`] for what a page submitted, one for each account
    /// it may belong to. Accounts that have this very password already are
    /// left out: there is nothing to ask the person.
    pub fn review_submission(
        &self,
        submitted: super::Submitted,
    ) -> Result<Vec<PendingSave>, StoreError> {
        let mut saved = Vec::new();
        scan(&self.db, &self.cipher, |candidate, sealed| {
            let meant = match &submitted.key {
                Some(key) => candidate == key,
                None => candidate.origin() == &submitted.origin,
            };
            if meant {
                saved.push((candidate.clone(), sealed.to_vec()));
            }
            Ok(())
        })?;
        saved.sort_by(|(a, _), (b, _)| a.username().cmp(b.username()));
        let mut meant = Vec::new();
        for (key, sealed) in &saved {
            let current = dpapi::unseal(sealed, &self.scope.entropy(key))?;
            if current.as_slice() != submitted.secret.as_bytes() {
                meant.push(key.clone());
            }
        }
        if saved.is_empty() {
            meant.extend(submitted.key);
        }
        meant
            .into_iter()
            .map(|key| self.review_save(key, submitted.secret.clone()))
            .collect()
    }

    /// Consume the review after explicit confirmation and a fresh native
    /// scope check. A replacement has a new row id even for the same login.
    pub fn confirm_save(&mut self, review: PendingSave) -> Result<(), StoreError> {
        if self.scope != review.scope {
            return Err(StoreError::Scope);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = scan(&tx, &self.cipher, |_, _| Ok(()))?;
        let current = rows.get(&review.key);
        if current.map(|row| row.0) != review.expected {
            return Err(StoreError::Invalid);
        }
        let note = if let Some((id, note)) = current {
            remove(&tx, id)?;
            note.as_deref()
        } else {
            if rows.len() >= MAX_RECORDS as usize {
                return Err(StoreError::Capacity);
            }
            None
        };
        insert_sealed(&tx, &self.cipher, &review.key, note, &review.sealed)?;
        tx.commit()?;
        Ok(())
    }

    /// Preview only; no import writes happen until the bound plan is committed.
    pub fn preview(&self, csv: &[u8]) -> Result<ScopedPreview, StoreError> {
        let existing = self.list("")?.into_iter().map(|m| m.key);
        let plan = prepare_csv(csv, existing).map_err(StoreError::Csv)?;
        Ok(ScopedPreview {
            scope: self.scope.clone(),
            plan,
        })
    }

    /// Adds the preview's records in one transaction. Rechecks duplicates
    /// against current data so concurrent edits cannot be overwritten.
    pub fn import(&mut self, preview: ScopedPreview) -> Result<ImportCounts, StoreError> {
        if preview.scope != self.scope {
            return Err(StoreError::Scope);
        }
        let mut result = ImportCounts {
            add: 0,
            ..preview.plan.counts()
        };
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut existing = scan(&tx, &self.cipher, |_, _| Ok(()))?
            .into_keys()
            .collect::<std::collections::HashSet<_>>();
        for draft in preview.plan.drafts {
            if !existing.insert(draft.metadata.key.clone()) {
                result.duplicate += 1;
                continue;
            }
            if existing.len() > MAX_RECORDS as usize {
                return Err(StoreError::Capacity);
            }
            insert(&tx, &self.cipher, &self.scope, &draft)?;
            result.add += 1;
        }
        tx.commit()?;
        Ok(result)
    }

    /// Approves filling only the login of a two-step sign-in. Consumes the
    /// same permit as [`Self::reveal`] and leaves the password sealed.
    pub fn confirm_login(
        &self,
        key: &PasswordKey,
        permit: super::VerifiedReveal,
    ) -> Result<(), StoreError> {
        let revision = permit
            .authorize(&self.scope, key, std::time::Instant::now())
            .ok_or(StoreError::Scope)?;
        let rows = scan(&self.db, &self.cipher, |_, _| Ok(()))?;
        if rows.get(key).ok_or(StoreError::Missing)?.0 != revision.id {
            return Err(StoreError::Invalid);
        }
        Ok(())
    }

    /// Releases the one named password only after native verification has
    /// authorized this exact profile, account and revision. This API never enumerates
    /// secrets, and the one-use permit is consumed even if the read fails.
    pub fn reveal(
        &self,
        key: &PasswordKey,
        permit: super::VerifiedReveal,
    ) -> Result<Zeroizing<String>, StoreError> {
        let revision = permit
            .authorize(&self.scope, key, std::time::Instant::now())
            .ok_or(StoreError::Scope)?;
        let mut selected = None;
        let rows = scan(&self.db, &self.cipher, |candidate, sealed| {
            if candidate == key {
                selected = Some(sealed.to_vec());
            }
            Ok(())
        })?;
        // Compare the row from the same authenticated read as the ciphertext.
        // A login can be replaced while the native prompt is on screen.
        if rows.get(key).ok_or(StoreError::Missing)?.0 != revision.id {
            return Err(StoreError::Invalid);
        }
        let blob = selected.ok_or(StoreError::Missing)?;
        self.open_secret(key, &blob)
    }
    /// Calculates local weak/reuse warnings; native only, no password
    /// reaches the response, and per-run HMAC tags are never written to disk.
    pub fn health(&self) -> Result<Vec<PasswordWarning>, StoreError> {
        let hmac_key = hmac::Key::generate(hmac::HMAC_SHA256, &rand::SystemRandom::new())
            .map_err(|_| StoreError::Protection)?;
        let mut list = Vec::new();
        let mut counts = HashMap::<[u8; 32], u32>::new();
        scan(&self.db, &self.cipher, |key, protected| {
            let bytes = dpapi::unseal(protected, &self.scope.entropy(key))?;
            let text = std::str::from_utf8(&bytes).map_err(|_| StoreError::Protection)?;
            let weak = super::strength::weak(text, key);
            let tag: [u8; 32] = hmac::sign(&hmac_key, &bytes)
                .as_ref()
                .try_into()
                .map_err(|_| StoreError::Protection)?;
            *counts.entry(tag).or_default() += 1;
            list.push((key.clone(), weak, tag));
            Ok(())
        })?;
        Ok(list
            .into_iter()
            .filter_map(|(key, weak, tag)| {
                let reused = counts.get(&tag).copied().unwrap_or_default() > 1;
                (weak || reused).then_some(PasswordWarning { key, weak, reused })
            })
            .collect())
    }
}

/// An account, its note, and its password as Windows protects it.
pub(super) type SealedRecord = (PasswordKey, Option<Box<str>>, Vec<u8>);
type RowId = [u8; aead::NONCE_LEN];
type Accounts = BTreeMap<PasswordKey, (RowId, Option<Box<str>>)>;

fn remove(db: &Connection, id: &RowId) -> Result<(), StoreError> {
    if db.execute("DELETE FROM saved_passwords WHERE id=?1", [id.as_slice()])? != 1 {
        return Err(StoreError::Missing);
    }
    Ok(())
}

fn insert(
    db: &Connection,
    cipher: &aead::LessSafeKey,
    scope: &StoreIdentity,
    draft: &Draft,
) -> Result<(), StoreError> {
    let key = &draft.metadata.key;
    let protected = dpapi::seal(draft.secret.as_bytes(), &scope.entropy(key))?;
    insert_sealed(db, cipher, key, draft.metadata.note.as_deref(), &protected)
}

fn insert_sealed(
    db: &Connection,
    cipher: &aead::LessSafeKey,
    key: &PasswordKey,
    note: Option<&str>,
    sealed: &[u8],
) -> Result<(), StoreError> {
    // Every insert (including replacement) gets fresh OS randomness. No
    // counter can be rolled back with a transaction or reused after deletion.
    let mut id = [0; aead::NONCE_LEN];
    rand::SystemRandom::new()
        .fill(&mut id)
        .map_err(|_| StoreError::Protection)?;
    // Validated fields exclude NUL. Keep the password out of the searchable payload.
    let mut metadata = Zeroizing::new(Vec::with_capacity(5200));
    metadata.extend_from_slice(key.origin().as_str().as_bytes());
    metadata.push(0);
    metadata.extend_from_slice(key.username().as_bytes());
    metadata.push(0);
    metadata.extend_from_slice(note.unwrap_or("").as_bytes());
    cipher
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(id),
            aead::Aad::from(sealed),
            &mut *metadata,
        )
        .map_err(|_| StoreError::Protection)?;
    if db.execute(
        "INSERT INTO saved_passwords(id,metadata,sealed) VALUES (?1,?2,?3)",
        params![id.as_slice(), metadata.as_slice(), sealed],
    )? != 1
    {
        return Err(StoreError::Unavailable);
    }
    Ok(())
}

/// Never use a plaintext SQL parameter or persistent search index. Mutating
/// callers hold an immediate transaction across duplicate detection and write.
fn scan(
    db: &Connection,
    cipher: &aead::LessSafeKey,
    mut visit: impl FnMut(&PasswordKey, &[u8]) -> Result<(), StoreError>,
) -> Result<Accounts, StoreError> {
    let mut accounts = Accounts::new();
    let mut statement = db.prepare("SELECT id,metadata,sealed FROM saved_passwords LIMIT ?1")?;
    let mut rows = statement.query([MAX_RECORDS + 1])?;
    while let Some(row) = rows.next()? {
        if accounts.len() >= MAX_RECORDS as usize {
            return Err(StoreError::Capacity);
        }
        let id: RowId = row.get(0)?;
        let ciphertext = row.get_ref(1)?.as_blob().map_err(|_| StoreError::Invalid)?;
        let sealed = row.get_ref(2)?.as_blob().map_err(|_| StoreError::Invalid)?;
        if !(17..=5200).contains(&ciphertext.len()) || !(1..=8192).contains(&sealed.len()) {
            return Err(StoreError::Invalid);
        }
        let mut bytes = Zeroizing::new(ciphertext.to_vec());
        let clear = cipher
            .open_in_place(
                aead::Nonce::assume_unique_for_key(id),
                aead::Aad::from(sealed),
                &mut bytes,
            )
            .map_err(|_| StoreError::Protection)?;
        let mut fields = std::str::from_utf8(clear)
            .map_err(|_| StoreError::Invalid)?
            .splitn(3, '\0');
        let origin = fields.next().ok_or(StoreError::Invalid)?;
        let login = fields.next().ok_or(StoreError::Invalid)?;
        let note = fields.next().ok_or(StoreError::Invalid)?;
        let key = PasswordKey::new(origin, login)
            .filter(|k| k.origin().as_str() == origin)
            .ok_or(StoreError::Invalid)?;
        if !super::record::valid_note(note) {
            return Err(StoreError::Invalid);
        }
        visit(&key, sealed)?;
        if accounts
            .insert(key, (id, (!note.is_empty()).then(|| note.into())))
            .is_some()
        {
            return Err(StoreError::Invalid);
        }
    }
    Ok(accounts)
}
