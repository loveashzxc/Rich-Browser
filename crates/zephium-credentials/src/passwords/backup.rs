//! A profile's records in and out of the Rich account backup.
use super::record::Draft;
use super::store::{PasswordStore, StoreError};
use super::{BackupPermit, ImportCounts, ImportPlan, PasswordKey, ScopedPreview};
use zeroize::Zeroizing;

/// One account as the backup carries it. No `Debug`: it holds a password.
pub struct BackupRecord {
    /// The site's origin.
    pub origin: String,
    /// The login, possibly empty.
    pub username: String,
    /// The clear password.
    pub password: Zeroizing<String>,
    /// The note, if any.
    pub note: Option<String>,
}

impl PasswordStore {
    /// Every record of this profile, for the backup the permit was given for.
    pub fn backup_records(&self, _permit: &BackupPermit) -> Result<Vec<BackupRecord>, StoreError> {
        self.sealed_records()?
            .into_iter()
            .map(|(key, note, sealed)| {
                Ok(BackupRecord {
                    origin: key.origin().as_str().to_owned(),
                    username: key.username().to_owned(),
                    password: self.open_secret(&key, &sealed)?,
                    note: note.map(String::from),
                })
            })
            .collect()
    }

    /// Adds a backup's records under this computer's protection. An account
    /// already saved keeps its password; a record that fails the rules of an
    /// import is counted and left out.
    pub fn restore_records(
        &mut self,
        records: Vec<BackupRecord>,
    ) -> Result<ImportCounts, StoreError> {
        let mut counts = ImportCounts::default();
        let mut drafts = Vec::with_capacity(records.len());
        for record in records {
            let note = record.note.as_deref().unwrap_or("");
            match PasswordKey::new(&record.origin, &record.username)
                .and_then(|key| Draft::new(key, record.password, note))
            {
                Some(draft) => drafts.push(draft),
                None => counts.invalid += 1,
            }
        }
        counts.add = drafts.len() as u32;
        self.import(ScopedPreview::of(
            self.identity().clone(),
            ImportPlan::of(counts, drafts),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{SaveMode, StoreIdentity};
    use super::*;

    fn vault(folder: &std::path::Path, name: &str) -> PasswordStore {
        let identity = StoreIdentity::new(name).unwrap();
        PasswordStore::open(&folder.join(format!("{name}.sqlite")), identity).unwrap()
    }

    #[test]
    fn what_goes_into_a_backup_comes_back_and_overwrites_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let mut first = vault(temp.path(), "first");
        let permit = BackupPermit::approved_for_tests([1; 16]);
        for (site, user, secret, note) in [
            (
                "https://atlas.example",
                "anna",
                "one, \"two\"",
                "line\nline",
            ),
            ("https://folio.example:8443", "", "three", ""),
        ] {
            let secret = Zeroizing::new(secret.to_owned());
            first.save(site, user, secret, note, SaveMode::Add).unwrap();
        }
        let records = first.backup_records(&permit).unwrap();
        assert_eq!(records.len(), 2);

        let mut second = vault(temp.path(), "second");
        let kept = Zeroizing::new("kept".to_owned());
        second
            .save("https://atlas.example", "anna", kept, "", SaveMode::Add)
            .unwrap();
        let mut records = records;
        records.push(BackupRecord {
            origin: "file:///c:/secrets".into(),
            username: "x".into(),
            password: Zeroizing::new("y".into()),
            note: None,
        });
        let counts = second.restore_records(records).unwrap();
        assert_eq!((counts.add, counts.duplicate, counts.invalid), (1, 1, 1));
        let after = second.backup_records(&permit).unwrap();
        let secrets: Vec<_> = after
            .iter()
            .map(|r| (r.origin.as_str(), r.password.as_str()))
            .collect();
        assert_eq!(
            secrets,
            [
                ("https://atlas.example", "kept"),
                ("https://folio.example:8443", "three")
            ]
        );
    }

    #[test]
    fn a_kept_permission_opens_only_its_own_backup() {
        let sealed = BackupPermit::approved_for_tests([7; 16]).sealed().unwrap();
        assert!(BackupPermit::unseal(&sealed, [7; 16]).is_some());
        assert!(BackupPermit::unseal(&sealed, [8; 16]).is_none());
        let mut altered = sealed.clone();
        *altered.last_mut().unwrap() ^= 1;
        assert!(BackupPermit::unseal(&altered, [7; 16]).is_none());
    }

    #[test]
    fn the_digest_follows_the_records_without_opening_them() {
        let temp = tempfile::tempdir().unwrap();
        let mut vault = vault(temp.path(), "digest");
        let empty = vault.digest().unwrap();
        let one = Zeroizing::new("one".to_owned());
        vault
            .save("https://atlas.example", "anna", one, "", SaveMode::Add)
            .unwrap();
        let saved = vault.digest().unwrap();
        assert_ne!(saved, empty);
        assert_eq!(vault.digest().unwrap(), saved);
        let two = Zeroizing::new("two".to_owned());
        vault
            .save("https://atlas.example", "anna", two, "", SaveMode::Update)
            .unwrap();
        assert_ne!(vault.digest().unwrap(), saved);
    }
}
