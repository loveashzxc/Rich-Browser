#![cfg(windows)]
//! Files below mirror documented CSV columns, with RFC-reserved domains only.
use zephium_credentials::passwords::{prepare_csv, ImportCounts, ImportError, PasswordKey};

fn key(url: &str, user: &str) -> PasswordKey {
    PasswordKey::new(url, user).expect("synthetic HTTPS account")
}

#[test]
fn accepts_bom_multiline_notes_quoted_fields_and_chromium_column_order() {
    let csv = "\u{feff}name,url,username,password,note\r\n\
        Atlas,https://atlas.example/signin,\"demo,team\",\"synthetic\"\"test\",\"line 1\r\nline 2\"\r\n";
    let p = prepare_csv(csv.as_bytes(), []).unwrap();
    assert_eq!(
        p.counts(),
        ImportCounts {
            add: 1,
            duplicate: 0,
            invalid: 0
        }
    );
    let meta = p.new_entries();
    assert_eq!(meta[0].key, key("https://atlas.example/", "demo,team"));
    assert_eq!(meta[0].note.as_deref(), Some("line 1\r\nline 2"));
}

#[test]
fn skips_saved_and_in_batch_duplicates_without_overwriting_distinct_accounts() {
    let csv = b"url,username,password\n\
        https://atlas.example/,work,synthetic-colliding\n\
        https://ATLAS.example:443/else,work,synthetic-again\n\
        https://atlas.example/,personal,synthetic-one\n\
        https://atlas.example/another,personal,synthetic-two\n\
        https://atlas.example:8443/,work,synthetic-three\n";
    let p = prepare_csv(csv, [key("https://atlas.example/login", "work")]).unwrap();
    assert_eq!(
        p.counts(),
        ImportCounts {
            add: 2,
            duplicate: 3,
            invalid: 0
        }
    );
    assert_eq!(
        p.new_entries()
            .iter()
            .map(|m| m.key.clone())
            .collect::<Vec<_>>(),
        [
            key("https://atlas.example/", "personal"),
            key("https://atlas.example:8443/", "work")
        ]
    );
}

#[test]
fn firefox_columns_accept_only_valid_rows_and_never_treat_frame_origin_as_site() {
    let csv = b"\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\"\n\
        \"https://atlas.example/login\",\"demo\",\"synthetic-valid\",\"\",\"https://other.example/\",\"test-a\"\n\
        \"http://atlas.example\",\"a\",\"synthetic-invalid\",\"\",\"\",\"test-b\"\n\
        \"https://atlas.example\",\"b\",\"\",\"\",\"\",\"test-c\"\n\
        \"https://atlas.example\",\"c\"\n";
    let p = prepare_csv(csv, []).unwrap();
    assert_eq!(
        p.counts(),
        ImportCounts {
            add: 1,
            duplicate: 0,
            invalid: 3
        }
    );
    assert_eq!(
        p.new_entries()[0].key,
        key("https://atlas.example/", "demo")
    );
}

#[test]
fn malformed_headers_or_structure_return_no_partial_plan() {
    let bad_headers: [&[u8]; 3] = [
        b"url,username\nhttps://atlas.example,demo\n",
        b"url,username,password,password\nhttps://atlas.example,demo,dummy,dummy\n",
        b"url,username,password,note,notes\nhttps://atlas.example,demo,dummy,text,text\n",
    ];
    for document in bad_headers {
        assert!(matches!(
            prepare_csv(document, []),
            Err(ImportError::Headers)
        ));
    }
    for broken in [
        &b"url,username,password\nhttps://atlas.example,demo,dummy\n\"unterminated"[..],
        &b"url,username,password\nhttps://atlas.example,demo,\"synthetic\"text"[..],
        &b"url,username,password\nhttps://atlas.example,demo,\xff"[..],
    ] {
        assert!(matches!(
            prepare_csv(broken, []),
            Err(ImportError::Malformed)
        ));
    }
}

#[test]
fn resource_bounds_refuse_oversized_csv_and_field() {
    assert!(matches!(
        prepare_csv(&vec![b'x'; 5 * 1024 * 1024], []),
        Err(ImportError::Limit)
    ));
    let too_large_field = format!(
        "url,username,password,note\nhttps://atlas.example,demo,synthetic,{}",
        "x".repeat(9000)
    );
    assert!(matches!(
        prepare_csv(too_large_field.as_bytes(), []),
        Err(ImportError::Limit)
    ));
}

#[test]
fn the_files_of_other_browsers_say_what_is_added_known_and_skipped() {
    // Chrome and Edge, then Firefox. Android apps, plain http and an entry
    // that was "never saved" are not websites with a password.
    let chrome = "name,url,username,password,note\r\n\
        atlas.example,https://atlas.example/login?next=%2F,анна,\"synthetic,\"\"one\"\"\",\"строка\nвторая\"\r\n\
        folio.example,https://folio.example/,known,synthetic-two,\r\n\
        old.example,http://old.example/,plain,synthetic-three,\r\n\
        App,android://c3ludGhldGlj==@com.example.app/,phone,synthetic-four,\r\n\
        never.example,https://never.example/,,,\r\n";
    let firefox = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\r\n\
        \"https://atlas.example\",\"анна\",\"synthetic,\"\"one\"\"\",,\"https://atlas.example\",\"{a}\",\"1\",\"1\",\"1\"\r\n\
        \"https://folio.example\",\"known\",\"synthetic-two\",,\"\",\"{b}\",\"1\",\"1\",\"1\"\r\n\
        \"http://old.example\",\"plain\",\"synthetic-three\",,\"\",\"{c}\",\"1\",\"1\",\"1\"\r\n\
        \"chrome://FirefoxAccounts\",\"id\",\"synthetic-four\",\"Firefox Accounts credentials\",,\"{d}\",\"1\",\"1\",\"1\"\r\n";
    for (file, invalid) in [(chrome, 3), (firefox, 2)] {
        let plan = prepare_csv(file.as_bytes(), [key("https://folio.example", "known")]).unwrap();
        assert_eq!(
            plan.counts(),
            ImportCounts {
                add: 1,
                duplicate: 1,
                invalid
            }
        );
        assert_eq!(
            plan.new_entries()[0].key,
            key("https://atlas.example", "анна")
        );
    }
}
