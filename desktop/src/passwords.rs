//! Trusted settings only. No account data is broadcast or sent to site content.
use tauri::{Manager, State, WebviewWindow};
use zephium_app::Handle;

#[derive(serde::Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum VaultAction {
    Open,
    List {
        health: bool,
    },
    Generate,
    Reveal {
        id: String,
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
    Done,
    Cancelled,
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn password_settings(
    caller: WebviewWindow,
    shell: State<'_, Handle>,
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
    use std::collections::HashMap;
    use std::sync::{Mutex, Weak};
    use std::time::Duration;
    use tauri_plugin_dialog::DialogExt;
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
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let stamp = owner.clone();
        let expected = scope.to_owned();
        if !super::super::APP_STORE.get()?.password_vault(
            profile,
            move |vault| {
                if !current(&stamp, &expected) {
                    return None;
                }
                operation(vault)
            },
            move |value| {
                let _ = tx.try_send(value);
            },
        ) {
            return None;
        }
        let result = tokio::task::spawn_blocking(move || {
            rx.recv_timeout(Duration::from_secs(30)).ok().flatten()
        })
        .await
        .ok()??;
        current(owner, scope).then_some(result)
    }

    enum Prompt {
        Read(PendingHello),
        Change(PendingChange),
    }

    async fn prompt(
        caller: &WebviewWindow,
        revision: EntryRevision,
        action: Option<ChangeAction>,
    ) -> Option<Prompt> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let window = caller.clone();
        caller
            .run_on_main_thread(move || {
                let pending = window.hwnd().ok().and_then(|owner| match action {
                    None => PendingHello::begin(owner, revision, "Rich Browser · Show password")
                        .ok()
                        .map(Prompt::Read),
                    Some(change) => {
                        let text = match change {
                            ChangeAction::Edit => "Rich Browser · Edit saved login",
                            ChangeAction::Delete => "Rich Browser · Delete saved login",
                        };
                        PendingChange::begin(owner, revision, change, text)
                            .ok()
                            .map(Prompt::Change)
                    }
                });
                let _ = tx.try_send(pending);
            })
            .ok()?;
        tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(5)).ok().flatten())
            .await
            .ok()?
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
                let mut data=tokio::task::spawn_blocking(move||{
                use std::io::Read;
                use std::os::windows::fs::OpenOptionsExt;
                if !matches!(path.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_))) {return None;}
                let file=std::fs::OpenOptions::new().read(true).custom_flags(0x00200000).open(path).ok()?;
                let meta=file.metadata().ok()?;
                if !meta.is_file() || std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 || meta.len()>4194304 {return None;}
                let mut buf=Vec::new();
                file.take(4194305).read_to_end(&mut buf).ok()?;
                Some(buf)
            }).await.ok()??;
                let preview = job(profile, &owner, &scope, move |vault| {
                    let preview = vault.preview(&data).ok();
                    data.fill(0);
                    preview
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
            VaultAction::Open | VaultAction::Close => return None,
            other => {
                let (id, kind, note, replacement) = match other {
                    VaultAction::Reveal { id } => (id, None, String::new(), None),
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
                let pending = prompt(&caller, revision, kind).await?;
                let result = match pending {
                    Prompt::Read(p) => {
                        let permit = tokio::time::timeout(HELLO_TIMEOUT, p.complete())
                            .await
                            .ok()?
                            .ok()?;
                        if !caller.is_focused().ok()? {
                            return None;
                        }
                        job(profile, &owner, &scope, move |vault| {
                            Some(VaultReply::Value {
                                value: vault.reveal(&key, permit).ok()?.to_string(),
                            })
                        })
                        .await
                    }
                    Prompt::Change(p) => {
                        let permit = tokio::time::timeout(HELLO_TIMEOUT, p.complete())
                            .await
                            .ok()?
                            .ok()?;
                        if !caller.is_focused().ok()? {
                            return None;
                        }
                        job(profile, &owner, &scope, move |vault| {
                            vault.confirm_change(permit, &note, replacement).ok()?;
                            Some(VaultReply::Done)
                        })
                        .await
                    }
                };
                result?
            }
        };
        (current(&owner, &scope) && !super::super::shutdown_started(caller.app_handle()))
            .then_some(response)
    }
}
