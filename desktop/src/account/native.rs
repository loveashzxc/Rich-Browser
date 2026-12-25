//! Windows: the account's state between commands, collecting a copy from the
//! stores, putting one back, and the clock that keeps the copy current.
use super::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{oneshot, Notify};
use zephium_app::{Command, Handle};
use zephium_backup::content::{Categories, Content, Extension, Note};
use zephium_backup::schedule::Cadence;
use zephium_core::notes::StoredNote;
use zephium_core::session::PersistedKind;
use zephium_credentials::passwords::{keep, kept, BackupPermit, Zeroizing};
use zephium_drive::rich::{Found, Keeper, Rich, Trouble, View};
use zephium_drive::{App, Endpoints, SignIn};
use zephium_store::{BackupProfiles, BackupRefusal};

use crate::{emit_to_privileged, menu_text, passwords, MAIN_LABEL};

/// The first look comes soon after the start; then every few minutes.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_secs(300);
/// The longest a quit waits for the last copy.
const AT_QUIT: Duration = Duration::from_secs(5);
/// How long what a restore brought back stays on screen before the browser
/// starts again.
const RESTART_AFTER: Duration = Duration::from_secs(10);
/// A restore is in: nothing is copied from here until the next start.
static RESTORED: AtomicBool = AtomicBool::new(false);
/// That restart was called off: tabs stay unsaved until one happens.
static RESTART_HELD: AtomicBool = AtomicBool::new(false);
/// How long an answered sign-in's tab has to arrive at its address.
const ANSWER_ARRIVES: Duration = Duration::from_secs(30);
/// The longest a store or the notes folder may take to answer.
const ANSWER: Duration = Duration::from_secs(60);

struct Dpapi;

impl Keeper for Dpapi {
    fn seal(&self, name: &str, secret: &[u8]) -> Option<Vec<u8>> {
        keep(name, secret).ok()
    }
    fn unseal(&self, name: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        kept(name, sealed).ok()
    }
}

#[derive(Default)]
struct Ui {
    step: AccountStep,
    cancel: Option<Arc<Notify>>,
    saving: bool,
    cadence: Cadence,
    /// The mark of the content at the last look.
    seen: Option<String>,
    /// The copy the person is looking at.
    held: Option<Content>,
}

struct Account {
    rich: Rich<Dpapi>,
    ui: Mutex<Ui>,
}

impl Account {
    fn ui(&self) -> MutexGuard<'_, Ui> {
        self.ui.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The endpoints and client of this build. A test build can be pointed at the
/// stand-in Google on this computer.
fn google() -> (Endpoints, Option<App>) {
    #[cfg(feature = "account-fake")]
    if let Some(port) = std::env::var("RICH_FAKE_GOOGLE")
        .ok()
        .and_then(|port| port.parse().ok())
    {
        return (
            Endpoints::loopback(port),
            Some(App {
                client_id: "rich-test".into(),
                client_secret: None,
            }),
        );
    }
    (Endpoints::google(), App::from_build())
}

pub(crate) fn install(app: &AppHandle, data_dir: &Path) {
    let (ends, client) = google();
    let account = Arc::new(Account {
        rich: Rich::open(
            data_dir.join("account").join("account.json"),
            Dpapi,
            ends,
            client,
        ),
        ui: Mutex::default(),
    });
    app.manage(account.clone());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        while !crate::shutdown_started(&app) {
            look(&app, &account).await;
            tokio::time::sleep(LOOK).await;
        }
    });
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

fn keep_of(value: Categories) -> AccountKeep {
    AccountKeep {
        passwords: value.passwords,
        tabs: value.tabs,
        bookmarks: value.bookmarks,
        settings: value.settings,
        notes: value.notes,
        extensions: value.extensions,
        history: value.history,
    }
}

fn categories(value: AccountKeep) -> Categories {
    Categories {
        passwords: value.passwords,
        tabs: value.tabs,
        bookmarks: value.bookmarks,
        settings: value.settings,
        notes: value.notes,
        extensions: value.extensions,
        history: value.history,
    }
}

fn trouble(value: Trouble) -> AccountTrouble {
    match value {
        Trouble::Unavailable => AccountTrouble::Unavailable,
        Trouble::Offline => AccountTrouble::Offline,
        Trouble::SignedOut => AccountTrouble::SignedOut,
        Trouble::NoAccess => AccountTrouble::NoAccess,
        Trouble::Full => AccountTrouble::Full,
        Trouble::Busy => AccountTrouble::Busy,
        Trouble::Cancelled => AccountTrouble::Cancelled,
        Trouble::WrongPassword => AccountTrouble::WrongPassword,
        Trouble::WrongCode => AccountTrouble::WrongCode,
        Trouble::MistypedCode => AccountTrouble::MistypedCode,
        Trouble::UnusablePassword => AccountTrouble::UnusablePassword,
        Trouble::Damaged => AccountTrouble::Damaged,
        Trouble::Newer => AccountTrouble::Newer,
        Trouble::KeyGone => AccountTrouble::KeyGone,
        Trouble::TooLarge => AccountTrouble::TooLarge,
        Trouble::Unreadable => AccountTrouble::Unreadable,
        Trouble::Passwords => AccountTrouble::Passwords,
        // Only making an account meets one; it asks for the password instead.
        Trouble::Exists | Trouble::Failed => AccountTrouble::Failed,
    }
}

fn view(account: &Account) -> AccountView {
    let view = account.rich.view();
    let permitted = account.rich.permit().is_some();
    let ui = account.ui();
    let mut keep = keep_of(view.keep);
    // Without the Windows Hello permission no password goes anywhere, and the
    // switch says so.
    keep.passwords &= permitted || !view.on;
    AccountView {
        available: view.available,
        on: view.on,
        email: view.email,
        keep,
        last_taken: view
            .last
            .map(|last| last.taken.try_into().unwrap_or(u32::MAX)),
        last_size: view
            .last
            .map_or(0, |last| last.size.try_into().unwrap_or(u32::MAX)),
        trouble: view.trouble.map(trouble),
        saving: ui.saving,
        restart_held: RESTART_HELD.load(Ordering::Acquire),
        step: ui.step.clone(),
        offered: account
            .rich
            .offered()
            .into_iter()
            .map(|(id, name)| AccountExtension { id, name })
            .collect(),
    }
}

fn publish(app: &AppHandle, account: &Account) {
    let event = AccountChanged(view(account));
    emit_to_privileged(app, MAIN_LABEL, "zephium:account-changed", &event);
}

fn step(app: &AppHandle, account: &Account, step: AccountStep) {
    account.ui().step = step;
    publish(app, account);
}

/// Waits for an answer however long it takes. The outer `None`: none will come.
async fn answered<T: Send + 'static>(
    ask: impl FnOnce(Box<dyn FnOnce(Option<T>) + Send>),
) -> Option<Option<T>> {
    let (send, receive) = oneshot::channel();
    ask(Box::new(move |answer| {
        let _ = send.send(answer);
    }));
    receive.await.ok()
}

/// One answer of a store or of the notes folder, given up on after a while.
async fn wait<T: Send + 'static>(
    ask: impl FnOnce(Box<dyn FnOnce(Option<T>) + Send>),
) -> Result<T, Trouble> {
    tokio::time::timeout(ANSWER, answered(ask))
        .await
        .ok()
        .flatten()
        .flatten()
        .ok_or(Trouble::Failed)
}

/// Passwords stay behind quietly only where the switch shows it: a kept
/// permission that no longer opens is a trouble.
fn passwords_go(wanted: bool, recorded: bool, opened: bool) -> Result<bool, Trouble> {
    if wanted && recorded && !opened {
        return Err(Trouble::Passwords);
    }
    Ok(wanted && opened)
}

/// What the person chose to keep, and for passwords the permit that opens them.
fn chosen(account: &Account) -> Result<(Categories, Option<BackupPermit>), Trouble> {
    let mut keep = account.rich.view().keep;
    let recorded = account.rich.permit();
    let permit = recorded
        .as_deref()
        .zip(account.rich.vault())
        .and_then(|(sealed, vault)| BackupPermit::unseal(sealed, vault));
    keep.passwords = passwords_go(keep.passwords, recorded.is_some(), permit.is_some())?;
    Ok((keep, permit))
}

fn refused(refusal: BackupRefusal) -> Trouble {
    match refusal {
        BackupRefusal::Unreadable => Trouble::Unreadable,
        BackupRefusal::Passwords => Trouble::Passwords,
    }
}

/// What the stores and the extensions hold of the chosen parts.
async fn from_store(
    app: &AppHandle,
    chosen: Categories,
    permit: Option<BackupPermit>,
) -> Result<Content, Trouble> {
    let store = crate::APP_STORE.get().ok_or(Trouble::Failed)?;
    let mut content = wait(|done| {
        store.backup_collect(chosen, permit, |found| done(Some(found)));
    })
    .await?
    .map_err(refused)?;
    if chosen.extensions {
        let extensions = app.state::<crate::webext::WebExtensions>();
        for profile in &mut content.profiles {
            profile.extensions = extensions
                .installed(profile.id)
                .into_iter()
                .map(|(id, name)| Extension { id, name })
                .collect();
        }
    }
    Ok(content)
}

/// Everything the person chose to keep, as it stands now.
async fn collect(
    app: &AppHandle,
    chosen: Categories,
    permit: Option<BackupPermit>,
) -> Result<Content, Trouble> {
    let mut content = from_store(app, chosen, permit).await?;
    if chosen.notes {
        let folders = app
            .try_state::<crate::notes::NoteFolders>()
            .ok_or(Trouble::Failed)?;
        for profile in &mut content.profiles {
            let notes: Vec<StoredNote> = wait(|done| folders.0.export(profile.id, done)).await?;
            profile.notes = notes
                .into_iter()
                .map(|note| Note {
                    id: note.id,
                    path: note.path,
                    markdown: note.markdown,
                    pinned: note.pinned,
                    trashed: note.trashed,
                    modified: note.modified,
                })
                .collect();
        }
    }
    content.taken_at = now();
    Ok(content)
}

/// What a look compares: it changes whenever the next copy would, and costs no
/// opening of passwords and no reading of notes.
async fn sign(app: &AppHandle, account: &Account) -> Result<String, Trouble> {
    let (chosen, _) = chosen(account)?;
    let rows = Categories {
        passwords: false,
        history: false,
        ..chosen
    };
    let content = from_store(app, rows, None).await?;
    let mut mark = Rich::<Dpapi>::mark(&content)?;
    if chosen.passwords || chosen.history {
        let store = crate::APP_STORE.get().ok_or(Trouble::Failed)?;
        mark.push_str(
            &wait(|done| {
                store.backup_digest(chosen.passwords, chosen.history, |found| done(Some(found)));
            })
            .await?
            .map_err(refused)?,
        );
    }
    if chosen.notes {
        let folders = app
            .try_state::<crate::notes::NoteFolders>()
            .ok_or(Trouble::Failed)?;
        for profile in &content.profiles {
            mark.push_str(&wait(|done| folders.0.state(profile.id, done)).await?);
        }
    }
    Ok(mark)
}

/// Collects and sends. The mark is taken first, so what changes meanwhile is
/// seen at the next look.
async fn send(app: &AppHandle, account: &Account) -> Result<(), Trouble> {
    let taken = async {
        let mark = sign(app, account).await?;
        let (chosen, permit) = chosen(account)?;
        Ok((mark, collect(app, chosen, permit).await?))
    };
    let (mark, content) = match taken.await {
        Ok(taken) => taken,
        // No copy can be made: the person is told rather than left without.
        Err(error) => {
            account.rich.blocked(error);
            return Err(error);
        }
    };
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    account.rich.put(&content, &name, &mark).await?;
    let mut ui = account.ui();
    ui.seen = Some(mark);
    ui.cadence.copied(content.taken_at);
    Ok(())
}

/// Sends what changed since the last copy, then lets the quit go on. The
/// windows are gone first, and the wait is short.
pub(crate) fn before_quit(app: &AppHandle, quit: impl FnOnce() + Send + 'static) {
    static QUITTING: AtomicBool = AtomicBool::new(false);
    let Some(account) = app.try_state::<Arc<Account>>() else {
        return quit();
    };
    let account = account.inner().clone();
    if !copying(&account.rich.view()) || RESTORED.load(Ordering::Acquire) {
        return quit();
    }
    // A second request waits for the first one's quit.
    if QUITTING.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::hide_windows_for_shutdown(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let last = async {
            if account.rich.sent() != Some(sign(&app, &account).await?) {
                send(&app, &account).await?;
            }
            Ok::<_, Trouble>(())
        };
        // One that does not make it is sent after the next start.
        let _ = tokio::time::timeout(AT_QUIT, last).await;
        quit();
    });
}

/// Nothing more is sent until the person signs in again.
fn stopped(trouble: Option<Trouble>) -> bool {
    matches!(trouble, Some(Trouble::SignedOut | Trouble::KeyGone))
}

/// Whether copies are being made. Where a dialog stands is no reason not to.
fn copying(view: &View) -> bool {
    view.on && !stopped(view.trouble)
}

/// Whether what stands now is a change to send. The first look after a start
/// compares with what was sent, and nothing sent yet is a change.
fn changed(seen: Option<&str>, sent: Option<&str>, mark: &str) -> bool {
    seen != Some(mark) && (seen.is_some() || sent != Some(mark))
}

/// A copy now, because the person asked or something just changed for good.
async fn save(app: &AppHandle, account: &Account) -> Result<(), Trouble> {
    account.ui().saving = true;
    publish(app, account);
    let result = send(app, account).await;
    {
        let mut ui = account.ui();
        ui.saving = false;
        if result.is_err() {
            // Tried again at a later look.
            ui.cadence.change(now());
        }
    }
    publish(app, account);
    result
}

/// The clock: sends a copy once the changes have settled.
async fn look(app: &AppHandle, account: &Account) {
    if !copying(&account.rich.view()) || RESTORED.load(Ordering::Acquire) {
        return;
    }
    let mark = match sign(app, account).await {
        Ok(mark) => mark,
        Err(error) => {
            account.rich.blocked(error);
            // Tried again, which also takes the trouble away once it passes.
            account.ui().cadence.change(now());
            return publish(app, account);
        }
    };
    let due = {
        let sent = account.rich.sent();
        let mut ui = account.ui();
        if changed(ui.seen.as_deref(), sent.as_deref(), &mark) {
            ui.cadence.change(now());
        }
        ui.seen = Some(mark);
        ui.cadence.due().is_some_and(|at| at <= now())
    };
    if due {
        let _ = send(app, account).await;
        publish(app, account);
    }
}

/// Asks Windows Hello once whether passwords may go into this account.
async fn allow_passwords(caller: &WebviewWindow, account: &Account) {
    if !account.rich.view().keep.passwords || account.rich.permit().is_some() {
        return;
    }
    let Some(vault) = account.rich.vault() else {
        return;
    };
    let text = menu_text::message(
        "account_hello_passwords",
        "Let Rich Browser keep your passwords in your encrypted copy",
    );
    let permit = passwords::backup_permit(caller, vault, text).await;
    if let Some(sealed) = permit.and_then(|permit| permit.sealed().ok()) {
        let _ = account.rich.set_permit(&sealed);
    }
}

/// Opens an address this side built, in a tab or in the usual browser.
fn open(app: &AppHandle, url: &str, external: bool) -> bool {
    if !external {
        return app.state::<Handle>().dispatch(Command::OpenUrl {
            input: url.to_owned(),
            new_tab: true,
        });
    }
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let url = HSTRING::from(url);
    // SAFETY: a terminated address for the plain "open" verb; ShellExecute
    // reports success as any value above 32.
    let result = unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
    result.0 as isize > 32
}

/// The page Google sends the browser back to.
fn signed_in_page() -> String {
    let text = menu_text::message(
        "account_signed_in_page",
        "Done. You can close this tab and go back to Rich Browser.",
    )
    .replace('&', "&amp;")
    .replace('<', "&lt;");
    format!(
        "<!doctype html><meta charset=\"utf-8\"><meta name=\"color-scheme\" content=\"light dark\">\
         <title>Rich Browser</title><body style=\"font:17px system-ui;padding:64px\"><p>{text}</p>"
    )
}

/// The rest of a sign-in, while the person is at Google.
async fn finish(
    caller: WebviewWindow,
    account: Arc<Account>,
    sign_in: SignIn,
    cancel: Arc<Notify>,
) {
    let app = caller.app_handle().clone();
    let page = signed_in_page();
    let address = sign_in.answer_address();
    let found = tokio::select! {
        found = account.rich.finish_sign_in(sign_in, &page) => found,
        () = cancel.notified() => {
            app.state::<Handle>().dispatch(Command::SignInOver(address));
            return;
        }
    };
    // The shell forgets the address when the tab arrives; this covers one that
    // never does, and a sign-in that failed.
    let (handle, late) = (app.clone(), found.is_ok());
    tauri::async_runtime::spawn(async move {
        if late {
            tokio::time::sleep(ANSWER_ARRIVES).await;
        }
        handle
            .state::<Handle>()
            .dispatch(Command::SignInOver(address));
    });
    let next = match found {
        Ok(Found::Resumed) => AccountStep::Idle,
        Ok(Found::Existing) => AccountStep::Password { existing: true },
        Ok(Found::New) => AccountStep::Password { existing: false },
        Err(error) => AccountStep::Failed {
            trouble: trouble(error),
        },
    };
    let resumed = matches!(found, Ok(Found::Resumed));
    step(&app, &account, next);
    if resumed {
        let _ = save(&app, &account).await;
    }
}

fn counts(content: &Content) -> AccountCounts {
    let mut counts = AccountCounts::default();
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    if let Some(session) = &content.session {
        counts.spaces = count(session.spaces.len());
        counts.tabs = count(
            session
                .items
                .iter()
                .filter(|item| matches!(item.kind, PersistedKind::Tab { .. }))
                .count(),
        );
    }
    for profile in &content.profiles {
        counts.passwords += count(profile.passwords.len());
        counts.bookmarks += count(
            profile
                .bookmarks
                .iter()
                .filter(|bookmark| bookmark.url.is_some())
                .count(),
        );
        counts.notes += count(profile.notes.len() + profile.tasks.len());
        counts.extensions += count(profile.extensions.len());
    }
    counts
}

fn holds(content: &Content) -> AccountKeep {
    keep_of(content.categories)
}

async fn resume(app: &AppHandle) {
    let _ = app.state::<Handle>().dispatch(Command::ResumeSession);
}

/// Puts the chosen parts of the held copy back. On success the session stays
/// held, so the closing browser does not write over it, until the restart.
async fn restore(
    caller: &WebviewWindow,
    account: &Arc<Account>,
    wanted: AccountKeep,
    save_first: bool,
) -> Result<AccountReply, Trouble> {
    let app = caller.app_handle();
    let content = account.ui().held.clone().ok_or(Trouble::Failed)?;
    if save_first {
        // Said, and left to the person: a restore is most needed just then.
        if let Err(error) = save(app, account).await {
            return Ok(AccountReply::SaveFailed {
                trouble: trouble(error),
            });
        }
    }
    let mut chosen = categories(wanted);
    let held = content.categories;
    chosen.passwords &= held.passwords;
    chosen.tabs &= held.tabs;
    chosen.bookmarks &= held.bookmarks;
    chosen.settings &= held.settings;
    chosen.notes &= held.notes;
    chosen.extensions &= held.extensions;
    chosen.history &= held.history;
    let store = crate::APP_STORE.get().ok_or(Trouble::Failed)?;
    let (send_held, held_now) = std::sync::mpsc::sync_channel(1);
    if !app
        .state::<Handle>()
        .dispatch(Command::HoldSession(send_held))
    {
        return Err(Trouble::Failed);
    }
    let stopped = tokio::task::spawn_blocking(move || held_now.recv_timeout(ANSWER).is_ok()).await;
    if !stopped.unwrap_or(false) {
        resume(app).await;
        return Err(Trouble::Failed);
    }
    let shared = Arc::new(content.clone());
    let partly = |_| AccountReply::Restored {
        counts: AccountCounts::default(),
        extensions: Vec::new(),
        partial: true,
    };
    // From here the stored session belongs to the restore: the shell is not
    // resumed, and only a restart follows, whether all of it came back or not.
    let reply = match answered(|done| {
        store.backup_profiles(shared, done);
    })
    .await
    {
        // Refused before anything was touched: the tabs are saved again.
        Some(None) => {
            resume(app).await;
            return Err(Trouble::Failed);
        }
        Some(Some(matched)) => put_back(app, store, content, chosen, matched)
            .await
            .unwrap_or_else(partly),
        // No answer: the store may yet take the restore, so only a restart is safe.
        None => partly(Trouble::Failed),
    };
    if let AccountReply::Restored { extensions, .. } = &reply {
        let offered = extensions
            .iter()
            .map(|extension| (extension.id.clone(), extension.name.clone()))
            .collect();
        let _ = account.rich.set_offered(offered);
    }
    account.ui().held = None;
    // Tabs are not saved until a restart, so the restart is not left to chance.
    RESTORED.store(true, Ordering::Release);
    restart_soon(app, account);
    Ok(reply)
}

fn restart_soon(app: &AppHandle, account: &Arc<Account>) {
    let (app, account) = (app.clone(), account.clone());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(RESTART_AFTER).await;
        let (handle, kept) = (app.clone(), account.clone());
        if !crate::relaunch::restart(app.clone(), move || hold(&handle, &kept)) {
            hold(&app, &account);
        }
    });
}

/// Says that the restart did not happen.
fn hold(app: &AppHandle, account: &Account) {
    RESTART_HELD.store(true, Ordering::Release);
    publish(app, account);
}

async fn put_back(
    app: &AppHandle,
    store: &Arc<zephium_store::SqliteStore>,
    content: Content,
    chosen: Categories,
    matched: BackupProfiles,
) -> Result<AccountReply, Trouble> {
    let extensions = app.state::<crate::webext::WebExtensions>();
    let mut missing: Vec<AccountExtension> = Vec::new();
    let mut notes = 0;
    for profile in &content.profiles {
        let Some(local) = matched.get(profile.id) else {
            continue;
        };
        if chosen.extensions {
            let here = extensions.installed(local);
            for extension in &profile.extensions {
                if !here.iter().any(|(id, _)| *id == extension.id)
                    && !missing.iter().any(|other| other.id == extension.id)
                {
                    missing.push(AccountExtension {
                        id: extension.id.clone(),
                        name: extension.name.clone(),
                    });
                }
            }
        }
        if chosen.notes && !profile.notes.is_empty() {
            let folders = app
                .try_state::<crate::notes::NoteFolders>()
                .ok_or(Trouble::Failed)?;
            let back = profile
                .notes
                .iter()
                .map(|note| StoredNote {
                    id: note.id.clone(),
                    path: note.path.clone(),
                    markdown: note.markdown.clone(),
                    pinned: note.pinned,
                    trashed: note.trashed,
                    modified: note.modified,
                })
                .collect();
            notes += answered(|done| folders.0.restore(local, back, done))
                .await
                .flatten()
                .ok_or(Trouble::Failed)?;
        }
    }
    let spaces = content.session.as_ref().filter(|_| chosen.tabs);
    let spaces = spaces.map_or(0, |session| session.spaces.len());
    let restored = answered(|done| {
        store.backup_restore(content, chosen, matched, done);
    })
    .await
    .flatten()
    .ok_or(Trouble::Failed)?;
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    Ok(AccountReply::Restored {
        counts: AccountCounts {
            passwords: count(restored.passwords as usize),
            tabs: count(restored.tabs as usize),
            spaces: count(spaces),
            bookmarks: count(restored.bookmarks as usize),
            notes: notes + count(restored.tasks as usize),
            extensions: count(missing.len()),
        },
        extensions: missing,
        partial: false,
    })
}

/// Writes the recovery code where the person says.
async fn save_code(caller: &WebviewWindow, code: String) -> AccountReply {
    let window = caller.clone();
    let picked = tokio::task::spawn_blocking(move || {
        window
            .app_handle()
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name("Rich Browser recovery code.txt")
            .add_filter("TXT", &["txt"])
            .blocking_save_file()
    });
    let Some(path) = picked
        .await
        .ok()
        .flatten()
        .and_then(|path| path.into_path().ok())
    else {
        return AccountReply::Done;
    };
    if std::fs::write(&path, format!("{code}\r\n")).is_err() {
        return AccountReply::Refused {
            trouble: AccountTrouble::Failed,
        };
    }
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    AccountReply::Saved {
        on_system_drive: path
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with(&system.to_ascii_uppercase()),
    }
}

pub(super) async fn answer(caller: WebviewWindow, action: AccountAction) -> Option<AccountReply> {
    let account = caller.try_state::<Arc<Account>>()?.inner().clone();
    Some(match act(caller, &account, action).await {
        Ok(Some(reply)) => reply,
        Ok(None) => AccountReply::View {
            view: view(&account),
        },
        Err(error) => AccountReply::Refused {
            trouble: trouble(error),
        },
    })
}

async fn act(
    caller: WebviewWindow,
    account: &Arc<Account>,
    action: AccountAction,
) -> Result<Option<AccountReply>, Trouble> {
    let app = caller.app_handle().clone();
    match action {
        AccountAction::Show => {}
        AccountAction::SignIn { external } => {
            // Onboarding has no tabs to open one in.
            let external = external
                || caller
                    .try_state::<crate::UiStartupGate>()
                    .is_some_and(|gate| gate.serves_onboarding(&caller));
            let sign_in = account.rich.start_sign_in().await?;
            let cancel = Arc::new(Notify::new());
            if let Some(earlier) = account.ui().cancel.replace(cancel.clone()) {
                earlier.notify_one();
            }
            let url = sign_in.url().to_owned();
            if !external {
                app.state::<Handle>()
                    .dispatch(Command::SignInAnswer(sign_in.answer_address()));
            }
            step(&app, account, AccountStep::Waiting);
            tauri::async_runtime::spawn(finish(caller, account.clone(), sign_in, cancel));
            if !open(&app, &url, external) {
                return Err(Trouble::Failed);
            }
        }
        AccountAction::Cancel => {
            {
                let mut ui = account.ui();
                if let Some(cancel) = ui.cancel.take() {
                    cancel.notify_one();
                }
                ui.held = None;
            }
            step(&app, account, AccountStep::Idle);
        }
        AccountAction::Create { password } => {
            let password = Zeroizing::new(password);
            let code = match account.rich.create(&password).await {
                Ok(code) => code,
                // Another computer got there first: its password opens it.
                Err(Trouble::Exists) => {
                    step(&app, account, AccountStep::Password { existing: true });
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };
            step(
                &app,
                account,
                AccountStep::Code {
                    code: code.as_str().to_owned(),
                    replacing: false,
                },
            );
        }
        AccountAction::Unlock { secret, code } => {
            let secret = Zeroizing::new(secret);
            account.rich.unlock(&secret, code).await?;
            step(&app, account, AccountStep::Idle);
            allow_passwords(&caller, account).await;
            publish(&app, account);
        }
        AccountAction::Confirm => {
            let replacing = match &account.ui().step {
                AccountStep::Code { replacing, .. } => *replacing,
                _ => return Err(Trouble::Failed),
            };
            if !replacing {
                account.rich.confirm().await?;
            }
            step(&app, account, AccountStep::Idle);
            if !replacing {
                allow_passwords(&caller, account).await;
                // A failure shows as the account's trouble, and is retried.
                let _ = save(&app, account).await;
            }
        }
        AccountAction::Save => save(&app, account).await?,
        AccountAction::Keep { keep } => {
            account.rich.set_keep(categories(keep))?;
            if keep.passwords {
                allow_passwords(&caller, account).await;
            }
            account.ui().cadence.change(now());
            publish(&app, account);
        }
        AccountAction::Copies => {
            return Ok(Some(AccountReply::Copies {
                copies: account
                    .rich
                    .copies()
                    .await?
                    .into_iter()
                    .map(|copy| AccountCopy {
                        file: copy.file,
                        computer: copy.computer,
                        taken: copy.taken.try_into().unwrap_or(u32::MAX),
                        here: copy.here,
                    })
                    .collect(),
            }));
        }
        AccountAction::Read { file } => {
            let content = account.rich.read(&file).await?;
            let reply = AccountReply::Summary {
                counts: counts(&content),
                holds: holds(&content),
            };
            account.ui().held = Some(content);
            return Ok(Some(reply));
        }
        AccountAction::Restore { keep, save_first } => {
            let reply = restore(&caller, account, keep, save_first).await?;
            // A restore on the first run ends onboarding too.
            if caller
                .try_state::<crate::UiStartupGate>()
                .is_some_and(|gate| gate.serves_onboarding(&caller))
            {
                if let Some(store) = crate::APP_STORE.get() {
                    let _ = zephium_app::finish_onboarding(store.as_ref());
                }
            }
            return Ok(Some(reply));
        }
        AccountAction::ChangePassword { password } => {
            let password = Zeroizing::new(password);
            account.rich.change_password(&password).await?;
            return Ok(Some(AccountReply::Done));
        }
        AccountAction::NewCode => {
            let code = account.rich.new_code().await?;
            step(
                &app,
                account,
                AccountStep::Code {
                    code: code.as_str().to_owned(),
                    replacing: true,
                },
            );
        }
        AccountAction::CopyCode | AccountAction::SaveCode => {
            let code = match &account.ui().step {
                AccountStep::Code { code, .. } => code.clone(),
                _ => return Err(Trouble::Failed),
            };
            if matches!(action, AccountAction::SaveCode) {
                return Ok(Some(save_code(&caller, code).await));
            }
            return passwords::copy_briefly(&caller, Zeroizing::new(code))
                .await
                .then_some(Some(AccountReply::Copied))
                .ok_or(Trouble::Failed);
        }
        AccountAction::ForgetExtensions => {
            account.rich.set_offered(Vec::new())?;
            publish(&app, account);
        }
        AccountAction::SignOut | AccountAction::DeleteAll => {
            if matches!(action, AccountAction::DeleteAll) {
                account.rich.delete_all().await?;
            } else {
                account.rich.sign_out().await?;
            }
            *account.ui() = Ui::default();
            publish(&app, account);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_stay_behind_quietly_only_where_the_switch_shows_it() {
        // Never allowed, or switched off: the switch is off.
        assert_eq!(passwords_go(true, false, false), Ok(false));
        assert_eq!(passwords_go(false, true, true), Ok(false));
        assert_eq!(passwords_go(true, true, true), Ok(true));
        // Allowed, and the permission no longer opens.
        assert_eq!(passwords_go(true, true, false), Err(Trouble::Passwords));
    }

    #[test]
    fn with_no_copy_yet_the_first_look_is_a_change() {
        assert!(changed(None, None, "a"));
        assert!(changed(None, Some("b"), "a"));
        assert!(!changed(None, Some("a"), "a"));
        assert!(changed(Some("a"), Some("a"), "b"));
        assert!(!changed(Some("a"), None, "a"));
    }

    #[test]
    fn only_an_account_that_cannot_send_stops_copying() {
        let view = |on, trouble| View {
            available: true,
            on,
            email: String::new(),
            keep: Categories::default(),
            last: None,
            trouble,
        };
        assert!(copying(&view(true, None)));
        assert!(copying(&view(true, Some(Trouble::Offline))));
        assert!(copying(&view(true, Some(Trouble::TooLarge))));
        assert!(!copying(&view(true, Some(Trouble::SignedOut))));
        assert!(!copying(&view(true, Some(Trouble::KeyGone))));
        assert!(!copying(&view(false, None)));
    }

    #[test]
    fn a_late_answer_counts_and_a_lost_one_is_told_apart_from_a_refusal() {
        tauri::async_runtime::block_on(async {
            let late = answered(|done| {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    done(Some(1));
                });
            });
            assert_eq!(late.await, Some(Some(1)));
            assert_eq!(answered::<u32>(|done| done(None)).await, Some(None));
            assert_eq!(answered::<u32>(drop).await, None);
        });
    }
}
