//! Trusted file-open intents are separate from all navigation and search.
mod access;
mod disk;
mod guard;
pub(crate) mod profiles;
mod viewer;
use crate::{authorize, caller::CallerShell, shutdown_started, CallerPolicy};
pub(crate) use access::LocalFileAccess;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{Manager, WebviewWindow};
use windows::Win32::Foundation::RECT;
use zephium_app::{Command, DocumentScope, Handle};
use zephium_core::{
    ids::{ItemId, ProfileId},
    local_file::{candidate, media_type, scope, Scope, FORMATS},
};

// Pending shell handoffs and private windows are never serialized by the session
// or backup machinery. No full paths appear on a tab, in a command or in logs.
static PENDING: Mutex<VecDeque<(ItemId, String)>> = Mutex::new(VecDeque::new());
// Serialize sidecar creation and removal on workers, never on a shell thread.
static BOOKMARK_IO: Mutex<()> = Mutex::new(());

fn remember(id: ItemId, path: String) {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if pending.len() >= 128 {
        pending.pop_front();
    }
    pending.push_back((id, path));
}
fn forget(id: ItemId) {
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(tab, _)| *tab != id);
}
fn bookmark(root: &Path, profile: ProfileId, id: ItemId) -> PathBuf {
    root.join("local-documents").join(format!("{profile}-{id}"))
}
fn retire(root: &Path, profile: ProfileId, id: ItemId) {
    let _guard = BOOKMARK_IO.lock().unwrap_or_else(|e| e.into_inner());
    let marker = bookmark(root, profile, id);
    if marker.parent().is_some_and(ordinary_directory) {
        let _ = std::fs::remove_file(marker);
    }
}
fn ordinary_directory(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
}
fn lifetime(
    scope: DocumentScope,
    root: PathBuf,
    id: ItemId,
    app: tauri::AppHandle,
) -> DocumentScope {
    scope.on_close(move |profile, private| {
        let _ = app.run_on_main_thread(move || viewer::retire(id));
        forget(id);
        if !private {
            let root = root.clone();
            tauri::async_runtime::spawn_blocking(move || retire(&root, profile, id));
        }
    })
}
fn save(root: &Path, profile: ProfileId, id: ItemId, path: &str) {
    use std::io::Write;
    let _guard = BOOKMARK_IO.lock().unwrap_or_else(|e| e.into_inner());
    if !PENDING
        .lock()
        .is_ok_and(|p| p.iter().any(|(tab, _)| *tab == id))
    {
        return;
    }
    let place = bookmark(root, profile, id);
    let Some(parent) = place.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() || !ordinary_directory(parent) {
        return;
    }
    if let Ok(mut f) = std::fs::File::create_new(place) {
        if f.write_all(path.as_bytes()).is_ok() {
            forget(id)
        }
    }
}
fn restore(root: &Path, scope: (ProfileId, bool), id: ItemId) -> Option<String> {
    use std::io::Read;
    if let Some((_, value)) = PENDING.lock().ok()?.iter().find(|(tab, _)| *tab == id) {
        return Some(value.clone());
    }
    if scope.1 {
        return None;
    }
    let marker = bookmark(root, scope.0, id);
    if !ordinary_directory(marker.parent()?) || !std::fs::symlink_metadata(&marker).ok()?.is_file()
    {
        return None;
    }
    let mut path = String::new();
    std::fs::File::open(marker)
        .ok()?
        .take(32761)
        .read_to_string(&mut path)
        .ok()?;
    candidate(&path)?;
    Some(path)
}
/// The last part of a path: all of it that a tab may show.
fn name_of(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
/// The names of the files restored tabs show, read from the records that open
/// them again. Nothing is opened and nothing more is kept.
fn recorded_names(root: &Path) -> Vec<(ProfileId, ItemId, String)> {
    let Ok(records) = std::fs::read_dir(root.join("local-documents")) else {
        return Vec::new();
    };
    records
        .take(zephium_core::session::MAX_SESSION_ITEMS)
        .filter_map(|record| {
            let record = record.ok()?.file_name();
            // Both ids are the same length and hold no dash of their own.
            let (profile, id) = record.to_str()?.split_once('-')?;
            let (profile, id) = (ProfileId::parse(profile)?, ItemId::parse(id)?);
            let path = restore(root, (profile, false), id)?;
            Some((profile, id, name_of(&path).to_owned()))
        })
        .collect()
}
/// Names the file tabs of the session that has just been restored.
pub(super) fn name_restored(app: &tauri::AppHandle, shell: &Handle) {
    let Ok(root) = app.path().app_local_data_dir() else {
        return;
    };
    let shell = shell.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let names = recorded_names(&root);
        if !names.is_empty() {
            shell.dispatch(Command::NameDocuments(names));
        }
    });
}
pub(super) fn handles(input: &str) -> bool {
    (input.starts_with(r"\\")
        || input.starts_with("//")
        || matches!(input.as_bytes(),[d,b':',b'\\'|b'/',..] if d.is_ascii_alphabetic()))
        && media_type(input).is_some()
}

pub(super) fn open(app: &tauri::AppHandle, shell: &Handle, path: String) -> bool {
    if shutdown_started(app) || path.len() > 32760 {
        return false;
    }
    let id = ItemId::generate();
    let Ok(root) = app.path().app_local_data_dir() else {
        return false;
    };
    remember(id, path.clone());
    let local = root.clone();
    let sent = shell.dispatch(Command::LocalDocument {
        id,
        create: Some(name_of(&path).to_owned()),
        done: lifetime(
            DocumentScope::new(move |result| match result {
                None => forget(id),
                Some((profile, false)) if candidate(&path).is_some() => {
                    tauri::async_runtime::spawn_blocking(move || save(&root, profile, id, &path));
                }
                _ => {}
            }),
            local,
            id,
            app.clone(),
        ),
    });
    if !sent {
        forget(id)
    }
    sent
}

async fn active(
    shell: &Handle,
    id: ItemId,
    root: &Path,
    app: &tauri::AppHandle,
) -> Option<(ProfileId, bool)> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::LocalDocument {
        id,
        create: None,
        done: lifetime(
            DocumentScope::new(move |scope| {
                let _ = tx.send(scope);
            }),
            root.to_owned(),
            id,
            app.clone(),
        ),
    }) {
        return None;
    }
    tokio::time::timeout(std::time::Duration::from_secs(8), rx)
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
}

#[derive(Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum LocalFileAction {
    Pick,
    Open { path: String },
    Present { id: String, area: [i32; 4] },
    Resize { id: String, area: [i32; 4] },
    Hide { id: String },
}
fn bounds([x, y, width, height]: [i32; 4], caller: &WebviewWindow) -> Option<RECT> {
    let size = caller.inner_size().ok()?;
    if x < 0 || y < 24 || width < 1 || height < 1 {
        return None;
    }
    let right = x.checked_add(width)?.min(size.width as i32);
    let bottom = y.checked_add(height)?.min(size.height as i32);
    (right > x && bottom > y).then_some(RECT {
        left: x,
        top: y,
        right,
        bottom,
    })
}
/// What of the chrome stands over the page.
#[derive(Clone, Copy)]
pub(super) enum Cover {
    Panel,
    Menu,
    Dialog,
}
/// Answers whether a document is there to be covered.
pub(super) fn cover(label: &str, by: Cover, covered: bool) -> bool {
    viewer::cover(label, by, covered)
}
/// Reads the document of `label` again. False when it shows none.
pub(super) fn reload(app: &tauri::AppHandle, label: &str, id: Option<ItemId>) -> bool {
    viewer::reload(app, label, id)
}
/// The document in a tab changed what it lacks, or has to be presented again.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub(crate) struct LocalFileChanged {
    id: String,
    reopen: bool,
}
fn tell(app: &tauri::AppHandle, label: &str, id: ItemId, reopen: bool) {
    let id = id.to_string();
    let _ = crate::try_emit_to_privileged(
        app,
        label,
        "zephium:local-file-changed",
        &LocalFileChanged { id, reopen },
    );
}
/// How much a permission for a page in this folder may open.
fn place(app: &tauri::AppHandle, document: &str) -> Scope {
    let Some((folder, _)) = document.rsplit_once('\\') else {
        return Scope::Never;
    };
    let known = |path: tauri::Result<PathBuf>| -> Option<String> {
        let path = path.ok()?;
        let long = std::fs::canonicalize(&path).unwrap_or(path);
        let text = long.to_str()?;
        Some(text.strip_prefix(r"\\?\").unwrap_or(text).to_owned())
    };
    let dirs = app.path();
    let Some(home) = known(dirs.home_dir()) else {
        return Scope::Never;
    };
    let shared: Vec<_> = [
        dirs.download_dir(),
        dirs.desktop_dir(),
        dirs.document_dir(),
        dirs.temp_dir(),
    ]
    .into_iter()
    .filter_map(known)
    .collect();
    scope(folder, &home, &shared)
}
pub(super) fn destroy(label: &str) {
    viewer::close(label, None)
}

async fn show(caller: WebviewWindow, shell: &Handle, id: ItemId, rect: RECT) -> Option<String> {
    let label = caller.label().to_owned();
    let root = caller.path().app_local_data_dir().ok()?;
    let scope = active(shell, id, &root, caller.app_handle()).await?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    caller
        .run_on_main_thread(move || {
            let epoch = viewer::reserve(&label, id);
            let _ = tx.send((epoch, viewer::resume(&label, id, rect)));
        })
        .ok()?;
    let (epoch, cached) = rx.await.ok()?;
    if cached.is_some() {
        return cached;
    }
    let session = root.clone();
    let app = caller.app_handle().clone();
    let opening = tauri::async_runtime::spawn_blocking(move || {
        let path = restore(&root, scope, id)?;
        let document = disk::read(&path)?;
        let folder = profiles::create(&root)?;
        // Without this layer nothing opens: a file is never shown less protected.
        guard::LAUNCH.prepare(folder.path()).ok()?;
        // The path too: a copy of the page in another folder is another page.
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        digest.update(document.path.as_bytes());
        digest.update(&[0]);
        digest.update(&document.data);
        Some(viewer::Opening {
            mark: digest.finish().as_ref().try_into().ok()?,
            scope: place(&app, &document.path),
            folder,
            document,
        })
    })
    .await
    .ok()??;
    if active(shell, id, &session, caller.app_handle()).await? != scope
        || shutdown_started(caller.app_handle())
    {
        return None;
    }
    let path = opening.document.path.clone();
    let window = caller.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    caller
        .run_on_main_thread(move || {
            let _ = tx.send(viewer::present(&window, id, epoch, opening, rect));
        })
        .ok()?;
    rx.await.ok()?.then_some(path)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn local_file(
    caller: WebviewWindow,
    shell: CallerShell,
    action: LocalFileAction,
) -> Option<String> {
    if !authorize(&caller, CallerPolicy::Main, "local_file")
        || shutdown_started(caller.app_handle())
    {
        return None;
    }
    let label = caller.label().to_owned();
    match action {
        LocalFileAction::Pick => {
            let extensions = FORMATS.iter().map(|(ext, _)| *ext).collect::<Vec<_>>();
            let chosen = rfd::AsyncFileDialog::new()
                .set_parent(&caller)
                .add_filter("HTML, PDF, PNG, JPEG, SVG…", &extensions)
                .pick_file()
                .await?;
            open(caller.app_handle(), &shell, chosen.path().to_str()?.into()).then(String::new)
        }
        LocalFileAction::Open { path } => open(caller.app_handle(), &shell, path).then(String::new),
        LocalFileAction::Present { id, area } => {
            let rect = bounds(area, &caller)?;
            show(caller, &shell, ItemId::parse(&id)?, rect).await
        }
        LocalFileAction::Resize { id, area } => {
            let id = ItemId::parse(&id)?;
            let rect = bounds(area, &caller)?;
            caller
                .run_on_main_thread(move || viewer::resize(&label, id, rect))
                .ok()?;
            Some(String::new())
        }
        LocalFileAction::Hide { id } => {
            let id = ItemId::parse(&id)?;
            caller
                .run_on_main_thread(move || viewer::close(&label, Some(id)))
                .ok()?;
            Some(String::new())
        }
    }
}

#[derive(Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum LocalFileAccessAction {
    Show { id: String },
    Allow { id: String },
    Link { id: String, open: bool },
}
/// The strip over a page and the question about its links. Names no path and no
/// address: the page's own view holds both, and only its window may answer.
#[tauri::command]
#[specta::specta]
pub(crate) async fn local_file_access(
    caller: WebviewWindow,
    shell: CallerShell,
    action: LocalFileAccessAction,
) -> Option<LocalFileAccess> {
    if !authorize(&caller, CallerPolicy::Main, "local_file_access")
        || shutdown_started(caller.app_handle())
    {
        return None;
    }
    let label = caller.label().to_owned();
    let (tx, rx) = tokio::sync::oneshot::channel();
    caller
        .run_on_main_thread(move || {
            let _ = tx.send(answer(&shell, &label, action));
        })
        .ok()?;
    rx.await.ok()?
}
fn answer(
    shell: &CallerShell,
    label: &str,
    action: LocalFileAccessAction,
) -> Option<LocalFileAccess> {
    match action {
        LocalFileAccessAction::Show { id } => viewer::access(label, ItemId::parse(&id)?),
        LocalFileAccessAction::Allow { id } => viewer::agree(label, ItemId::parse(&id)?),
        LocalFileAccessAction::Link { id, open } => {
            let id = ItemId::parse(&id)?;
            let address = viewer::answer_link(label, id)?;
            if open {
                shell.dispatch(Command::OpenUrl {
                    input: address,
                    new_tab: true,
                });
            }
            viewer::access(label, id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_associations_are_not_web_links() {
        assert!(!handles("https://example.test/a.pdf"));
        assert!(!handles("file:///C:/test.pdf"));
        assert!(handles(r"D:\Пример.html"));
        assert!(handles(r"\\host\file.png"));
        assert!(candidate(r"\\host\file.png").is_none());
    }
    #[test]
    fn restored_tabs_are_named_from_the_records_that_open_them() {
        let folder = tempfile::tempdir().unwrap();
        assert!(recorded_names(folder.path()).is_empty());
        let profile = ProfileId::generate();
        let (first, second) = (ItemId::generate(), ItemId::generate());
        for (id, path) in [
            (first, r"D:\Макеты\Смета.html"),
            (second, "D:/pictures/a.b.png"),
        ] {
            remember(id, path.to_owned());
            save(folder.path(), profile, id, path);
        }
        let records = folder.path().join("local-documents");
        std::fs::write(records.join("not-a-record"), r"D:\x.html").unwrap();
        let stray = format!("{profile}-{}", ItemId::generate());
        std::fs::write(records.join(stray), r"\\host\x.html").unwrap();
        let mut names = recorded_names(folder.path());
        names.sort_by_key(|(_, id, _)| *id != first);
        assert_eq!(
            names,
            [
                (profile, first, "Смета.html".to_owned()),
                (profile, second, "a.b.png".to_owned()),
            ]
        );
    }
    #[test]
    fn private_and_foreign_tabs_cannot_restore_an_ordinary_local_path() {
        let folder = tempfile::tempdir().unwrap();
        let id = ItemId::generate();
        let profile = ProfileId::generate();
        let path = r"D:\example\test.pdf";
        remember(id, path.to_owned());
        save(folder.path(), profile, id, path);
        assert!(restore(folder.path(), (profile, true), id).is_none());
        assert!(restore(folder.path(), (ProfileId::generate(), false), id).is_none());
        assert!(restore(folder.path(), (profile, false), ItemId::generate()).is_none());
        assert_eq!(
            restore(folder.path(), (profile, false), id).as_deref(),
            Some(path)
        );
        retire(folder.path(), profile, id);
        assert!(restore(folder.path(), (profile, false), id).is_none());
        // A delayed save cannot resurrect an already closed document.
        save(folder.path(), profile, id, path);
        assert!(!bookmark(folder.path(), profile, id).exists());
    }
}
