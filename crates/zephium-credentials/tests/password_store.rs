#![cfg(windows)]
//! Local database qualification; uses only synthetic input and a fresh temp directory.
use zephium_credentials::passwords::{PasswordStore, SaveMode, StoreError, StoreIdentity};
use zeroize::Zeroizing;

const SYNTHETIC_PROOF: &str = "RICH-TEST-MARKER-NOT-A-REAL-PASSWORD-a90bde7d!";

fn with_store(f: impl FnOnce(&std::path::Path, PasswordStore)) {
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("test-only.sqlite");
    let store = PasswordStore::open(
        &database,
        StoreIdentity::new("mock-windows-test-profile").unwrap(),
    )
    .unwrap();
    f(&database, store);
}

fn raw(value: &str) -> Zeroizing<String> {
    Zeroizing::new(value.to_owned())
}

#[test]
fn edits_preserve_protected_data_and_refuse_stale_deletion() {
    with_store(|path, mut db| {
        let key = db
            .save(
                "https://note.example",
                "account",
                raw(SYNTHETIC_PROOF),
                "original",
                SaveMode::Add,
            )
            .unwrap();
        let sealed = || {
            rusqlite::Connection::open(path)
                .unwrap()
                .query_row("SELECT sealed FROM saved_passwords", [], |row| {
                    row.get::<_, Vec<u8>>(0)
                })
                .unwrap()
        };
        let before = sealed();
        let (_, deletion) = db.edit_snapshot(&key).unwrap();
        let (_, edit) = db.edit_snapshot(&key).unwrap();
        db.edit_entry(edit, "updated", None).unwrap();
        assert!(before == sealed());
        assert_eq!(db.delete_entry(deletion), Err(StoreError::Invalid));
        let (view, invalid) = db.edit_snapshot(&key).unwrap();
        assert_eq!(view.note.as_deref(), Some("updated"));
        assert_eq!(
            db.edit_entry(invalid, "bad", Some(raw(""))),
            Err(StoreError::Invalid)
        );
        let (view, edit) = db.edit_snapshot(&key).unwrap();
        assert_eq!(view.note.as_deref(), Some("updated"));
        db.edit_entry(edit, "", Some(raw("short"))).unwrap();
        assert!(before != sealed());
        assert!(db.health().unwrap()[0].weak);
        let (view, deletion) = db.edit_snapshot(&key).unwrap();
        assert!(view.note.is_none());
        db.delete_entry(deletion).unwrap();
        assert!(db.list("").unwrap().is_empty());
    });
}

#[test]
fn review_requires_confirmation_and_preserves_a_newer_edit() {
    use zephium_credentials::passwords::PasswordKey;
    with_store(|path, db| {
        let url = "https://review.example/";
        let key = PasswordKey::new(url, "fixture").unwrap();
        let cancelled = db.review_save(key.clone(), raw(SYNTHETIC_PROOF)).unwrap();
        assert_eq!(cancelled.mode(), SaveMode::Add);
        drop(cancelled);
        assert!(db.list("").unwrap().is_empty());
        let add = db.review_save(key.clone(), raw(SYNTHETIC_PROOF)).unwrap();
        assert_eq!(add.key(), &key);
        let stale_add = db.review_save(key.clone(), raw("older")).unwrap();
        drop(db);
        let mut db = PasswordStore::open(
            path,
            StoreIdentity::new("mock-windows-test-profile").unwrap(),
        )
        .unwrap();
        db.confirm_save(add).unwrap();
        assert_eq!(db.confirm_save(stale_add), Err(StoreError::Invalid));
        let stale = db.review_save(key.clone(), raw("outdated")).unwrap();
        assert_eq!(stale.mode(), SaveMode::Update);
        db.save(
            url,
            "fixture",
            raw("edited"),
            "keep this note",
            SaveMode::Update,
        )
        .unwrap();
        assert_eq!(db.confirm_save(stale), Err(StoreError::Invalid));
        let update = db.review_save(key.clone(), raw(SYNTHETIC_PROOF)).unwrap();
        db.confirm_save(update).unwrap();
        assert_eq!(
            db.list("").unwrap()[0].note.as_deref(),
            Some("keep this note")
        );
        let foreign = db.review_save(key, raw("foreign")).unwrap();
        let mut other = PasswordStore::open(
            &path.with_file_name("other.sqlite"),
            StoreIdentity::new("other").unwrap(),
        )
        .unwrap();
        assert_eq!(other.confirm_save(foreign), Err(StoreError::Scope));
        assert!(other.list("").unwrap().is_empty());
    });
}

#[test]
fn saves_metadata_separately_and_keeps_plaintext_out_of_database() {
    with_store(|path, mut store| {
        let saved = store
            .save(
                "https://atlas.example/signin",
                "demo",
                raw(SYNTHETIC_PROOF),
                "synthetic note",
                SaveMode::Add,
            )
            .unwrap();
        assert_eq!(saved.origin().as_str(), "https://atlas.example");
        let listed = store.list("note").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].note.as_deref(), Some("synthetic note"));
        assert!(!format!("{listed:?}").contains(SYNTHETIC_PROOF));
        assert!(!std::fs::read(path)
            .unwrap()
            .windows(SYNTHETIC_PROOF.len())
            .any(|part| part == SYNTHETIC_PROOF.as_bytes()));
        assert!(store.list(SYNTHETIC_PROOF).unwrap().is_empty());
    });
}

#[test]
fn add_and_update_are_distinct_and_exact_profile_namespace_is_enforced() {
    with_store(|path, mut store| {
        assert!(matches!(
            store.save(
                "https://atlas.example/",
                "demo",
                raw("synthetic-1"),
                "",
                SaveMode::Update
            ),
            Err(StoreError::Missing)
        ));
        store
            .save(
                "https://atlas.example/",
                "demo",
                raw("synthetic-1"),
                "first",
                SaveMode::Add,
            )
            .unwrap();
        assert!(matches!(
            store.save(
                "https://atlas.example/",
                "demo",
                raw("synthetic-2"),
                "second",
                SaveMode::Add
            ),
            Err(StoreError::Exists)
        ));
        assert_eq!(store.list("").unwrap()[0].note.as_deref(), Some("first"));
        store
            .save(
                "https://atlas.example:443/else",
                "demo",
                raw("synthetic-2"),
                "second",
                SaveMode::Update,
            )
            .unwrap();
        assert_eq!(store.list("").unwrap()[0].note.as_deref(), Some("second"));
        drop(store);
        assert!(matches!(
            PasswordStore::open(path, StoreIdentity::new("other-synthetic").unwrap()),
            Err(StoreError::Scope)
        ));
    });
}

#[test]
fn dropping_preview_writes_nothing_and_a_stale_preview_never_overwrites() {
    with_store(|_, mut store| {
        let data =
            b"url,username,password,note\nhttps://atlas.example/,demo,synthetic-import,from CSV\n";
        drop(store.preview(data).unwrap());
        assert!(store.list("").unwrap().is_empty());
        let next = store.preview(data).unwrap();
        store
            .save(
                "https://atlas.example",
                "demo",
                raw("synthetic-native"),
                "newer",
                SaveMode::Add,
            )
            .unwrap();
        let result = store.import(next).unwrap();
        assert_eq!(result.add, 0);
        assert_eq!(result.duplicate, 1);
        assert_eq!(store.list("").unwrap()[0].note.as_deref(), Some("newer"));
    });
}

#[test]
fn preview_from_one_profile_cannot_commit_into_another() {
    with_store(|path, store| {
        let preview = store
            .preview(b"url,username,password\nhttps://atlas.example/,demo,synthetic-1\n")
            .unwrap();
        let other_path = path.with_file_name("other-test-only.sqlite");
        let mut other =
            PasswordStore::open(&other_path, StoreIdentity::new("other-synthetic").unwrap())
                .unwrap();
        assert!(matches!(other.import(preview), Err(StoreError::Scope)));
        assert!(other.list("").unwrap().is_empty());
    });
}

#[test]
fn weaker_and_reused_passwords_warn_without_revealing_secrets() {
    with_store(|_, mut store| {
        for (domain, credential) in [
            ("https://atlas.example", "short-test"),
            ("https://folio.example", SYNTHETIC_PROOF),
            ("https://nimbus.example", SYNTHETIC_PROOF),
        ] {
            store
                .save(domain, "demo", raw(credential), "", SaveMode::Add)
                .unwrap();
        }
        let warnings = store.health().unwrap();
        assert_eq!(warnings.iter().filter(|w| w.weak).count(), 1);
        assert_eq!(warnings.iter().filter(|w| w.reused).count(), 2);
        assert!(!format!("{warnings:?}").contains(SYNTHETIC_PROOF));
    });
}

#[test]
fn picker_and_deletion_use_exact_origin_and_case_sensitive_account() {
    with_store(|path, mut store| {
        let mut keys = Vec::new();
        for (url, login) in [
            ("https://atlas.example:443/a", "Demo"),
            ("https://atlas.example/b", "demo"),
            ("https://atlas.example:8443", "Demo"),
            ("https://sub.atlas.example", "Demo"),
        ] {
            keys.push(
                store
                    .save(
                        url,
                        login,
                        raw(SYNTHETIC_PROOF),
                        "atlas.example",
                        SaveMode::Add,
                    )
                    .unwrap(),
            );
        }
        let origin = keys[0].origin().clone();
        assert_eq!(store.accounts_for_origin(&origin).unwrap(), keys[..2]);
        let candidates = store.fill_candidates(&origin).unwrap();
        assert_eq!(
            candidates
                .iter()
                .map(|row| row.account())
                .collect::<Vec<_>>(),
            [&keys[0], &keys[1]]
        );
        store.delete(&keys[0]).unwrap();
        assert_eq!(store.delete(&keys[0]), Err(StoreError::Missing));
        drop(store);
        let reopened = PasswordStore::open(
            path,
            StoreIdentity::new("mock-windows-test-profile").unwrap(),
        )
        .unwrap();
        assert_eq!(reopened.accounts_for_origin(&origin).unwrap(), keys[1..2]);
        assert_eq!(reopened.list("").unwrap().len(), 3);
        for key in &keys[2..] {
            assert_eq!(
                reopened.accounts_for_origin(key.origin()).unwrap(),
                std::slice::from_ref(key)
            );
        }
    });
}

#[test]
fn encrypted_fields_never_reach_sqlite_even_during_update_and_import() {
    with_store(|path, mut store| {
        let db = rusqlite::Connection::open(path).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        drop(store);
        let scope = StoreIdentity::new("mock-windows-test-profile").unwrap();
        store = PasswordStore::open(path, scope.clone()).unwrap();
        let url = "https://vault-marker-7401.example";
        let login = "user-marker-589";
        store
            .save(
                url,
                login,
                raw(SYNTHETIC_PROOF),
                "note-marker-843",
                SaveMode::Add,
            )
            .unwrap();
        store
            .save(
                url,
                login,
                raw("changed-password-841"),
                "note-marker-044",
                SaveMode::Update,
            )
            .unwrap();
        let plan=store.preview(b"url,username,password,note\nhttps://csv-marker-384.example,csv-login-467,csv-secret-239,csv-note-104\n").unwrap();
        assert_eq!(store.import(plan).unwrap().add, 1);
        let check = || {
            for entry in std::fs::read_dir(path.parent().unwrap()).unwrap() {
                let bytes = std::fs::read(entry.unwrap().path()).unwrap();
                for marker in [
                    url,
                    login,
                    SYNTHETIC_PROOF,
                    "note-marker-843",
                    "changed-password-841",
                    "note-marker-044",
                    "csv-marker-384",
                    "csv-login-467",
                    "csv-secret-239",
                    "csv-note-104",
                ] {
                    assert!(
                        !bytes
                            .windows(marker.len())
                            .any(|part| part == marker.as_bytes()),
                        "plaintext in SQLite files"
                    );
                }
            }
        };
        assert!(path.with_file_name("test-only.sqlite-wal").exists());
        check();
        drop(store);
        drop(db);
        check();
        let reopened = PasswordStore::open(path, scope).unwrap();
        assert_eq!(
            reopened.list("NOTE-MARKER-044").unwrap()[0].key.username(),
            login
        );
        assert_eq!(reopened.list("csv-login-467").unwrap().len(), 1);
        assert_eq!(reopened.list("vault-marker").unwrap().len(), 1);
        assert!(reopened.list("changed-password").unwrap().is_empty());
    });
}

#[test]
fn encrypted_format_refuses_plaintext_prototype_without_rewriting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.sqlite");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "PRAGMA application_id=0x52425057; PRAGMA user_version=1;
        CREATE TABLE vault_scope(id INTEGER PRIMARY KEY,scope TEXT);
        INSERT INTO vault_scope VALUES(1,'old');
        CREATE TABLE saved_passwords(origin TEXT, username TEXT, note TEXT, sealed BLOB);",
    )
    .unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(
        PasswordStore::open(&path, StoreIdentity::new("old").unwrap()),
        Err(StoreError::Invalid)
    ));
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn encrypted_metadata_and_password_must_belong_to_same_record() {
    with_store(|path, mut store| {
        for name in ["one", "two"] {
            store
                .save(
                    "https://synthetic.example",
                    name,
                    raw(SYNTHETIC_PROOF),
                    "",
                    SaveMode::Add,
                )
                .unwrap();
        }
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute("UPDATE saved_passwords SET sealed=(SELECT sealed FROM saved_passwords ORDER BY id LIMIT 1) WHERE id=(SELECT max(id) FROM saved_passwords)",[]).unwrap();
        assert!(matches!(store.list(""), Err(StoreError::Protection)));
        assert!(matches!(store.health(), Err(StoreError::Protection)));
    });
}
