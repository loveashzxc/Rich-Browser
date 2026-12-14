use super::*;
use std::fs;

struct Fixture {
    _scratch: tempfile::TempDir,
    storage: PathBuf,
    files: PathBuf,
    grant: WorkFileGrant,
}
impl Fixture {
    fn new() -> Self {
        let scratch = tempfile::Builder::new()
            .prefix("work-recovery-fixture-")
            .tempdir_in("/private/tmp")
            .unwrap();
        let root = scratch.path().canonicalize().unwrap();
        let storage = root.join("application");
        let files = root.join("files");
        fs::create_dir(&storage).unwrap();
        fs::create_dir(&files).unwrap();
        let grant = WorkFileGrant {
            roots: vec![files.clone()],
            written: vec![files.clone()],
        };
        Self {
            _scratch: scratch,
            storage,
            files,
            grant,
        }
    }
    fn receipt(&self, text: &str) -> journal::Receipt {
        journal::Receipt {
            version: 1,
            id: recovery_id(),
            path: self.files.join("note.txt"),
            digest: digest(text.as_bytes()),
            bytes: text.len(),
            step: "inert-step".into(),
            destination: None,
        }
    }
}
#[test]
fn discovery_does_not_create_storage_and_filters_profile_and_grants() {
    let fixture = Fixture::new();
    assert!(recoveries_at(&fixture.storage, &fixture.grant, "profile-a")
        .unwrap()
        .is_empty());
    assert!(!fixture.storage.join(".zephium-work-recovery").exists());
    let journal = journal::Journal::open(&fixture.storage, "profile-a", true)
        .unwrap()
        .unwrap();
    let record = journal.prepare(fixture.receipt("saved"), b"saved").unwrap();
    let id = record.receipt.id.clone();
    drop(record);
    drop(journal);
    assert!(recoveries_at(&fixture.storage, &fixture.grant, "profile-b")
        .unwrap()
        .is_empty());
    assert!(
        recoveries_at(&fixture.storage, &WorkFileGrant::default(), "profile-a")
            .unwrap()
            .is_empty()
    );
    let rows = recoveries_at(&fixture.storage, &fixture.grant, "profile-a").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert!(!rows[0].confirmed);
}
#[test]
fn durable_prepared_and_acknowledged_receipts_survive_reopen_without_replay() {
    let fixture = Fixture::new();
    fs::write(fixture.files.join("note.txt"), "source remains").unwrap();
    let journal = journal::Journal::open(&fixture.storage, "profile", true)
        .unwrap()
        .unwrap();
    let record = journal
        .prepare(fixture.receipt("saved copy"), b"saved copy")
        .unwrap();
    let id = record.receipt.id.clone();
    drop(record);
    drop(journal);
    let journal = journal::Journal::open(&fixture.storage, "profile", false)
        .unwrap()
        .unwrap();
    let record = journal.records().unwrap().pop().unwrap();
    assert_eq!(record.receipt.id, id);
    assert_eq!(record.saved().unwrap(), "saved copy");
    assert!(!record.marked("trashed").unwrap());
    assert_eq!(
        fs::read_to_string(fixture.files.join("note.txt")).unwrap(),
        "source remains"
    );
    record.mark("trashed").unwrap();
    drop(record);
    drop(journal);
    let rows = recoveries_at(&fixture.storage, &fixture.grant, "profile").unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].confirmed);
    let journal = journal::Journal::open(&fixture.storage, "profile", false)
        .unwrap()
        .unwrap();
    journal
        .mark_restored(&journal.records().unwrap().pop().unwrap())
        .unwrap();
    drop(journal);
    assert!(recoveries_at(&fixture.storage, &fixture.grant, "profile")
        .unwrap()
        .is_empty());
}
#[test]
fn journal_capacity_is_bounded_and_never_discards_pending_recovery() {
    let fixture = Fixture::new();
    let journal = journal::Journal::open(&fixture.storage, "profile", true)
        .unwrap()
        .unwrap();
    for _ in 0..journal::MAX_ACTIVE {
        journal.prepare(fixture.receipt("saved"), b"saved").unwrap();
    }
    assert!(matches!(
        journal.prepare(fixture.receipt("saved"), b"saved"),
        Err(Failure::Capacity)
    ));
    assert_eq!(journal.records().unwrap().len(), journal::MAX_ACTIVE);
}
#[test]
fn recovery_storage_and_aliases_are_protected_from_computer_reads() {
    let fixture = Fixture::new();
    let journal = journal::Journal::open(&fixture.storage, "profile", true)
        .unwrap()
        .unwrap();
    let record = journal
        .prepare(fixture.receipt("private saved copy"), b"private saved copy")
        .unwrap();
    let storage = fixture.storage.join(".zephium-work-recovery");
    let grant = WorkFileGrant {
        roots: vec![fixture.storage.clone()],
        written: vec![fixture.storage.clone()],
    };
    assert_eq!(
        grant.resolve(storage.to_str().unwrap(), false),
        Err(WorkFileError::Denied)
    );
    for component in [
        ".ZEPHIUM-WORK-RECOVERY",
        ".zephium-work-recovery",
        ".zephium-work-recovery.",
    ] {
        assert!(super::super::protected_path(
            &fixture.storage.join(component)
        ));
    }
    assert_eq!(record.saved().unwrap(), "private saved copy");
}

#[test]
fn restore_uses_current_grant_and_refuses_existing_or_raced_files() {
    let fixture = Fixture::new();
    let journal = journal::Journal::open(&fixture.storage, "profile", true)
        .unwrap()
        .unwrap();
    let record = journal.prepare(fixture.receipt("saved"), b"saved").unwrap();
    let id = record.receipt.id.clone();
    drop(record);
    drop(journal);
    assert!(
        restore_proposal_at(&fixture.storage, &WorkFileGrant::default(), "profile", &id).is_err()
    );
    let path = fixture.files.join("note.txt");
    fs::write(&path, "newer content").unwrap();
    assert!(matches!(
        restore_proposal_at(&fixture.storage, &fixture.grant, "profile", &id),
        Err(Failure::File(WorkFileError::Exists))
    ));
    fs::remove_file(&path).unwrap();
    let (_, change, _, _) =
        restore_proposal_at(&fixture.storage, &fixture.grant, "profile", &id).unwrap();
    fs::write(&path, "racing content").unwrap();
    assert!(fixture.grant.apply(change).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "racing content");
}

#[test]
fn every_admitted_saved_copy_fits_the_durable_restore_step() {
    let fixture = Fixture::new();
    let journal = journal::Journal::open(&fixture.storage, "profile", true)
        .unwrap()
        .unwrap();
    let saved = "x".repeat(MAX_BYTES);
    let record = journal
        .prepare(fixture.receipt(&saved), saved.as_bytes())
        .unwrap();
    let id = record.receipt.id.clone();
    drop(record);
    drop(journal);
    let (kind, _, _, _) =
        restore_proposal_at(&fixture.storage, &fixture.grant, "profile", &id).unwrap();
    zephium_core::work::runtime::WorkStepFact {
        id: zephium_core::work::WorkStepId::generate(),
        turn: 1,
        kind,
        status: zephium_core::work::runtime::WorkStepStatus::Running,
        usage: None,
        artifacts: vec![],
        evidence: None,
        note: None,
        measurements: None,
        local: None,
        account: None,
        part: None,
        model_fault: None,
    }
    .validate()
    .unwrap();
}

#[test]
fn move_receipt_is_backward_compatible_and_only_discloses_granted_destination() {
    let f = Fixture::new();
    let mut receipt = f.receipt("saved");
    let old = serde_json::to_vec(&receipt).unwrap();
    assert!(!std::str::from_utf8(&old).unwrap().contains("destination"));
    assert!(serde_json::from_slice::<journal::Receipt>(&old)
        .unwrap()
        .destination
        .is_none());
    receipt.destination = Some(f.files.join("moved.txt"));
    let journal = journal::Journal::open(&f.storage, "profile", true)
        .unwrap()
        .unwrap();
    let record = journal.prepare(receipt, b"saved").unwrap();
    record.mark("move_backup_trashed").unwrap();
    drop(record);
    drop(journal);
    let rows = recoveries_at(&f.storage, &f.grant, "profile").unwrap();
    assert_eq!(
        rows[0].destination.as_ref(),
        Some(&f.files.join("moved.txt"))
    );
    assert!(rows[0].backup_confirmed);
    assert!(!rows[0].moved);
    assert!(
        !rows[0].confirmed,
        "backup acknowledgment must not claim original was trashed"
    );
}

#[test]
fn native_recovery_does_not_inherit_the_command_host_custody_gate() {
    if crate::work_commands::runner::native_recovery_qualified() {
        assert!(crate::work_commands::runner::ensure_available().is_err());
        assert!(available().is_ok());
    } else {
        assert!(matches!(available(), Err(Failure::Unavailable)));
    }
}
