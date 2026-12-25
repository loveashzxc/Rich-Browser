use super::fake::Trouble as Trouble_;
use super::fake::{Fake, Trouble};
use super::*;
use zephium_backup::{create_vault, open_backup, open_with_password, seal_backup, BackupId};
use zeroize::Zeroizing;

fn app() -> App {
    App {
        client_id: "test-client".into(),
        client_secret: Some("not-a-secret".into()),
    }
}

/// The person's side of a sign-in: open the page, follow Google back.
async fn approve(url: String) -> String {
    let browser = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let back = browser.get(url).send().await.unwrap();
    let back = back.headers()["location"].to_str().unwrap().to_owned();
    // Something else knocking first is turned away and does not end the wait.
    let port = url::Url::parse(&back).unwrap().port().unwrap();
    let stray = format!("http://127.0.0.1:{port}/?code=stolen&state=wrong");
    assert_eq!(browser.get(stray).send().await.unwrap().status(), 404);
    browser
        .get(back)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap()
}

async fn sign_in(fake: &Fake) -> Result<Session, DriveError> {
    let sign_in = SignIn::start(Endpoints::loopback(fake.port()), app())
        .await
        .unwrap();
    let person = tokio::spawn(approve(sign_in.url().to_owned()));
    let session = sign_in.finish("<p>done</p>").await;
    assert_eq!(person.await.unwrap(), "<p>done</p>");
    session.map(Session::hurried)
}

fn id(n: u8) -> BackupId {
    BackupId {
        computer: [1; 16],
        backup: [n; 16],
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sealed_copy_goes_up_and_another_computer_reads_it() {
    let fake = Fake::start(0).await.unwrap();
    let first = sign_in(&fake).await.unwrap();
    assert_eq!(first.account().await.unwrap().email, "person@example.com");
    let cloud = Cloud::new(&first);
    assert_eq!(cloud.vault().await.unwrap(), None);

    let vault = create_vault("correct horse battery").unwrap();
    cloud
        .create_vault_file(&vault.header)
        .await
        .unwrap()
        .unwrap();
    let sealed = seal_backup(&vault.key, id(1), b"everything").unwrap();
    cloud
        .put_copy(id(1), 1_000, &sealed, b"name")
        .await
        .unwrap();

    // A clean computer: the same person, the same password.
    let second = sign_in(&fake).await.unwrap();
    let cloud = Cloud::new(&second);
    let header = cloud.vault().await.unwrap().unwrap().header;
    let key = open_with_password(&header, "correct horse battery").unwrap();
    let copies = cloud.copies().await.unwrap();
    assert_eq!(copies.len(), 1);
    assert_eq!(
        (copies[0].taken, copies[0].computer.as_slice()),
        (1_000, &b"name"[..])
    );
    let bytes = cloud.copy(&copies[0]).await.unwrap();
    assert_eq!(
        open_backup(&key, copies[0].id, &bytes).unwrap().as_slice(),
        b"everything"
    );
    // Nothing readable went up.
    assert!(fake
        .files()
        .iter()
        .all(|(_, bytes)| !bytes.windows(10).any(|part| part == b"everything")));

    cloud.delete_all().await.unwrap();
    assert!(fake.files().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_header_is_stored_once_and_only_the_read_one_is_replaced() {
    let fake = Fake::start(0).await.unwrap();
    let session = sign_in(&fake).await.unwrap();
    let cloud = Cloud::new(&session);
    let first = cloud.create_vault_file(b"first").await.unwrap().unwrap();
    assert_eq!(cloud.create_vault_file(b"second").await.unwrap(), None);
    assert_eq!(cloud.vault().await.unwrap().unwrap().header, b"first");
    cloud.replace_vault(&first, b"new password").await.unwrap();
    assert_eq!(
        cloud.vault().await.unwrap().unwrap().header,
        b"new password"
    );
    assert_eq!(fake.files().len(), 1);

    // One that lands while ours is on its way wins, and ours is taken back.
    cloud.delete_all().await.unwrap();
    fake.trouble(Trouble::Rival);
    assert_eq!(cloud.create_vault_file(b"ours").await.unwrap(), None);
    assert_eq!(
        cloud.vault().await.unwrap().unwrap().header,
        b"another computer's header"
    );
    assert_eq!(fake.files().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_computer_expires_its_own_copies_and_the_header_goes_last() {
    let fake = Fake::start(0).await.unwrap();
    let session = sign_in(&fake).await.unwrap();
    let cloud = Cloud::new(&session);
    let header = cloud.create_vault_file(b"header").await.unwrap().unwrap();

    let now = 100 * 86_400;
    for (n, taken) in [
        (1, now - 40 * 86_400),
        (2, now - 35 * 86_400),
        (3, now - 60),
    ] {
        cloud.put_copy(id(n), taken, b"sealed", b"").await.unwrap();
    }
    // Another computer, last seen long ago, on the same day as one of ours.
    let other = BackupId {
        computer: [2; 16],
        backup: [4; 16],
    };
    cloud
        .put_copy(other, now - 40 * 86_400, b"sealed", b"")
        .await
        .unwrap();
    assert_eq!(cloud.prune([1; 16], now).await.unwrap(), 2);
    let left = cloud.copies().await.unwrap();
    let left: Vec<_> = left.iter().map(|copy| copy.id.backup).collect();
    assert_eq!(left, [[3; 16], [4; 16]]);

    cloud.delete_all().await.unwrap();
    assert!(fake.files().is_empty());
    let last = fake.requests().pop().unwrap();
    assert_eq!(last, format!("DELETE /drive/v3/files/{header}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_upload_is_not_cut_off_by_the_limit_on_silence() {
    let fake = Fake::start(0).await.unwrap();
    let quiet = std::time::Duration::from_millis(200);
    let signed = sign_in(&fake).await.unwrap();
    let slow = Session::resume(
        Endpoints::loopback(fake.port()).impatient(quiet),
        app(),
        Zeroizing::new(signed.refresh_token().to_owned()),
    )
    .unwrap();
    fake.trouble(Trouble::Slow(600));
    Cloud::new(&slow)
        .put_copy(id(1), 5, b"sealed", b"")
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn every_trouble_is_named() {
    let fake = Fake::start(0).await.unwrap();
    let session = sign_in(&fake).await.unwrap();
    let cloud = Cloud::new(&session);
    let send = || cloud.put_copy(id(1), 5, b"sealed", b"");

    fake.trouble(Trouble::Full);
    assert_eq!(send().await.err(), Some(DriveError::Full));
    fake.mend();

    // What did not arrive whole is not a copy, and is not left behind.
    fake.trouble(Trouble::Damaged);
    assert_eq!(send().await.err(), Some(DriveError::Unverified));
    assert!(fake.files().is_empty());
    fake.mend();

    // A short wait is waited out; a long one is reported.
    fake.trouble(Trouble::Busy(2));
    fake.trouble(Trouble::ServerError(1));
    send().await.unwrap();
    fake.mend();
    fake.trouble(Trouble::Busy(100));
    assert_eq!(cloud.copies().await.err(), Some(DriveError::Busy));
    fake.mend();

    // A stale token is renewed; a withdrawn access signs out.
    fake.trouble(Trouble::Stale);
    assert_eq!(cloud.copies().await.unwrap().len(), 1);
    fake.trouble(Trouble::Revoked);
    assert_eq!(cloud.copies().await.err(), Some(DriveError::SignedOut));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_that_was_not_given_gives_nothing() {
    let fake = Fake::start(0).await.unwrap();
    fake.trouble(Trouble::Declined);
    assert_eq!(sign_in(&fake).await.err(), Some(DriveError::Cancelled));
    fake.mend();
    fake.trouble(Trouble::Unticked);
    assert_eq!(sign_in(&fake).await.err(), Some(DriveError::NoAccess));
}

#[tokio::test(flavor = "multi_thread")]
async fn any_other_answer_is_not_a_cancelled_sign_in() {
    let fake = Fake::start(0).await.unwrap();
    let sign_in = SignIn::start(Endpoints::loopback(fake.port()), app())
        .await
        .unwrap();
    let asked = url::Url::parse(sign_in.url()).unwrap();
    let asked: std::collections::HashMap<_, _> = asked.query_pairs().into_owned().collect();
    let back = format!(
        "{}/?error=server_error&state={}",
        asked["redirect_uri"], asked["state"]
    );
    let google = tokio::spawn(reqwest::get(back));
    let ended = sign_in.finish("<p>done</p>").await;
    assert_eq!(ended.err(), Some(DriveError::Refused(400)));
    assert!(google.await.unwrap().is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_ends_the_sign_in_and_no_network_is_said_so() {
    let fake = Fake::start(0).await.unwrap();
    let session = sign_in(&fake).await.unwrap();
    let kept = Zeroizing::new(session.refresh_token().to_owned());
    session.sign_out().await.unwrap();
    let again = Session::resume(Endpoints::loopback(fake.port()), app(), kept.clone()).unwrap();
    assert_eq!(again.list().await.err(), Some(DriveError::SignedOut));

    // Nothing listens here.
    let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let offline = Session::resume(Endpoints::loopback(port), app(), kept).unwrap();
    assert_eq!(offline.list().await.err(), Some(DriveError::Offline));
}

#[test]
fn a_release_talks_to_google_alone_and_over_tls() {
    let ends = Endpoints::google();
    for url in [&ends.consent, &ends.token, &ends.revoke, &ends.api] {
        let url = url::Url::parse(url).unwrap();
        assert_eq!(url.scheme(), "https");
        assert!(matches!(
            url.host_str(),
            Some("accounts.google.com" | "oauth2.googleapis.com" | "www.googleapis.com")
        ));
    }
    assert!(ends.secure);
}

mod account {
    use super::*;
    use crate::rich::{Found, Keeper, Rich, Trouble};
    use zephium_backup::content::{Categories, Content, Note, Profile};
    use zephium_core::profiles::ProfileKind;

    /// Stands in for the system's protection: reversible, and bound to a name.
    struct Plainly;

    impl Keeper for Plainly {
        fn seal(&self, name: &str, secret: &[u8]) -> Option<Vec<u8>> {
            Some([name.as_bytes(), b":", secret].concat())
        }
        fn unseal(&self, name: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
            sealed
                .strip_prefix(format!("{name}:").as_bytes())
                .map(|secret| Zeroizing::new(secret.to_vec()))
        }
    }

    fn computer(fake: &Fake, dir: &std::path::Path) -> Rich<Plainly> {
        Rich::open(
            dir.join("account.json"),
            Plainly,
            Endpoints::loopback(fake.port()),
            Some(app()),
        )
    }

    async fn login(rich: &Rich<Plainly>) -> Result<Found, Trouble> {
        let sign_in = rich.start_sign_in().await?;
        let person = tokio::spawn(approve(sign_in.url().to_owned()));
        let found = rich.finish_sign_in(sign_in, "<p>done</p>").await;
        person.await.unwrap();
        found
    }

    fn content(taken_at: u64, note: &str) -> Content {
        let mut profile = Profile::named(
            zephium_core::ids::ProfileId::generate(),
            "Home".into(),
            ProfileKind::Default,
        );
        profile.notes.push(Note {
            id: "n".into(),
            path: "Folder/n.md".into(),
            markdown: note.into(),
            pinned: true,
            trashed: false,
            modified: 1,
        });
        Content {
            version: zephium_backup::content::CONTENT_VERSION,
            taken_at,
            categories: Categories::default(),
            session: None,
            profiles: vec![profile],
            settings: [("appearance.theme".to_owned(), "dark".to_owned())].into(),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_computer_gets_back_what_the_first_one_saved() {
        let fake = Fake::start(0).await.unwrap();
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());

        let first = computer(&fake, one.path());
        assert!(!first.view().on);
        assert_eq!(login(&first).await, Ok(Found::New));
        assert_eq!(
            first.create("short").await.err(),
            Some(Trouble::UnusablePassword)
        );
        let code = first.create("correct horse battery").await.unwrap();
        // Going back and typing another password takes our own header's place.
        let code = {
            assert_ne!(code.as_str(), "");
            first.create("correct horse battery").await.unwrap()
        };
        assert_eq!(fake.files().len(), 1);
        assert!(!first.view().on, "not before the code is saved");
        first.confirm().await.unwrap();
        assert_eq!(first.view().email, "person@example.com");
        let saved = content(1_000, "a note");
        first
            .put(&saved, "Desk", &Rich::<Plainly>::mark(&saved).unwrap())
            .await
            .unwrap();
        assert_eq!(first.sent(), Some(Rich::<Plainly>::mark(&saved).unwrap()));

        let second = computer(&fake, two.path());
        assert_eq!(login(&second).await, Ok(Found::Existing));
        assert_eq!(
            second.create("another password").await.err(),
            Some(Trouble::Exists)
        );
        assert_eq!(fake.files().len(), 2);
        assert_eq!(
            second.unlock("wrong password here", false).await,
            Err(Trouble::WrongPassword)
        );
        second.unlock(code.as_str(), true).await.unwrap();
        let copies = second.copies().await.unwrap();
        assert_eq!(
            (copies.len(), copies[0].computer.as_str(), copies[0].here),
            (1, "Desk", false)
        );
        let back = second.read(&copies[0].file).await.unwrap();
        assert_eq!(back.encode().unwrap(), saved.encode().unwrap());

        // The account is remembered between runs, secrets sealed.
        let again = computer(&fake, two.path());
        assert!(again.view().on);
        assert_eq!(again.copies().await.unwrap().len(), 1);

        again.change_password("a better password").await.unwrap();
        let fresh = again.new_code().await.unwrap();
        assert_ne!(fresh.as_str(), code.as_str());
        let three = tempfile::tempdir().unwrap();
        let third = computer(&fake, three.path());
        login(&third).await.unwrap();
        assert_eq!(
            third.unlock(code.as_str(), true).await,
            Err(Trouble::WrongCode)
        );
        assert_eq!(
            third.unlock("correct horse battery", false).await,
            Err(Trouble::WrongPassword)
        );
        third.unlock("a better password", false).await.unwrap();

        third.delete_all().await.unwrap();
        assert!(fake.files().is_empty());
        assert!(!third.view().on);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_withdrawn_access_is_shown_and_signing_in_again_mends_it() {
        let fake = Fake::start(0).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let rich = computer(&fake, dir.path());
        login(&rich).await.unwrap();
        rich.create("correct horse battery").await.unwrap();
        rich.confirm().await.unwrap();

        fake.trouble(Trouble_::Revoked);
        assert_eq!(
            rich.put(&content(5, "x"), "Desk", "m").await.err(),
            Some(Trouble::SignedOut)
        );
        assert_eq!(rich.view().trouble, Some(Trouble::SignedOut));
        assert_eq!(login(&rich).await, Ok(Found::Resumed));
        assert_eq!(rich.view().trouble, None);
        rich.put(&content(6, "x"), "Desk", "m").await.unwrap();

        fake.trouble(Trouble_::Full);
        assert_eq!(
            rich.put(&content(7, "y"), "Desk", "m").await.err(),
            Some(Trouble::Full)
        );
        // The copy that was there stays, and stays shown.
        assert_eq!(rich.view().last.unwrap().taken, 6);
        assert_eq!(rich.copies().await.unwrap().len(), 1);

        rich.sign_out().await.unwrap();
        assert!(!rich.view().on);
        assert_eq!(rich.copies().await.err(), Some(Trouble::SignedOut));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_sent_under_a_key_the_drive_no_longer_has() {
        let fake = Fake::start(0).await.unwrap();
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let first = computer(&fake, one.path());
        login(&first).await.unwrap();
        first.create("correct horse battery").await.unwrap();
        first.confirm().await.unwrap();
        // What tells the last content apart is not kept in the open.
        let print = Rich::<Plainly>::mark(&content(1, "x")).unwrap();
        first.put(&content(1, "x"), "Desk", &print).await.unwrap();
        let file = std::fs::read_to_string(one.path().join("account.json")).unwrap();
        assert!(!file.contains(&print));

        // Another computer changes the password: the same key, so copies go on.
        let second = computer(&fake, two.path());
        login(&second).await.unwrap();
        second.unlock("correct horse battery", false).await.unwrap();
        second.change_password("a better password").await.unwrap();
        first.put(&content(2, "y"), "Desk", "m").await.unwrap();

        // Removed from elsewhere, without ending this computer's sign-in.
        let elsewhere = sign_in(&fake).await.unwrap();
        let cloud = Cloud::new(&elsewhere);
        cloud.delete_all().await.unwrap();
        assert_eq!(
            first.put(&content(3, "z"), "Desk", "m").await.err(),
            Some(Trouble::KeyGone)
        );
        assert_eq!(first.view().trouble, Some(Trouble::KeyGone));
        assert!(fake.files().is_empty());

        // Started over there: another key, and still nothing is sent.
        let other = create_vault("a whole new password").unwrap();
        cloud.create_vault_file(&other.header).await.unwrap();
        assert_eq!(
            first.put(&content(4, "z"), "Desk", "m").await.err(),
            Some(Trouble::KeyGone)
        );
        assert_eq!(
            first.change_password("yet another password").await,
            Err(Trouble::KeyGone)
        );
        assert_eq!(fake.files().len(), 1);
    }

    fn headers(fake: &Fake) -> usize {
        fake.files()
            .iter()
            .filter(|(name, _)| name == "rich-vault-1")
            .count()
    }

    async fn turned_on(fake: &Fake, dir: &std::path::Path) -> Rich<Plainly> {
        let rich = computer(fake, dir);
        login(&rich).await.unwrap();
        rich.create("correct horse battery").await.unwrap();
        rich.confirm().await.unwrap();
        rich
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_header_that_will_not_go_now_goes_with_the_next_copy() {
        let fake = Fake::start(0).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let rich = turned_on(&fake, dir.path()).await;

        fake.trouble(Trouble_::KeepsFiles);
        rich.change_password("a better password").await.unwrap();
        assert_eq!(headers(&fake), 2);

        fake.mend();
        rich.put(&content(1, "x"), "Desk", "m").await.unwrap();
        assert_eq!(headers(&fake), 1);
        rich.new_code().await.unwrap();
        assert_eq!(headers(&fake), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn signing_out_or_removing_ends_an_upload_at_once() {
        let fake = Fake::start(0).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let rich = std::sync::Arc::new(turned_on(&fake, dir.path()).await);
        let slow = |rich: &std::sync::Arc<Rich<Plainly>>, taken| {
            let rich = rich.clone();
            tokio::spawn(async move { rich.put(&content(taken, "x"), "Desk", "m").await })
        };
        let under_way = || tokio::time::sleep(std::time::Duration::from_millis(400));
        let soon = std::time::Duration::from_secs(2);

        fake.trouble(Trouble_::Slow(20_000));
        let (first, queued) = (slow(&rich, 1), slow(&rich, 2));
        under_way().await;
        tokio::time::timeout(soon, rich.sign_out())
            .await
            .unwrap()
            .unwrap();
        for put in [first, queued] {
            let ended = tokio::time::timeout(soon, put).await.unwrap().unwrap();
            assert_eq!(ended.err(), Some(Trouble::Cancelled));
        }
        assert!(!rich.view().on);
        assert_eq!(rich.view().trouble, None);
        assert!(!computer(&fake, dir.path()).view().on);

        // Signed in again, then everything removed while a copy goes up.
        fake.mend();
        login(&rich).await.unwrap();
        rich.unlock("correct horse battery", false).await.unwrap();
        fake.trouble(Trouble_::Slow(20_000));
        let put = slow(&rich, 3);
        under_way().await;
        tokio::time::timeout(soon, rich.delete_all())
            .await
            .unwrap()
            .unwrap();
        assert!(put.await.unwrap().is_err());
        assert!(fake.files().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn signing_out_tells_google_nothing() {
        let fake = Fake::start(0).await.unwrap();
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let first = turned_on(&fake, one.path()).await;
        let second = computer(&fake, two.path());
        login(&second).await.unwrap();
        second.unlock("correct horse battery", false).await.unwrap();
        let asked = fake.requests().len();
        first.sign_out().await.unwrap();
        assert_eq!(fake.requests().len(), asked);
        second.put(&content(1, "x"), "Desk", "m").await.unwrap();

        // Removing everything is what ends the access everywhere.
        let third = computer(&fake, one.path());
        login(&third).await.unwrap();
        third.unlock("correct horse battery", false).await.unwrap();
        third.delete_all().await.unwrap();
        assert_eq!(second.copies().await.err(), Some(Trouble::SignedOut));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_sign_in_left_at_the_password_changes_nothing() {
        let fake = Fake::start(0).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let rich = turned_on(&fake, dir.path()).await;

        fake.trouble(Trouble_::Stranger);
        assert_eq!(login(&rich).await, Ok(Found::New));
        assert_eq!(rich.view().email, "person@example.com");
        rich.put(&content(1, "x"), "Desk", "m").await.unwrap();
        assert_eq!(rich.view().trouble, None);
        assert_eq!(rich.copies().await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn the_persons_proxy_carries_every_request_outside_this_computer() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut head = [0; 1024];
        let read = stream.read(&mut head).await.unwrap();
        let _ = stream
            .write_all(
                b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await;
        String::from_utf8_lossy(&head[..read]).into_owned()
    });
    // Another computer's address, so only the proxy can answer for it.
    let mut ends = Endpoints::loopback(1);
    ends.revoke = "http://drive.invalid/revoke".into();
    let session = Session::resume(ends, app(), Zeroizing::new("refresh".into())).unwrap();

    set_proxy(Some(format!("http://127.0.0.1:{port}")));
    let ended = session.sign_out().await;
    set_proxy(None);

    assert!(ended.is_err());
    let head = seen.await.unwrap();
    assert!(
        head.starts_with("POST http://drive.invalid/revoke "),
        "{head}"
    );
}
