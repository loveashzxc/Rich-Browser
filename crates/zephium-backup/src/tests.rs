use ring::digest;

use crate::backup::{seal_with, CHUNK_BYTES, HEADER_BYTES as BACKUP_HEADER};
use crate::vault::{
    change_password_with, create_with, open_with_password_within, Passes, HEADER_BYTES, PASSES,
};
use crate::*;

const PASSWORD: &str = "correct horse battery";
const FAST: Passes = Passes {
    new: 1_000,
    least: 1_000,
    most: 10_000_000,
};
const ID: BackupId = BackupId {
    computer: [0xc1; 16],
    backup: [0xb2; 16],
};
const CHECKSUM: usize = 32;
const SEALED_CHUNK: usize = CHUNK_BYTES + 16;

fn vault() -> NewVault {
    create_with(PASSWORD, FAST, &mut crate::crypt::system_random).unwrap()
}

fn open(header: &[u8], password: &str) -> Result<DataKey, BackupError> {
    open_with_password_within(header, password, FAST)
}

/// What someone who can write the file can do: alter it and fix the checksum.
fn resum(file: &mut [u8]) {
    let at = file.len() - CHECKSUM;
    let sum = digest::digest(&digest::SHA256, &file[..at]);
    file[at..].copy_from_slice(sum.as_ref());
}

fn altered(file: &[u8], at: usize) -> Vec<u8> {
    let mut out = file.to_vec();
    out[at] ^= 1;
    out
}

fn patterned(length: usize) -> Vec<u8> {
    (0..length).map(|i| (i % 251) as u8).collect()
}

#[test]
fn password_and_code_open_the_same_key() {
    let made = vault();
    assert_eq!(made.header.len(), HEADER_BYTES);
    let by_password = open(&made.header, PASSWORD).unwrap();
    let by_code = open_with_code(&made.header, made.code.as_str()).unwrap();
    assert_eq!(by_password.to_bytes(), made.key.to_bytes());
    assert_eq!(by_code.to_bytes(), made.key.to_bytes());
    let stored = DataKey::from_bytes(&made.key.to_bytes()).unwrap();
    assert_eq!(stored.to_bytes(), made.key.to_bytes());
    assert_eq!(
        DataKey::from_bytes(&[0; 47]).unwrap_err(),
        BackupError::Damaged
    );
}

#[test]
fn the_public_vault_uses_a_million_passes_and_refuses_fewer_than_600_000() {
    assert_eq!(
        (PASSES.new, PASSES.least, PASSES.most),
        (1_000_000, 600_000, 10_000_000)
    );
    // A header made with a test's passes is not one the browser accepts.
    let made = vault();
    assert_eq!(
        open_with_password(&made.header, PASSWORD).unwrap_err(),
        BackupError::Damaged
    );
    let mut too_many = made.header.clone();
    too_many[26..30].copy_from_slice(&10_000_001_u32.to_le_bytes());
    resum(&mut too_many);
    assert_eq!(open(&too_many, PASSWORD).unwrap_err(), BackupError::Damaged);
}

#[test]
fn wrong_secrets_are_told_apart_from_damage() {
    let made = vault();
    assert_eq!(
        open(&made.header, "correct horse batterY").unwrap_err(),
        BackupError::WrongPassword
    );
    assert_eq!(
        open_with_code(&made.header, vault().code.as_str()).unwrap_err(),
        BackupError::WrongCode
    );
    for unusable in [String::new(), "a".repeat(MAX_PASSWORD_BYTES + 1)] {
        assert_eq!(
            open(&made.header, &unusable).unwrap_err(),
            BackupError::UnusablePassword
        );
        assert_eq!(
            create_vault(&unusable).unwrap_err(),
            BackupError::UnusablePassword
        );
    }
}

#[test]
fn composed_and_decomposed_letters_are_one_password() {
    // "й ё" as two letters and as four.
    const COMPOSED: &str = "\u{439} \u{451}";
    const DECOMPOSED: &str = "\u{438}\u{306} \u{435}\u{308}";
    let mut fill = crate::crypt::system_random;
    for (set, typed) in [(COMPOSED, DECOMPOSED), (DECOMPOSED, COMPOSED)] {
        let made = create_with(set, FAST, &mut fill).unwrap();
        assert_eq!(
            open(&made.header, typed).unwrap().to_bytes(),
            made.key.to_bytes()
        );
        let changed = change_password_with(&made.header, &made.key, set, FAST, &mut fill).unwrap();
        open(&changed, typed).unwrap();
        for other in [typed.to_uppercase(), format!("{typed} ")] {
            assert_eq!(
                open(&changed, &other).unwrap_err(),
                BackupError::WrongPassword
            );
        }
    }
    // Over the limit as typed, though not in NFC, and the other way round:
    // U+0958 is three bytes and six in NFC.
    for unusable in ["\u{438}\u{306}".repeat(300), "\u{958}".repeat(200)] {
        assert_eq!(
            create_with(&unusable, FAST, &mut fill).unwrap_err(),
            BackupError::UnusablePassword
        );
    }
}

#[test]
fn a_code_is_read_however_it_is_typed_and_a_slip_is_named() {
    let made = vault();
    let code = made.code.as_str();
    let groups: Vec<_> = code.split('-').map(str::len).collect();
    assert_eq!(groups, [4; 7]);
    assert!(!code.contains(['I', 'L', 'O', 'U']));
    let typed = format!(
        "  {} ",
        code.to_lowercase()
            .replace('-', " ")
            .replace('0', "o")
            .replace('1', "l")
    );
    open_with_code(&made.header, &typed).unwrap();

    let symbols: Vec<char> = code.chars().filter(|&c| c != '-').collect();
    let refuses = |symbols: Vec<char>| {
        let text: String = symbols.into_iter().collect();
        assert_eq!(
            open_with_code(&made.header, &text).unwrap_err(),
            BackupError::MistypedCode,
            "{text}"
        );
    };
    for at in 0..symbols.len() {
        for other in "0123456789ABCDEFGHJKMNPQRSTVWXYZ".chars() {
            if other != symbols[at] {
                let mut slip = symbols.clone();
                slip[at] = other;
                refuses(slip);
            }
        }
        if at + 1 < symbols.len() && symbols[at] != symbols[at + 1] {
            let mut swapped = symbols.clone();
            swapped.swap(at, at + 1);
            refuses(swapped);
        }
    }
    refuses(symbols[1..].to_vec());
    refuses([symbols.as_slice(), &['0']].concat());
    refuses(Vec::new());
}

#[test]
fn a_new_password_and_a_new_code_replace_only_their_own() {
    let made = vault();
    let mut fill = crate::crypt::system_random;
    let renamed =
        change_password_with(&made.header, &made.key, "another one", FAST, &mut fill).unwrap();
    assert_eq!(
        open(&renamed, PASSWORD).unwrap_err(),
        BackupError::WrongPassword
    );
    let opened = open(&renamed, "another one").unwrap();
    assert_eq!(opened.to_bytes(), made.key.to_bytes());
    open_with_code(&renamed, made.code.as_str()).unwrap();

    let (recoded, code) = new_recovery_code(&renamed, &made.key).unwrap();
    assert_eq!(
        open_with_code(&recoded, made.code.as_str()).unwrap_err(),
        BackupError::WrongCode
    );
    assert_eq!(
        open_with_code(&recoded, code.as_str()).unwrap().to_bytes(),
        made.key.to_bytes()
    );
    open(&recoded, "another one").unwrap();

    let other = vault().key;
    assert_eq!(
        change_password(&made.header, &other, "x").unwrap_err(),
        BackupError::OtherVault
    );
    assert_eq!(
        new_recovery_code(&made.header, &other).unwrap_err(),
        BackupError::OtherVault
    );
}

#[test]
fn the_public_password_change_writes_a_million_passes() {
    let made = vault();
    let changed = change_password(&made.header, &made.key, PASSWORD).unwrap();
    assert_eq!(changed[26..30], 1_000_000_u32.to_le_bytes());
}

#[test]
fn every_damaged_byte_of_a_header_is_refused() {
    let made = vault();
    for at in 0..made.header.len() {
        let mut bad = altered(&made.header, at);
        assert_eq!(
            open(&bad, PASSWORD).unwrap_err(),
            BackupError::Damaged,
            "byte {at}"
        );
        assert_eq!(
            open_with_code(&bad, made.code.as_str()).unwrap_err(),
            BackupError::Damaged,
            "byte {at}"
        );
        // With the checksum repaired, the slot that covers the byte still fails.
        if at < made.header.len() - CHECKSUM {
            resum(&mut bad);
            let by_password = open(&bad, PASSWORD).is_ok();
            let by_code = open_with_code(&bad, made.code.as_str()).is_ok();
            assert!(!(by_password && by_code), "byte {at}");
        }
    }
    for length in 0..made.header.len() {
        assert_eq!(
            open(&made.header[..length], PASSWORD).unwrap_err(),
            BackupError::Damaged
        );
    }
}

#[test]
fn a_later_format_asks_for_an_update() {
    let made = vault();
    let mut later = made.header.clone();
    later[8] = 2;
    later.extend_from_slice(&[0; 40]);
    resum(&mut later);
    assert_eq!(
        open(&later, PASSWORD).unwrap_err(),
        BackupError::NewerVersion
    );

    let mut later = seal_backup(&made.key, ID, b"x").unwrap();
    later[8] = 2;
    resum(&mut later);
    assert_eq!(
        open_backup(&made.key, ID, &later).unwrap_err(),
        BackupError::NewerVersion
    );
}

#[test]
fn backups_go_there_and_back_at_every_chunk_edge() {
    let key = vault().key;
    for length in [
        0,
        1,
        CHUNK_BYTES - 1,
        CHUNK_BYTES,
        CHUNK_BYTES + 1,
        3 * CHUNK_BYTES,
    ] {
        let content = patterned(length);
        let file = seal_backup(&key, ID, &content).unwrap();
        let chunks = length.div_ceil(CHUNK_BYTES).max(1);
        assert_eq!(file.len(), BACKUP_HEADER + length + 16 * chunks + CHECKSUM);
        assert_eq!(*open_backup(&key, ID, &file).unwrap(), content);
    }
}

#[test]
fn the_size_limit_holds_on_both_sides() {
    let key = vault().key;
    let mut content = vec![0; MAX_CONTENT_BYTES];
    let mut file = seal_backup(&key, ID, &content).unwrap();
    assert_eq!(
        open_backup(&key, ID, &file).unwrap().len(),
        MAX_CONTENT_BYTES
    );
    file.push(0);
    resum(&mut file);
    assert_eq!(
        open_backup(&key, ID, &file).unwrap_err(),
        BackupError::TooLarge
    );
    // A later format may be larger than this one allows.
    file[8] = 2;
    resum(&mut file);
    assert_eq!(
        open_backup(&key, ID, &file).unwrap_err(),
        BackupError::NewerVersion
    );
    content.push(0);
    assert_eq!(
        seal_backup(&key, ID, &content).unwrap_err(),
        BackupError::TooLarge
    );
}

#[test]
fn a_backup_opens_only_as_what_was_asked_for() {
    let made = vault();
    let file = seal_backup(&made.key, ID, b"content").unwrap();
    for expected in [
        BackupId {
            computer: [0; 16],
            ..ID
        },
        BackupId {
            backup: [0; 16],
            ..ID
        },
    ] {
        assert_eq!(
            open_backup(&made.key, expected, &file).unwrap_err(),
            BackupError::OtherBackup
        );
    }
    assert_eq!(
        open_backup(&vault().key, ID, &file).unwrap_err(),
        BackupError::OtherVault
    );
}

#[test]
fn every_damaged_or_missing_byte_of_a_backup_is_refused() {
    let key = vault().key;
    let file = seal_backup(&key, ID, b"a small backup").unwrap();
    for at in 0..file.len() {
        let mut bad = altered(&file, at);
        assert_eq!(
            open_backup(&key, ID, &bad).unwrap_err(),
            BackupError::Damaged,
            "byte {at}"
        );
        if at < file.len() - CHECKSUM {
            resum(&mut bad);
            assert!(open_backup(&key, ID, &bad).is_err(), "byte {at}");
        }
    }
    for length in 0..file.len() {
        let mut short = file[..length].to_vec();
        assert_eq!(
            open_backup(&key, ID, &short).unwrap_err(),
            BackupError::Damaged
        );
        if length >= CHECKSUM + 10 {
            resum(&mut short);
            assert!(open_backup(&key, ID, &short).is_err(), "length {length}");
        }
    }
}

#[test]
fn chunks_cannot_be_dropped_moved_repeated_or_borrowed() {
    let key = vault().key;
    let content = patterned(2 * CHUNK_BYTES + 100);
    let file = seal_backup(&key, ID, &content).unwrap();
    let other = seal_backup(&key, ID, &content).unwrap();
    let header = &file[..BACKUP_HEADER];
    let chunk = |file: &[u8], n: usize| {
        let from = BACKUP_HEADER + n * SEALED_CHUNK;
        file[from..(file.len() - CHECKSUM).min(from + SEALED_CHUNK)].to_vec()
    };
    let (a, b, c) = (chunk(&file, 0), chunk(&file, 1), chunk(&file, 2));
    let foreign = chunk(&other, 1);
    let flipped = altered(&b, CHUNK_BYTES / 2);
    for chunks in [
        vec![&a, &b],
        vec![&a],
        vec![&b, &c],
        vec![&a, &c],
        vec![&b, &a, &c],
        vec![&a, &a, &c],
        vec![&a, &b, &c, &c],
        vec![&a, &foreign, &c],
        vec![&a, &flipped, &c],
    ] {
        let mut forged = header.to_vec();
        for part in chunks {
            forged.extend_from_slice(part);
        }
        forged.extend_from_slice(&[0; CHECKSUM]);
        resum(&mut forged);
        assert_eq!(
            open_backup(&key, ID, &forged).unwrap_err(),
            BackupError::Damaged
        );
    }
}

#[test]
fn nothing_secret_is_printed() {
    let made = vault();
    let printed = format!("{made:?}");
    assert!(printed.contains("RecoveryCode(..)") && printed.contains("DataKey(..)"));
    assert!(!printed.contains(made.code.as_str()));
}

// Format 1, written by a separate implementation from the description in
// `lib.rs`. A later version that cannot read these cannot read people's backups.
// Never edit them.
const CODE: &str = "GHJK-MNPQ-RSTV-WXYZ-0123-4567-89A6";
const HEADER: &str = "\
    52494348564c54000100000102030405060708090a0b0c0d0e0fc02709003031\
    32333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4fb07d\
    433f7461f98c8f92e31615aa31bda1e32ba1ef6a93454d5fadbb03497ac88e57\
    7ba9e1410885c59735483e6f05f46b6c6d6e6f707172737475767778797a7b7c\
    7d7e7f808182838485868788898abc21c704a57eb589b5a3fc64fcb8003345fe\
    87b4c51bae3b7e94ebdf816bc27725377ada5afe065d86fa329eb9d01f529bd1\
    b263db0a4ad59b692d7a15693ecf530ec93f0779ef98b96c8577bd2cb75a";
const BACKUP: &str = "\
    5249434842414b000100000102030405060708090a0b0c0d0e0fc1c1c1c1c1c1\
    c1c1c1c1c1c1c1c1c1c1b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b28b8c8d8e8f90\
    9192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aa3b24297e208a\
    108283c73f856da0fd2a375eca6eeb981ecc569f618f55da0905bf90f862f866\
    8fc1c3431641c573ebf679ea172612784699ab453f7c55e8d2e2f4e2440d63";
const LARGE_SHA256: &str = "120876f0056cd84633962536e7d0828d051ae63a926ba8224044725cd9e4b0fd";

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn counting() -> impl FnMut(&mut [u8]) -> Result<(), BackupError> {
    let mut next = 0_u8;
    move |out| {
        for byte in out {
            *byte = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    }
}

/// The vector's password with its "й" and "ё" decomposed; the writer that made
/// the vector composed it first.
const VECTOR_PASSWORD: &str = "\u{43c}\u{43e}\u{438}\u{306} \u{435}\u{308}\u{436} 2026";

#[test]
fn the_fixed_format_1_vector_still_opens_and_is_still_written() {
    let header = unhex(HEADER);
    let file = unhex(BACKUP);
    let key = open_with_password(&header, VECTOR_PASSWORD).unwrap();
    let by_code = open_with_code(&header, CODE).unwrap();
    assert_eq!(key.to_bytes(), by_code.to_bytes());
    assert_eq!(
        *open_backup(&key, ID, &file).unwrap(),
        b"rich backup format v1"
    );

    let mut fill = counting();
    let passes = Passes {
        new: 600_000,
        ..PASSES
    };
    let made = create_with(VECTOR_PASSWORD, passes, &mut fill).unwrap();
    assert_eq!(made.header, header);
    assert_eq!(made.code.as_str(), CODE);
    let written = seal_with(&made.key, ID, b"rich backup format v1", &mut fill).unwrap();
    assert_eq!(written, file);
    let large = patterned(2 * CHUNK_BYTES + 5);
    let written = seal_with(&made.key, ID, &large, &mut fill).unwrap();
    assert_eq!(
        digest::digest(&digest::SHA256, &written).as_ref(),
        unhex(LARGE_SHA256)
    );
}
