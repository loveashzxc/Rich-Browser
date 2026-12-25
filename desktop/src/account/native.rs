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
use zephium_drive::rich::{Found, Keeper, Rich, Trouble};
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

/// Waits for one answer of a store or of the notes folder.
async fn wait<T: Send + 'static>(
    ask: impl FnOnce(Box<dyn FnOnce(Option<T>) + Send>),
) -> Result<T, Trouble> {
    let (send, receive) = oneshot::channel();
    ask(Box::new(move |answer| {
        let _ = send.send(answer);
    }));
    tokio::time::timeout(ANSWER, receive)
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .ok_or(Trouble::Failed)
}

/// Everything the person chose to keep, as it stands now.
async fn collect(app: &AppHandle, account: &Account) -> Result<Content, Trouble> {
    let store = crate::APP_STORE.get().ok_or(Trouble::Failed)?;
    let mut chosen = account.rich.view().keep;
    let permit = account
        .rich
        .permit()
        .zip(account.rich.vault())
        .and_then(|(sealed, vault)| BackupPermit::unseal(&sealed, vault));
    chosen.passwords &= permit.is_some();
    let mut content = wait(|done| {
        store.backup_collect(chosen, permit, |found| done(Some(found)));
    })
    .await?
    .map_err(|refusal| match refusal {
        BackupRefusal::Unreadable => Trouble::Unreadable,
        BackupRefusal::Passwords => Trouble::Passwords,
    })?;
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
    content.taken_at = now();
    Ok(content)
}

async fn send(account: &Account, content: &Content) -> Result<(), Trouble> {
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let mark = Rich::<Dpapi>::mark(content)?;
    account.rich.put(content, &name).await?;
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
    let standing = account.rich.view();
    if !standing.on || stopped(standing.trouble) || RESTORED.load(Ordering::Acquire) {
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
            let content = collect(&app, &account).await?;
            if account.rich.sent() != Some(Rich::<Dpapi>::mark(&content)?) {
                send(&account, &content).await?;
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

/// A copy now, because the person asked or something just changed for good.
async fn save(app: &AppHandle, account: &Account) -> Result<(), Trouble> {
    account.ui().saving = true;
    publish(app, account);
    let result = match collect(app, account).await {
        Ok(content) => send(account, &content).await,
        Err(error) => {
            account.rich.blocked(error);
            Err(error)
        }
    };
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
    let standing = account.rich.view();
    let busy = !matches!(account.ui().step, AccountStep::Idle);
    if !standing.on || stopped(standing.trouble) || busy || RESTORED.load(Ordering::Acquire) {
        return;
    }
    let collected = match collect(app, account).await {
        Ok(content) => Rich::<Dpapi>::mark(&content).map(|mark| (content, mark)),
        Err(error) => Err(error),
    };
    let (content, mark) = match collected {
        Ok(found) => found,
        // No copy can be made: the person is told rather than left without.
        Err(error) => {
            account.rich.blocked(error);
            return publish(app, account);
        }
    };
    let due = {
        let sent = account.rich.sent();
        let mut ui = account.ui();
        if ui.seen.as_ref() != Some(&mark) {
            // The first look after a start compares with what was sent.
            if ui.seen.is_some() || sent.is_some_and(|sent| sent != mark) {
                ui.cadence.change(now());
            }
            ui.seen = Some(mark);
        }
        ui.cadence.due().is_some_and(|at| at <= now())
    };
    if due {
        let _ = send(account, &content).await;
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
    let found = tokio::select! {
        found = account.rich.finish_sign_in(sign_in, &page) => found,
        () = cancel.notified() => return,
    };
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
    account: &Account,
    wanted: AccountKeep,
    save_first: bool,
) -> Result<AccountReply, Trouble> {
    let app = caller.app_handle();
    let content = account.ui().held.clone().ok_or(Trouble::Failed)?;
    if save_first {
        save(app, account).await?;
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
    let matched = match wait(|done| {
        store.backup_profiles(shared, done);
    })
    .await
    {
        Ok(matched) => matched,
        Err(error) => {
            resume(app).await;
            return Err(error);
        }
    };
    // The stored session belongs to the restore now: the shell is not resumed,
    // and only a restart follows, whether all of it came back or not.
    let reply = put_back(app, store, content, chosen, matched)
        .await
        .unwrap_or(AccountReply::Restored {
            counts: AccountCounts::default(),
            extensions: Vec::new(),
            partial: true,
        });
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
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(RESTART_AFTER).await;
        crate::relaunch::restart(app);
    });
    Ok(reply)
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
            notes += wait(|done| folders.0.restore(local, back, done)).await?;
        }
    }
    let spaces = content.session.as_ref().filter(|_| chosen.tabs);
    let spaces = spaces.map_or(0, |session| session.spaces.len());
    let restored = wait(|done| {
        store.backup_restore(content, chosen, matched, done);
    })
    .await?;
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
