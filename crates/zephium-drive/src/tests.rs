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
    cloud.put_vault(&vault.header).await.unwrap();
    let sealed = seal_backup(&vault.key, id(1), b"everything").unwrap();
    cloud
        .put_copy(id(1), 1_000, &sealed, b"name")
        .await
        .unwrap();

    // A clean computer: the same person, the same password.
    let second = sign_in(&fake).await.unwrap();
    let cloud = Cloud::new(&second);
    let header = cloud.vault().await.unwrap().unwrap();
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
async fn a_new_key_header_replaces_the_old_and_old_copies_expire() {
    let fake = Fake::start(0).await.unwrap();
    let session = sign_in(&fake).await.unwrap();
    let cloud = Cloud::new(&session);
    cloud.put_vault(b"old header").await.unwrap();
    cloud.put_vault(b"new header").await.unwrap();
    assert_eq!(cloud.vault().await.unwrap().unwrap(), b"new header");
    assert_eq!(fake.files().len(), 1);

    let now = 100 * 86_400;
    for (n, taken) in [
        (1, now - 40 * 86_400),
        (2, now - 35 * 86_400),
        (3, now - 60),
    ] {
        cloud.put_copy(id(n), taken, b"sealed", b"").await.unwrap();
    }
    assert_eq!(cloud.prune(now).await.unwrap(), 2);
    let left = cloud.copies().await.unwrap();
    assert_eq!((left.len(), left[0].id.backup), (1, [3; 16]));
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
        assert!(!first.view().on, "not before the code is saved");
        first.confirm().await.unwrap();
        assert_eq!(first.view().email, "person@example.com");
        let saved = content(1_000, "a note");
        first.put(&saved, "Desk").await.unwrap();
        assert_eq!(first.sent(), Some(Rich::<Plainly>::mark(&saved).unwrap()));

        let second = computer(&fake, two.path());
        assert_eq!(login(&second).await, Ok(Found::Existing));
        assert_eq!(
            second.create("another password").await.err(),
            Some(Trouble::Failed)
        );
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
            rich.put(&content(5, "x"), "Desk").await.err(),
            Some(Trouble::SignedOut)
        );
        assert_eq!(rich.view().trouble, Some(Trouble::SignedOut));
        assert_eq!(login(&rich).await, Ok(Found::Resumed));
        assert_eq!(rich.view().trouble, None);
        rich.put(&content(6, "x"), "Desk").await.unwrap();

        fake.trouble(Trouble_::Full);
        assert_eq!(
            rich.put(&content(7, "y"), "Desk").await.err(),
            Some(Trouble::Full)
        );
        // The copy that was there stays, and stays shown.
        assert_eq!(rich.view().last.unwrap().taken, 6);
        assert_eq!(rich.copies().await.unwrap().len(), 1);

        rich.sign_out().await.unwrap();
        assert!(!rich.view().on);
        assert_eq!(rich.copies().await.err(), Some(Trouble::SignedOut));
    }
}
