//! A profile's records as the CSV Chrome reads and writes.
use super::store::{PasswordStore, StoreError};
use super::{PasswordKey, VerifiedExport};
use zeroize::Zeroizing;

const HEADER: &str = "name,url,username,password,note\n";

impl PasswordStore {
    /// Every record of this profile as clear text, and how many there are.
    /// Consumes a fresh approval given for exactly this. The buffer is made
    /// large enough at once, so that growing leaves no copy behind.
    pub fn export(&self, permit: VerifiedExport) -> Result<(Zeroizing<Vec<u8>>, u32), StoreError> {
        if !permit.authorize(self.identity(), std::time::Instant::now()) {
            return Err(StoreError::Scope);
        }
        let records = self.sealed_records()?;
        // Quoting at most doubles a cell; what is sealed is never the shorter.
        let room = records.iter().map(|(key, note, sealed)| {
            let name = 2 * key.origin().as_str().len() + key.username().len();
            2 * (name + note.as_deref().map_or(0, str::len) + sealed.len()) + 16
        });
        let room = HEADER.len() + room.sum::<usize>();
        let mut csv = Zeroizing::new(Vec::with_capacity(room));
        csv.extend_from_slice(HEADER.as_bytes());
        for (key, note, sealed) in &records {
            let secret = self.open_secret(key, sealed)?;
            row(&mut csv, key, &secret, note.as_deref().unwrap_or(""));
        }
        debug_assert!(csv.len() <= room);
        Ok((csv, records.len() as u32))
    }
}

fn row(csv: &mut Vec<u8>, key: &PasswordKey, secret: &str, note: &str) {
    let origin = key.origin().as_str();
    cell(csv, origin.trim_start_matches("https://"));
    csv.push(b',');
    csv.extend_from_slice(origin.as_bytes());
    csv.push(b'/');
    for text in [key.username(), secret, note] {
        csv.push(b',');
        cell(csv, text);
    }
    csv.push(b'\n');
}

fn cell(csv: &mut Vec<u8>, text: &str) {
    // Some readers trim a bare cell.
    if !text.contains([',', '"', '\r', '\n']) && text.trim() == text {
        csv.extend_from_slice(text.as_bytes());
        return;
    }
    csv.push(b'"');
    for byte in text.bytes() {
        if byte == b'"' {
            csv.push(b'"');
        }
        csv.push(byte);
    }
    csv.push(b'"');
}

#[cfg(test)]
mod tests {
    use super::super::{ImportCounts, SaveMode, StoreIdentity};
    use super::*;
    use std::time::{Duration, Instant};

    /// Invented. Site, username, password, note.
    const RECORDS: [[&str; 4]; 6] = [
        ["https://atlas.example", "", "only-a-password", ""],
        [
            "https://atlas.example",
            "анна@пример.example",
            "Пароль, с \"кавычками\"",
            "первая строка\nвторая\r\nтретья, \"всё\"",
        ],
        ["https://atlas.example:8443", "a,b", "\"", "\n"],
        [
            "https://folio.example",
            " spaced ",
            " ends with a space ",
            "\t",
        ],
        ["https://folio.example", "=1+1", "=cmd|'/c calc'!A1", "-2"],
        ["https://xn--e1afmkfd.example", "plain", "plain", "plain"],
    ];

    fn vault(folder: &std::path::Path, name: &str) -> PasswordStore {
        let identity = StoreIdentity::new(name).unwrap();
        PasswordStore::open(&folder.join(format!("{name}.sqlite")), identity).unwrap()
    }

    fn export(vault: &PasswordStore) -> (Zeroizing<Vec<u8>>, u32) {
        let permit = VerifiedExport::given(vault.identity().clone(), Instant::now());
        vault.export(permit).unwrap()
    }

    #[test]
    fn what_is_exported_comes_back_the_same_into_a_clean_profile() {
        let temp = tempfile::tempdir().unwrap();
        let mut first = vault(temp.path(), "first");
        assert_eq!(export(&first).0.as_slice(), HEADER.as_bytes());
        for [site, username, secret, note] in RECORDS {
            let secret = Zeroizing::new(secret.to_owned());
            first
                .save(site, username, secret, note, SaveMode::Add)
                .unwrap();
        }
        let (csv, count) = export(&first);
        assert_eq!(count, 6);
        let text = std::str::from_utf8(&csv).unwrap();
        assert!(text.starts_with(
            "name,url,username,password,note\natlas.example,https://atlas.example/,,only-a-password,\n"
        ));
        assert!(text.contains("atlas.example,https://atlas.example/,анна@пример.example,\"Пароль, с \"\"кавычками\"\"\",\"первая строка\nвторая\r\nтретья, \"\"всё\"\"\"\n"));

        let mut second = vault(temp.path(), "second");
        let preview = second.preview(&csv).unwrap();
        let all = ImportCounts {
            add: 6,
            ..Default::default()
        };
        assert_eq!(preview.counts(), all);
        assert_eq!(second.import(preview).unwrap(), all);
        // The same bytes again: the same sites, names, passwords and notes.
        assert!(export(&second).0.as_slice() == csv.as_slice());

        // Another import adds nothing and overwrites nothing.
        let other = text.replace("only-a-password", "another");
        let preview = second.preview(other.as_bytes()).unwrap();
        let none = ImportCounts {
            duplicate: 6,
            ..Default::default()
        };
        assert_eq!(preview.counts(), none);
        assert_eq!(second.import(preview).unwrap(), none);
        assert!(export(&second).0.as_slice() == csv.as_slice());
    }

    #[test]
    fn an_approval_exports_only_its_own_profile_and_only_soon() {
        let temp = tempfile::tempdir().unwrap();
        let vault = vault(temp.path(), "first");
        let other = StoreIdentity::new("second").unwrap();
        let now = Instant::now();
        let late = now.checked_sub(Duration::from_secs(21)).unwrap();
        for permit in [
            VerifiedExport::given(other, now),
            VerifiedExport::given(vault.identity().clone(), late),
        ] {
            assert_eq!(vault.export(permit).err(), Some(StoreError::Scope));
        }
    }

    #[test]
    fn the_largest_records_fit_the_cells_and_rows_of_an_import() {
        let temp = tempfile::tempdir().unwrap();
        let mut first = vault(temp.path(), "first");
        // Nothing but quotes doubles every cell of the file.
        let (name, secret, note) = ("\"".repeat(512), "\"".repeat(2048), "\"".repeat(4096));
        for port in 1000..1003 {
            let site = format!("https://atlas.example:{port}");
            let secret = Zeroizing::new(secret.clone());
            first
                .save(&site, &name, secret, &note, SaveMode::Add)
                .unwrap();
        }
        let (csv, _) = export(&first);
        let preview = vault(temp.path(), "second").preview(&csv).unwrap();
        assert_eq!(preview.counts().add, 3);
    }
}
