//! Dedicated vault lease. Accept only numeric profile identities and fixed file names.
use super::{
    identity, known_profile, native, security, NativeApplication, NativeStorageAnchor, Root,
};
use crate::{PrivateEntryName, PrivateFsError};
use std::path::Path;

/// A separate, process-exclusive vault directory. No generic namespace access.
pub struct NativePasswordStorage(NativeStorageAnchor);

fn names(profile: [u8; 16]) -> [String; 5] {
    let base = format!("profile-{:032x}.sqlite", u128::from_be_bytes(profile));
    ["-wal", "-shm", "-journal", "", "-retired"].map(|suffix| format!("{base}{suffix}"))
}

impl NativePasswordStorage {
    /// Resolve only the product or development identity via the OS KnownFolder.
    pub fn prepare(application: NativeApplication) -> Result<Self, PrivateFsError> {
        if !matches!(
            application,
            NativeApplication::Product | NativeApplication::Development
        ) {
            return Err(PrivateFsError::Unsafe);
        }
        Self::open(&known_profile()?, application)
    }

    /// The caller can supply a disposable parent only in the debug campaign.
    #[cfg(all(debug_assertions, feature = "windows-namespace-validation"))]
    #[doc(hidden)]
    pub fn fixture(profile: &Path) -> Result<Self, PrivateFsError> {
        Self::open(profile, NativeApplication::FilesIntegrationQa)
    }

    fn open(profile: &Path, app: NativeApplication) -> Result<Self, PrivateFsError> {
        NativeStorageAnchor::prepare_under_impl_inner(
            profile,
            Root::Passwords(app),
            None,
            false,
            false,
        )
        .map(Self)
    }

    fn entry(name: &str) -> Result<PrivateEntryName, PrivateFsError> {
        PrivateEntryName::new(name).map_err(|_| PrivateFsError::Unsafe)
    }

    fn exists(&self, name: &str) -> Result<bool, PrivateFsError> {
        match self.0.hold_file(&Self::entry(name)?) {
            Ok(_) => Ok(true),
            Err(PrivateFsError::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Disallow reuse even if only a sidecar or pending removal survived.
    pub fn has_artifacts(&self, profile: [u8; 16]) -> Result<bool, PrivateFsError> {
        for name in names(profile) {
            if self.exists(&name)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The caller must close SQLite inside the operation, before revalidation.
    pub fn with_database<T>(
        &self,
        profile: [u8; 16],
        operation: impl FnOnce(&Path) -> T,
    ) -> Result<T, PrivateFsError> {
        let [wal, shm, journal, database, retired] = names(profile);
        let clean = || {
            for name in [&retired, &wal, &shm, &journal] {
                if self.exists(name)? {
                    return Err(PrivateFsError::Unsafe);
                }
            }
            Ok(())
        };
        clean()?;
        let name = Self::entry(&database)?;
        let file = match self.0.hold_file(&name) {
            Ok(held) => held,
            Err(PrivateFsError::NotFound) => self.0.create_file(&name)?,
            Err(e) => return Err(e),
        };
        file.verify(&self.0)?;
        let result = operation(&self.0.directory().join(database));
        file.verify(&self.0)?;
        clean()?;
        self.0.sync()?;
        Ok(result)
    }

    /// Only a live deletion request can create the protected removal marker.
    pub fn authorize_removal(&self, profile: [u8; 16]) -> Result<(), PrivateFsError> {
        let [wal, shm, journal, database, retired] = names(profile);
        let mut present = false;
        for name in [&wal, &shm, &journal, &database] {
            present |= self.exists(name)?;
        }
        if present && !self.exists(&retired)? {
            let marker = self.0.create_file(&Self::entry(&retired)?)?;
            marker.verify(&self.0)?;
        }
        self.0.sync()
    }

    /// A replayed ordinary deletion journal alone cannot erase a vault.
    /// Hold every victim by handle and validate the full set before unlinking.
    pub fn purge(&self, profile: [u8; 16]) -> Result<(), PrivateFsError> {
        self.0.verify()?;
        let files = names(profile);
        if !self.exists(&files[4])? {
            return if self.has_artifacts(profile)? {
                Err(PrivateFsError::Unsafe)
            } else {
                Ok(())
            };
        }
        let parent = &self
            .0
            .directories
            .last()
            .ok_or(PrivateFsError::Unsafe)?
            .file;
        let mut held = Vec::new();
        for name in &files {
            let file = match native::open(
                parent,
                name,
                Some(false),
                native::READ | 0x0001_0000,
                0,
                native::OPEN,
                None,
            ) {
                Ok(file) => file,
                Err(PrivateFsError::NotFound) if name != &files[4] => continue,
                Err(e) => return Err(e),
            };
            native::exact_name(&file, name)?;
            identity(&file, Some(false))?;
            security::native_storage::verify_inherited(&file, false)?;
            held.push((name, file));
        }
        self.0.verify()?;
        for (name, file) in held {
            native::delete(&file)?;
            drop(file);
            if !super::super::relative_name_is_absent(parent, name) {
                return Err(PrivateFsError::IdentityAmbiguous);
            }
            self.0.sync()?;
        }
        Ok(())
    }
}
