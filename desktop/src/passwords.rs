//! Trusted settings only. No account data is broadcast or sent to site content.
use tauri::{Manager, WebviewWindow};
use zephium_app::Handle;

#[cfg(all(windows, feature = "work-product"))]
pub(crate) mod clipboard;
#[cfg(all(windows, feature = "work-product"))]
mod export;
pub(crate) mod page;
#[cfg(all(windows, feature = "work-product"))]
pub(crate) use native::{backup_permit, copy_briefly};

/// Why nothing happened, for chrome to say in words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PasswordRefusal {
    /// The person closed Windows Hello or left the window.
    Cancelled,
    /// Windows Hello did not recognize the person.
    Denied,
    /// Windows Hello, or the vault, cannot be used here.
    Unavailable,
    /// Another Windows Hello request is open.
    Busy,
    /// The login, page or tab is no longer the one that was chosen.
    Changed,
    /// This login is saved already.
    Exists,
    /// No exact HTTPS site, or no such username.
    Invalid,
    /// The chosen file could not be written.
    NotWritten,
}

#[derive(serde::Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum VaultAction {
    Open,
    List {
        health: bool,
    },
    Generate,
    Add {
        site: String,
        username: String,
        password: String,
        note: String,
    },
    Reveal {
        id: String,
    },
    /// Puts the password on the clipboard without showing it to chrome.
    Copy {
        id: String,
    },
    /// Copies one that was just generated, with the same care.
    CopyNew {
        value: String,
    },
    Edit {
        id: String,
        note: String,
        replacement: Option<String>,
    },
    Delete {
        id: String,
    },
    Pick,
    Import {
        ticket: String,
    },
    Discard {
        ticket: String,
    },
    /// Writes every password of the profile to a file the person chooses.
    Export,
    Close,
}

#[derive(serde::Serialize, specta::Type)]
pub(crate) struct VaultRow {
    id: String,
    origin: String,
    username: String,
    note: Option<String>,
    weak: bool,
    reused: bool,
}

#[derive(serde::Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum VaultReply {
    Open {
        scope: String,
    },
    Rows {
        entries: Vec<VaultRow>,
    },
    Value {
        value: String,
    },
    /// On the clipboard, for this long.
    Copied {
        seconds: u32,
    },
    Preview {
        ticket: String,
        name: String,
        add: u32,
        duplicate: u32,
        invalid: u32,
    },
    Imported {
        count: u32,
    },
    /// The file is written and has this many passwords.
    Exported {
        count: u32,
    },
    Done,
    Cancelled,
    Refused {
        reason: PasswordRefusal,
    },
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn password_settings(
    caller: WebviewWindow,
    shell: crate::caller::CallerShell,
    profile: String,
    scope: Option<String>,
    action: VaultAction,
) -> Result<Option<VaultReply>, ()> {
    if !super::authorize(&caller, super::CallerPolicy::Main, "password_settings")
        || super::shutdown_started(caller.app_handle())
    {
        return Ok(None);
    }
    #[cfg(all(windows, feature = "work-product"))]
    return Ok(native::run(caller, &shell, profile, scope, action).await);
    #[cfg(not(all(windows, feature = "work-product")))]
    {
        let _ = (shell, profile, scope, action);
        Ok(None)
    }
}

#[cfg(all(windows, feature = "work-product"))]
mod native {
    use super::*;
    use crate::menu_text;
    use std::collections::HashMap;
    use std::sync::mpsc::Receiver;
    use std::sync::{Mutex, Weak};
    use std::time::Duration;
    use tauri_plugin_dialog::DialogExt;
    use windows::Win32::Foundation::HWND;
    use zephium_app::Command;
    use zephium_core::ids::ProfileId;
    use zephium_credentials::passwords::*;

    struct Session {
        owner: Weak<()>,
        token: String,
        rows: HashMap<String, EntryRevision>,
        preview: Option<(String, ScopedPreview)>,
    }
    static SESSION: Mutex<Option<Session>> = Mutex::new(None);

    fn token() -> Option<String> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).ok()?;
        Some(format!("{:032x}", u128::from_be_bytes(bytes)))
    }

    fn current(owner: &Weak<()>, scope: &str) -> bool {
        owner.strong_count() != 0
            && SESSION.lock().ok().is_some_and(|s| {
                s.as_ref()
                    .is_some_and(|s| s.token == scope && s.owner.ptr_eq(owner))
            })
    }

    async fn job<T: Send + 'static>(
        profile: ProfileId,
        owner: &Weak<()>,
        scope: &str,
        operation: impl FnOnce(&mut PasswordStore) -> Option<T> + Send + 'static,
    ) -> Option<T> {
        let stamp = owner.clone();
        let expected = scope.to_owned();
        let result = vault(profile, move |vault| {
            current(&stamp, &expected).then(|| operation(vault))?
        })
        .await?;
        current(owner, scope).then_some(result)
    }

    pub(super) async fn answer<T: Send + 'static>(rx: Receiver<T>, seconds: u64) -> Option<T> {
        tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(seconds)).ok())
            .await
            .ok()?
    }

    /// One short operation on the profile's vault. `None` when it cannot be
    /// opened, or the operation says so.
    pub(super) async fn vault<T: Send + 'static>(
        profile: ProfileId,
        operation: impl FnOnce(&mut PasswordStore) -> Option<T> + Send + 'static,
    ) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        super::super::APP_STORE
            .get()?
            .password_vault(profile, operation, move |value| {
                let _ = tx.try_send(value);
            })
            .then_some(())?;
        answer(rx, 30).await.flatten()
    }

    /// Whether this window is the one the person works in.
    pub(super) fn in_front(window: isize) -> bool {
        // SAFETY: reads which window is in front and nothing else.
        let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        front.0 as isize == window
    }

    /// How long Windows may take to hand the window back after its prompt.
    const RETURN_TIME: Duration = Duration::from_secs(3);

    /// Waits for `caller` to be in front again. Windows Hello answers before
    /// its own window is gone, so asking just once would refuse at random.
    async fn returned(caller: &WebviewWindow, still: impl Fn() -> bool) -> bool {
        let Ok(window) = caller.hwnd().map(|window| window.0 as isize) else {
            return false;
        };
        let until = std::time::Instant::now() + RETURN_TIME;
        while still() {
            if in_front(window) {
                return true;
            }
            if std::time::Instant::now() >= until {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        false
    }

    /// Hands the keyboard back to chrome's page. After its prompt Windows
    /// brings the window to the front but may leave the page without focus,
    /// and a page without focus shows no password. Another window in front
    /// keeps its keyboard.
    pub(super) fn focus_chrome(caller: &WebviewWindow) {
        let window = caller.clone();
        let _ = caller.run_on_main_thread(move || {
            if window.hwnd().is_ok_and(|own| in_front(own.0 as isize)) {
                // The page only: the window's own call would raise it.
                let _ = AsRef::<tauri::Webview>::as_ref(&window).set_focus();
            }
        });
    }

    impl From<HelloError> for PasswordRefusal {
        fn from(error: HelloError) -> Self {
            match error {
                HelloError::Unavailable => Self::Unavailable,
                HelloError::Busy => Self::Busy,
                HelloError::Denied => Self::Denied,
                HelloError::Cancelled | HelloError::Expired | HelloError::InvalidOwner => {
                    Self::Cancelled
                }
            }
        }
    }

    /// Windows Hello for reading this one login. `still` is whether what was
    /// asked still stands.
    pub(super) async fn verify(
        caller: &WebviewWindow,
        revision: EntryRevision,
        text: String,
        still: impl Fn() -> bool,
    ) -> Result<VerifiedReveal, PasswordRefusal> {
        let begin = move |owner| PendingHello::begin(owner, revision, &text);
        approved(prompt(caller, begin).await?.complete(), caller, still).await
    }

    async fn approved<T>(
        verification: impl std::future::Future<Output = Result<T, HelloError>>,
        caller: &WebviewWindow,
        still: impl Fn() -> bool,
    ) -> Result<T, PasswordRefusal> {
        let permit = tokio::time::timeout(HELLO_TIMEOUT, verification)
            .await
            .map_err(|_| PasswordRefusal::Cancelled)??;
        if returned(caller, &still).await {
            Ok(permit)
        } else if still() {
            Err(PasswordRefusal::Cancelled)
        } else {
            Err(PasswordRefusal::Changed)
        }
    }

    /// Opens Windows Hello on the thread of its owner window.
    async fn prompt<Pending: Send + 'static>(
        caller: &WebviewWindow,
        begin: impl FnOnce(HWND) -> Result<Pending, HelloError> + Send + 'static,
    ) -> Result<Pending, PasswordRefusal> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let window = caller.clone();
        caller
            .run_on_main_thread(move || {
                let owner = window.hwnd().map_err(|_| HelloError::InvalidOwner);
                let _ = tx.try_send(owner.and_then(begin));
            })
            .map_err(|_| PasswordRefusal::Unavailable)?;
        let pending = answer(rx, 5).await.ok_or(PasswordRefusal::Unavailable)?;
        Ok(pending?)
    }

    /// Windows Hello for letting passwords into one Rich account backup.
    pub(crate) async fn backup_permit(
        caller: &WebviewWindow,
        vault: [u8; 16],
        text: String,
    ) -> Option<BackupPermit> {
        let begin = move |owner| PendingBackupGrant::begin(owner, vault, &text);
        let permit = match prompt(caller, begin).await {
            Ok(pending) => approved(pending.complete(), caller, || true).await.ok(),
            Err(_) => None,
        };
        focus_chrome(caller);
        permit
    }

    /// A secret of another part of the settings, on the clipboard with the
    /// same care as a password.
    pub(crate) async fn copy_briefly(caller: &WebviewWindow, secret: Zeroizing<String>) -> bool {
        matches!(copied(caller, secret).await, VaultReply::Copied { .. })
    }

    fn refused(reason: PasswordRefusal) -> VaultReply {
        VaultReply::Refused { reason }
    }

    async fn copied(caller: &WebviewWindow, secret: Zeroizing<String>) -> VaultReply {
        let Ok(window) = caller.hwnd().map(|window| window.0 as isize) else {
            return refused(PasswordRefusal::Unavailable);
        };
        // Another program may keep the clipboard waiting.
        let mark = tokio::task::spawn_blocking(move || clipboard::copy(window, &secret)).await;
        let Ok(Some(mark)) = mark else {
            return refused(PasswordRefusal::Unavailable);
        };
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(clipboard::KEPT).await;
            // Closing the app tries once more.
            for _ in 0..10 {
                let cleared = tokio::task::spawn_blocking(move || clipboard::clear(Some(mark)));
                if cleared.await.unwrap_or(true) {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
        VaultReply::Copied {
            seconds: clipboard::KEPT.as_secs() as u32,
        }
    }

    pub(super) async fn run(
        caller: WebviewWindow,
        shell: &Handle,
        id: String,
        scope: Option<String>,
        action: VaultAction,
    ) -> Option<VaultReply> {
        let profile = ProfileId::parse(&id).filter(|p| p.to_string() == id)?;
        if let VaultAction::Close = &action {
            let mut session = SESSION.lock().ok()?;
            if session.as_ref()?.token == scope? {
                session.take();
            }
            return Some(VaultReply::Done);
        }
        let (reply, rx) = std::sync::mpsc::sync_channel(1);
        if !shell.dispatch(Command::PasswordSettingsScope { profile, reply }) {
            return None;
        }
        let owner = tokio::task::spawn_blocking(move || {
            rx.recv_timeout(Duration::from_secs(4)).ok().flatten()
        })
        .await
        .ok()??;
        if matches!(action, VaultAction::Open) {
            let token = token()?;
            if owner.strong_count() == 0 {
                return None;
            }
            *SESSION.lock().ok()? = Some(Session {
                owner,
                token: token.clone(),
                rows: HashMap::new(),
                preview: None,
            });
            return Some(VaultReply::Open { scope: token });
        }
        let scope = scope?;
        if !current(&owner, &scope) {
            return None;
        }
        let response = match action {
            VaultAction::List { health } => {
                let (entries, rows) = job(profile, &owner, &scope, move |vault| {
                    let mut warnings = HashMap::new();
                    if health {
                        for warning in vault.health().ok()? {
                            warnings.insert(warning.key, (warning.weak, warning.reused));
                        }
                    }
                    let mut entries = Vec::new();
                    let mut rows = HashMap::new();
                    for (meta, revision) in vault.settings_entries().ok()? {
                        let id = token()?;
                        let (weak, reused) = warnings.remove(&meta.key).unwrap_or_default();
                        entries.push(VaultRow {
                            id: id.clone(),
                            origin: meta.key.origin().as_str().into(),
                            username: meta.key.username().into(),
                            note: meta.note.map(String::from),
                            weak,
                            reused,
                        });
                        rows.insert(id, revision);
                    }
                    Some((entries, rows))
                })
                .await?;
                SESSION
                    .lock()
                    .ok()?
                    .as_mut()
                    .filter(|s| s.token == scope)?
                    .rows = rows;
                VaultReply::Rows { entries }
            }
            VaultAction::Generate => VaultReply::Value {
                value: generate_password(24)?.to_string(),
            },
            VaultAction::Add {
                site,
                username,
                password,
                note,
            } => {
                // What a person types from memory. Another scheme is refused.
                let site = if site.contains("://") {
                    site
                } else {
                    format!("https://{site}")
                };
                let password = Zeroizing::new(password);
                if username.is_empty() || password.is_empty() {
                    return Some(refused(PasswordRefusal::Invalid));
                }
                let saved = job(profile, &owner, &scope, move |vault| {
                    Some(vault.save(&site, &username, password, &note, SaveMode::Add))
                })
                .await?;
                match saved {
                    Ok(_) => VaultReply::Done,
                    Err(StoreError::Exists) => refused(PasswordRefusal::Exists),
                    Err(StoreError::Invalid) => refused(PasswordRefusal::Invalid),
                    Err(_) => refused(PasswordRefusal::Unavailable),
                }
            }
            VaultAction::CopyNew { value } if value.len() <= 2048 => {
                copied(&caller, Zeroizing::new(value)).await
            }
            VaultAction::Pick => {
                let window = caller.clone();
                let picked = tokio::task::spawn_blocking(move || {
                    window
                        .dialog()
                        .file()
                        .add_filter("CSV", &["csv"])
                        .blocking_pick_file()
                })
                .await
                .ok()?;
                let Some(tauri_plugin_dialog::FilePath::Path(path)) = picked else {
                    return Some(VaultReply::Cancelled);
                };
                let name = path.file_name()?.to_str()?.to_owned();
                if name.contains(':')
                    || !name.to_ascii_lowercase().ends_with(".csv")
                    || name.chars().any(char::is_control)
                {
                    return None;
                }
                let data = tokio::task::spawn_blocking(move || {
                    use std::io::Read;
                    use std::os::windows::fs::OpenOptionsExt;
                    if !export::on_disk(&path) {
                        return None;
                    }
                    let file = std::fs::OpenOptions::new()
                        .read(true)
                        .custom_flags(0x00200000)
                        .open(path)
                        .ok()?;
                    let meta = file.metadata().ok()?;
                    if !meta.is_file()
                        || std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0
                        || meta.len() > 4194304
                    {
                        return None;
                    }
                    // Large enough at once: growing would leave copies behind.
                    let mut buf = Zeroizing::new(Vec::with_capacity(meta.len() as usize + 1));
                    file.take(4194305).read_to_end(&mut buf).ok()?;
                    Some(buf)
                })
                .await
                .ok()??;
                let preview = job(profile, &owner, &scope, move |vault| {
                    vault.preview(&data).ok()
                })
                .await?;
                let ticket = token()?;
                let counts = preview.counts();
                SESSION
                    .lock()
                    .ok()?
                    .as_mut()
                    .filter(|s| s.token == scope)?
                    .preview = Some((ticket.clone(), preview));
                VaultReply::Preview {
                    ticket,
                    name,
                    add: counts.add,
                    duplicate: counts.duplicate,
                    invalid: counts.invalid,
                }
            }
            VaultAction::Import { ref ticket } | VaultAction::Discard { ref ticket } => {
                let preview = SESSION
                    .lock()
                    .ok()?
                    .as_mut()
                    .filter(|s| s.token == scope)?
                    .preview
                    .take_if(|(key, _)| key == ticket)?
                    .1;
                if matches!(action, VaultAction::Discard { .. }) {
                    return Some(VaultReply::Done);
                }
                let count = job(profile, &owner, &scope, move |vault| {
                    Some(vault.import(preview).ok()?.add)
                })
                .await?;
                VaultReply::Imported { count }
            }
            VaultAction::Export => {
                let text = menu_text::message("vault_prompt_export", "Export all saved passwords");
                let still = || current(&owner, &scope);
                let window = caller.clone();
                let choose = async move {
                    let picked = tokio::task::spawn_blocking(move || {
                        window
                            .dialog()
                            .file()
                            .set_parent(&window)
                            .set_file_name("Rich Browser passwords.csv")
                            .add_filter("CSV", &["csv"])
                            .blocking_save_file()
                    });
                    picked.await.ok().flatten()?.into_path().ok()
                };
                let approve = async {
                    let identity = job(profile, &owner, &scope, |vault| {
                        Some(vault.identity().clone())
                    })
                    .await
                    .ok_or(PasswordRefusal::Unavailable)?;
                    // The file window may still be closing in front of ours.
                    if !returned(&caller, still).await {
                        return Err(PasswordRefusal::Cancelled);
                    }
                    let begin = move |owner| PendingExport::begin(owner, identity, &text);
                    approved(prompt(&caller, begin).await?.complete(), &caller, still).await
                };
                let read = |permit| async {
                    job(profile, &owner, &scope, move |vault| {
                        vault.export(permit).ok()
                    })
                    .await
                    .ok_or(PasswordRefusal::Unavailable)
                };
                let written = export::run(choose, approve, read, still).await;
                focus_chrome(&caller);
                match written {
                    Ok(Some(count)) => VaultReply::Exported { count },
                    Ok(None) => VaultReply::Cancelled,
                    Err(reason) => refused(reason),
                }
            }
            VaultAction::Open | VaultAction::Close | VaultAction::CopyNew { .. } => return None,
            other => {
                let copy = matches!(other, VaultAction::Copy { .. });
                let (id, kind, note, replacement) = match other {
                    VaultAction::Reveal { id } | VaultAction::Copy { id } => {
                        (id, None, String::new(), None)
                    }
                    VaultAction::Edit {
                        id,
                        note,
                        replacement,
                    } if note.len() <= 4096
                        && replacement.as_ref().is_none_or(|v| v.len() <= 2048) =>
                    {
                        (id, Some(ChangeAction::Edit), note, replacement)
                    }
                    VaultAction::Delete { id } => {
                        (id, Some(ChangeAction::Delete), String::new(), None)
                    }
                    _ => return None,
                };
                let revision = SESSION
                    .lock()
                    .ok()?
                    .as_mut()
                    .filter(|s| s.token == scope)?
                    .rows
                    .get(&id)?
                    .clone();
                let key = revision.account().clone();
                let text = match kind {
                    None if copy => ("vault_prompt_copy", "Copy a saved password"),
                    None => ("vault_prompt_show", "Show a saved password"),
                    Some(ChangeAction::Edit) => ("vault_prompt_edit", "Change a saved login"),
                    Some(ChangeAction::Delete) => ("vault_prompt_delete", "Delete a saved login"),
                };
                let text = menu_text::message(text.0, text.1);
                let still = || current(&owner, &scope);
                let refused = |reason| Some(refused(reason));
                let result = match kind {
                    None => {
                        let permit = match verify(&caller, revision, text, still).await {
                            Ok(permit) => permit,
                            Err(reason) => return refused(reason),
                        };
                        let value = job(profile, &owner, &scope, move |vault| {
                            Some(vault.reveal(&key, permit))
                        })
                        .await;
                        if !copy {
                            focus_chrome(&caller);
                        }
                        match value {
                            Some(Ok(value)) if copy => Some(Ok(copied(&caller, value).await)),
                            value => value.map(|value| {
                                value.map(|value| VaultReply::Value {
                                    value: value.to_string(),
                                })
                            }),
                        }
                    }
                    Some(action) => {
                        let begin =
                            move |owner| PendingChange::begin(owner, revision, action, &text);
                        let pending = match prompt(&caller, begin).await {
                            Ok(pending) => pending,
                            Err(reason) => return refused(reason),
                        };
                        let permit = match approved(pending.complete(), &caller, still).await {
                            Ok(permit) => permit,
                            Err(reason) => return refused(reason),
                        };
                        job(profile, &owner, &scope, move |vault| {
                            Some(
                                vault
                                    .confirm_change(permit, &note, replacement)
                                    .map(|()| VaultReply::Done),
                            )
                        })
                        .await
                    }
                };
                match result {
                    Some(Ok(reply)) => reply,
                    Some(Err(StoreError::Invalid | StoreError::Missing | StoreError::Scope)) => {
                        return refused(PasswordRefusal::Changed)
                    }
                    _ => return refused(PasswordRefusal::Unavailable),
                }
            }
        };
        (current(&owner, &scope) && !super::super::shutdown_started(caller.app_handle()))
            .then_some(response)
    }
}
