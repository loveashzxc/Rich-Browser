//! A Rich account on one computer: signing in, the key, the copies and what is
//! remembered between runs. No window and no stores: the browser hands it the
//! content and takes content back.

use std::path::PathBuf;
use std::sync::{Arc, Mutex as Plain, MutexGuard, PoisonError};

use base64::Engine;
use ring::rand::SecureRandom;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use zephium_backup::content::{Categories, Content};
use zephium_backup::{
    change_password, create_vault, new_recovery_code, open_backup, open_with_code,
    open_with_password, seal_backup, BackupError, BackupId, DataKey, RecoveryCode,
};
use zeroize::Zeroizing;

use crate::{App, Cloud, CopyEntry, DriveError, Endpoints, Session, SignIn, Vault};

/// The shortest encryption password the account takes.
pub const MIN_PASSWORD: usize = 10;

/// Protects the few values kept on this computer. The browser uses the
/// system's protection for the signed-in user.
pub trait Keeper: Send + Sync + 'static {
    /// Seals `secret` under `name`.
    fn seal(&self, name: &str, secret: &[u8]) -> Option<Vec<u8>>;
    /// Opens what was sealed under `name`.
    fn unseal(&self, name: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>>;
}

/// Why something did not happen, in the words the interface has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// This build has no Google client.
    Unavailable,
    /// No network.
    Offline,
    /// Google ended the sign-in.
    SignedOut,
    /// The person did not give the folder permission.
    NoAccess,
    /// No room in the Drive.
    Full,
    /// Google asks to come back later.
    Busy,
    /// The person, or time, ended a sign-in.
    Cancelled,
    /// The password does not open the account.
    WrongPassword,
    /// The recovery code does not open the account.
    WrongCode,
    /// The recovery code has a typo.
    MistypedCode,
    /// The new password is too short or too long.
    UnusablePassword,
    /// A copy or the key header is damaged.
    Damaged,
    /// The Drive already holds an account: its password is asked, not a new
    /// one made.
    Exists,
    /// The key header on the Drive is gone or another one: nothing more is
    /// sent until the person signs in again.
    KeyGone,
    /// Written by a newer Rich Browser.
    Newer,
    /// The copy is larger than one may be.
    TooLarge,
    /// The browser's own data could not be read.
    Unreadable,
    /// The passwords could not be opened for the copy.
    Passwords,
    /// Anything else.
    Failed,
}

impl From<DriveError> for Trouble {
    fn from(error: DriveError) -> Self {
        match error {
            DriveError::Offline => Self::Offline,
            DriveError::SignedOut => Self::SignedOut,
            DriveError::NoAccess => Self::NoAccess,
            DriveError::Full => Self::Full,
            DriveError::Busy => Self::Busy,
            DriveError::Cancelled => Self::Cancelled,
            DriveError::Missing
            | DriveError::Unverified
            | DriveError::TooLarge
            | DriveError::Refused(_) => Self::Failed,
        }
    }
}

impl From<BackupError> for Trouble {
    fn from(error: BackupError) -> Self {
        match error {
            BackupError::WrongPassword => Self::WrongPassword,
            BackupError::WrongCode => Self::WrongCode,
            BackupError::MistypedCode => Self::MistypedCode,
            BackupError::UnusablePassword => Self::UnusablePassword,
            BackupError::NewerVersion => Self::Newer,
            BackupError::Damaged | BackupError::OtherVault | BackupError::OtherBackup => {
                Self::Damaged
            }
            BackupError::TooLarge => Self::TooLarge,
            BackupError::Crypto => Self::Failed,
        }
    }
}

/// The newest copy this computer sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    /// Unix seconds.
    pub taken: u64,
    /// Bytes on the Drive.
    pub size: u64,
}

/// What is written between runs. Secrets are sealed by the [`Keeper`].
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    email: String,
    refresh: String,
    key: String,
    computer: String,
    keep: Categories,
    permit: String,
    last: Option<Last>,
    /// Of the content last sent; sealed, as it is a digest of passwords too.
    fingerprint: String,
    /// Extensions of a restored copy that are not installed here, as id and
    /// name.
    offered: Vec<(String, String)>,
}

/// The account as the interface shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// Whether this build can sign in at all.
    pub available: bool,
    /// Signed in and keeping copies.
    pub on: bool,
    /// Whose Drive.
    pub email: String,
    /// What goes into a copy.
    pub keep: Categories,
    /// The newest copy from this computer.
    pub last: Option<Last>,
    /// What is in the way of the next one.
    pub trouble: Option<Trouble>,
}

/// What a sign-in found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// An account already on this computer is signed in again.
    Resumed,
    /// The Drive holds an account: ask for its password.
    Existing,
    /// Nothing there yet: ask for a new password.
    New,
}

/// One copy, as it can be picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Drive's id.
    pub file: String,
    /// The computer's name.
    pub computer: String,
    /// Unix seconds.
    pub taken: u64,
    /// Whether this computer made it.
    pub here: bool,
}

#[derive(Default)]
struct Live {
    session: Option<Arc<Session>>,
    /// Signed in, not yet unlocked: the address to remember once it is.
    email: String,
    /// Made and shown, waiting for "the code is saved": the key and the file
    /// of its header.
    pending: Option<(DataKey, String)>,
}

/// The account.
pub struct Rich<K> {
    ends: Endpoints,
    app: Option<App>,
    file: PathBuf,
    keeper: K,
    kept: Plain<Kept>,
    trouble: Plain<Option<Trouble>>,
    live: Mutex<Live>,
}

fn guard<T>(mutex: &Plain<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn bytes(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

fn hex(value: &[u8]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn random() -> Result<[u8; 16], Trouble> {
    let mut out = [0; 16];
    ring::rand::SystemRandom::new()
        .fill(&mut out)
        .map_err(|_| Trouble::Failed)?;
    Ok(out)
}

fn usable(password: &str) -> Result<(), Trouble> {
    (password.chars().count() >= MIN_PASSWORD)
        .then_some(())
        .ok_or(Trouble::UnusablePassword)
}

impl<K: Keeper> Rich<K> {
    /// The account remembered in `file`, if any.
    pub fn open(file: PathBuf, keeper: K, ends: Endpoints, app: Option<App>) -> Self {
        let kept = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            ends,
            app,
            file,
            keeper,
            kept: Plain::new(kept),
            trouble: Plain::new(None),
            live: Mutex::new(Live::default()),
        }
    }

    /// What to show.
    pub fn view(&self) -> View {
        let kept = guard(&self.kept);
        View {
            available: self.app.is_some(),
            on: !kept.key.is_empty(),
            email: kept.email.clone(),
            keep: kept.keep,
            last: kept.last,
            trouble: *guard(&self.trouble),
        }
    }

    fn write(&self, change: impl FnOnce(&mut Kept)) -> Result<(), Trouble> {
        let mut kept = guard(&self.kept);
        change(&mut kept);
        let body = serde_json::to_vec(&*kept).map_err(|_| Trouble::Failed)?;
        // Whole or not at all: a half-written file would forget the account.
        let new = self.file.with_extension("new");
        self.file
            .parent()
            .map(std::fs::create_dir_all)
            .transpose()
            .and_then(|_| std::fs::write(&new, body))
            .and_then(|()| std::fs::rename(&new, &self.file))
            .map_err(|_| Trouble::Failed)
    }

    fn unsealed(&self, name: &str, value: &str) -> Option<Zeroizing<Vec<u8>>> {
        self.keeper.unseal(name, &bytes(value)?)
    }

    fn key(&self) -> Result<DataKey, Trouble> {
        let sealed = guard(&self.kept).key.clone();
        let opened = self.unsealed("key", &sealed).ok_or(Trouble::SignedOut)?;
        Ok(DataKey::from_bytes(&opened)?)
    }

    /// The vault the kept key belongs to, for the password permit.
    pub fn vault(&self) -> Option<[u8; 16]> {
        self.key().ok().map(|key| key.vault())
    }

    fn session(&self, live: &mut Live) -> Result<Arc<Session>, Trouble> {
        if let Some(session) = &live.session {
            return Ok(session.clone());
        }
        let app = self.app.clone().ok_or(Trouble::Unavailable)?;
        let sealed = guard(&self.kept).refresh.clone();
        let refresh = self
            .unsealed("refresh", &sealed)
            .and_then(|bytes| String::from_utf8(bytes.to_vec()).ok())
            .ok_or(Trouble::SignedOut)?;
        let session = Arc::new(Session::resume(
            self.ends.clone(),
            app,
            Zeroizing::new(refresh),
        )?);
        live.session = Some(session.clone());
        Ok(session)
    }

    /// No copy could be made at all: shown until one is.
    pub fn blocked(&self, trouble: Trouble) {
        *guard(&self.trouble) = Some(trouble);
    }

    /// Records the outcome of work done for the standing account.
    fn settle<T>(&self, result: Result<T, Trouble>) -> Result<T, Trouble> {
        *guard(&self.trouble) = result.as_ref().err().copied();
        result
    }

    /// Opens the listener of a new sign-in. Show the person its address.
    pub async fn start_sign_in(&self) -> Result<SignIn, Trouble> {
        let app = self.app.clone().ok_or(Trouble::Unavailable)?;
        Ok(SignIn::start(self.ends.clone(), app).await?)
    }

    /// Waits for the person and looks at what their Drive holds.
    pub async fn finish_sign_in(&self, sign_in: SignIn, page: &str) -> Result<Found, Trouble> {
        let session = Arc::new(sign_in.finish(page).await?);
        let email = session.account().await?.email;
        let header = Cloud::new(&session).vault().await?.map(|v| v.header);
        let mut live = self.live.lock().await;
        live.pending = None;
        live.email = email.clone();
        live.session = Some(session.clone());
        // The same person signing in again keeps their key.
        let same = guard(&self.kept).email == email
            && self.key().is_ok_and(|key| {
                header
                    .as_deref()
                    .is_some_and(|header| zephium_backup::belongs(header, &key))
            });
        if same {
            self.remember_sign_in(&session)?;
            *guard(&self.trouble) = None;
            return Ok(Found::Resumed);
        }
        Ok(if header.is_some() {
            Found::Existing
        } else {
            Found::New
        })
    }

    fn remember_sign_in(&self, session: &Session) -> Result<(), Trouble> {
        let sealed = self
            .keeper
            .seal("refresh", session.refresh_token().as_bytes())
            .ok_or(Trouble::Failed)?;
        self.write(|kept| kept.refresh = text(&sealed))
    }

    /// A new account: its password, and the code to show once. It is on only
    /// after [`Rich::confirm`].
    pub async fn create(&self, password: &str) -> Result<RecoveryCode, Trouble> {
        usable(password)?;
        let mut live = self.live.lock().await;
        let session = live.session.clone().ok_or(Trouble::SignedOut)?;
        let cloud = Cloud::new(&session);
        let vault = create_vault(password)?;
        let file = match live.pending.as_ref() {
            // Our own, not yet confirmed: the new one takes its place.
            Some((_, own)) => cloud.replace_vault(own, &vault.header).await?,
            None => cloud
                .create_vault_file(&vault.header)
                .await?
                .ok_or(Trouble::Exists)?,
        };
        live.pending = Some((vault.key, file));
        Ok(vault.code)
    }

    /// The person has the code: the account is on.
    pub async fn confirm(&self) -> Result<(), Trouble> {
        let mut live = self.live.lock().await;
        let (key, _) = live.pending.take().ok_or(Trouble::Failed)?;
        self.turn_on(&live, &key)
    }

    /// Opens the account found on the Drive with its password or, with `code`,
    /// its recovery code.
    pub async fn unlock(&self, secret: &str, code: bool) -> Result<(), Trouble> {
        let live = self.live.lock().await;
        let session = live.session.clone().ok_or(Trouble::SignedOut)?;
        let header = Cloud::new(&session)
            .vault()
            .await?
            .ok_or(Trouble::Damaged)?
            .header;
        let key = if code {
            open_with_code(&header, secret)?
        } else {
            open_with_password(&header, secret)?
        };
        self.turn_on(&live, &key)
    }

    fn turn_on(&self, live: &Live, key: &DataKey) -> Result<(), Trouble> {
        let session = live.session.as_ref().ok_or(Trouble::SignedOut)?;
        let sealed_key = self
            .keeper
            .seal("key", &key.to_bytes())
            .ok_or(Trouble::Failed)?;
        let computer = hex(&random()?);
        let email = live.email.clone();
        self.remember_sign_in(session)?;
        self.write(|kept| {
            kept.email = email;
            kept.key = text(&sealed_key);
            if kept.computer.is_empty() {
                kept.computer = computer;
            }
            kept.permit.clear();
            kept.last = None;
            kept.fingerprint.clear();
        })?;
        *guard(&self.trouble) = None;
        Ok(())
    }

    /// Changes what goes into a copy.
    pub fn set_keep(&self, keep: Categories) -> Result<(), Trouble> {
        self.write(|kept| {
            kept.keep = keep;
            if !keep.passwords {
                kept.permit.clear();
            }
        })
    }

    /// The kept permission to copy passwords, as the browser sealed it.
    pub fn permit(&self) -> Option<Vec<u8>> {
        Some(guard(&self.kept).permit.clone())
            .filter(|permit| !permit.is_empty())
            .and_then(|permit| bytes(&permit))
    }

    /// Keeps a permission to copy passwords.
    pub fn set_permit(&self, sealed: &[u8]) -> Result<(), Trouble> {
        self.write(|kept| kept.permit = text(sealed))
    }

    /// What tells the content of the last copy from any other.
    pub fn sent(&self) -> Option<String> {
        let sealed = guard(&self.kept).fingerprint.clone();
        let print = self.unsealed("fingerprint", &sealed)?;
        String::from_utf8(print.to_vec()).ok()
    }

    /// The extensions still to be offered after a restore.
    pub fn offered(&self) -> Vec<(String, String)> {
        guard(&self.kept).offered.clone()
    }

    /// Remembers which extensions to offer; an empty list forgets them.
    pub fn set_offered(&self, offered: Vec<(String, String)>) -> Result<(), Trouble> {
        self.write(|kept| kept.offered = offered)
    }

    /// The same mark for some content.
    pub fn mark(content: &Content) -> Result<String, Trouble> {
        Ok(hex(&content.fingerprint()?))
    }

    fn computer(&self) -> Result<[u8; 16], Trouble> {
        let computer = guard(&self.kept).computer.clone();
        u128::from_str_radix(&computer, 16)
            .map(u128::to_be_bytes)
            .map_err(|_| Trouble::Failed)
    }

    /// Sends a copy made from `content` on a computer called `name`.
    pub async fn put(&self, content: &Content, name: &str) -> Result<Last, Trouble> {
        let mut live = self.live.lock().await;
        let result = self.send(&mut live, content, name).await;
        self.settle(result)
    }

    async fn send(&self, live: &mut Live, content: &Content, name: &str) -> Result<Last, Trouble> {
        let session = self.session(live)?;
        let key = self.key()?;
        let computer = self.computer()?;
        let cloud = Cloud::new(&session);
        // A copy under a key no header opens is a copy nobody can read.
        Self::own_vault(&cloud, &key).await?;
        let id = BackupId {
            computer,
            backup: random()?,
        };
        let sealed = seal_backup(&key, id, &content.encode()?)?;
        // Under an id no copy can have.
        let named = seal_backup(
            &key,
            BackupId {
                computer,
                backup: [0; 16],
            },
            name.as_bytes(),
        )?;
        let entry = cloud
            .put_copy(id, content.taken_at, &sealed, &named)
            .await?;
        let last = Last {
            taken: entry.taken,
            size: entry.size,
        };
        let print = self
            .keeper
            .seal("fingerprint", Self::mark(content)?.as_bytes())
            .ok_or(Trouble::Failed)?;
        self.write(|kept| {
            kept.last = Some(last);
            kept.fingerprint = text(&print);
        })?;
        // Old copies go only now that a new one is there; one that would not
        // go can go next time.
        let _ = cloud.prune(computer, content.taken_at).await;
        Ok(last)
    }

    /// The header on the Drive, if it is still the one of the kept key.
    async fn own_vault(cloud: &Cloud<'_>, key: &DataKey) -> Result<Vault, Trouble> {
        cloud
            .vault()
            .await?
            .filter(|vault| zephium_backup::belongs(&vault.header, key))
            .ok_or(Trouble::KeyGone)
    }

    fn listed(key: &DataKey, here: [u8; 16], copy: &CopyEntry) -> Listed {
        let named = BackupId {
            computer: copy.id.computer,
            backup: [0; 16],
        };
        Listed {
            file: copy.file.clone(),
            computer: open_backup(key, named, &copy.computer)
                .ok()
                .and_then(|name| String::from_utf8(name.to_vec()).ok())
                .unwrap_or_default(),
            taken: copy.taken,
            here: copy.id.computer == here,
        }
    }

    /// The copies of every computer, newest first.
    pub async fn copies(&self) -> Result<Vec<Listed>, Trouble> {
        let mut live = self.live.lock().await;
        let session = self.session(&mut live)?;
        let key = self.key()?;
        let here = self.computer()?;
        Ok(Cloud::new(&session)
            .copies()
            .await?
            .iter()
            .map(|copy| Self::listed(&key, here, copy))
            .collect())
    }

    /// Fetches and opens one copy. Nothing of a damaged one comes back.
    pub async fn read(&self, file: &str) -> Result<Content, Trouble> {
        let mut live = self.live.lock().await;
        let session = self.session(&mut live)?;
        let key = self.key()?;
        let cloud = Cloud::new(&session);
        let copy = cloud
            .copies()
            .await?
            .into_iter()
            .find(|copy| copy.file == file)
            .ok_or(Trouble::Failed)?;
        let sealed = cloud.copy(&copy).await?;
        Ok(Content::decode(&open_backup(&key, copy.id, &sealed)?)?)
    }

    /// The same key under a new password.
    pub async fn change_password(&self, password: &str) -> Result<(), Trouble> {
        usable(password)?;
        let mut live = self.live.lock().await;
        let session = self.session(&mut live)?;
        let key = self.key()?;
        let cloud = Cloud::new(&session);
        let vault = Self::own_vault(&cloud, &key).await?;
        cloud
            .replace_vault(
                &vault.file,
                &change_password(&vault.header, &key, password)?,
            )
            .await?;
        Ok(())
    }

    /// A new recovery code; the old one stops working.
    pub async fn new_code(&self) -> Result<RecoveryCode, Trouble> {
        let mut live = self.live.lock().await;
        let session = self.session(&mut live)?;
        let key = self.key()?;
        let cloud = Cloud::new(&session);
        let vault = Self::own_vault(&cloud, &key).await?;
        let (header, code) = new_recovery_code(&vault.header, &key)?;
        cloud.replace_vault(&vault.file, &header).await?;
        Ok(code)
    }

    /// Removes every copy and the key from the Drive, then signs out.
    pub async fn delete_all(&self) -> Result<(), Trouble> {
        {
            let mut live = self.live.lock().await;
            let session = self.session(&mut live)?;
            Cloud::new(&session).delete_all().await?;
        }
        self.sign_out().await
    }

    /// Forgets the account on this computer. Without a network Google is not
    /// told, and the sign-in still ends here.
    pub async fn sign_out(&self) -> Result<(), Trouble> {
        let mut live = self.live.lock().await;
        if let Ok(session) = self.session(&mut live) {
            let _ = session.sign_out().await;
        }
        *live = Live::default();
        *guard(&self.trouble) = None;
        self.write(|kept| {
            *kept = Kept {
                computer: std::mem::take(&mut kept.computer),
                ..Kept::default()
            };
        })
    }
}
