//! Privileged chrome orchestrates local translation. Page batches travel
//! between the isolated document world and the worker through Rust alone.
mod language;
mod models;
mod worker;
use crate::{authorize, shutdown_started, CallerPolicy};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::sync::{oneshot, Notify};
use zephium_core::ids::{ItemId, WindowId};

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Request {
    op: String,
    tab: String,
    doc: String,
    job: String,
    from: String,
    to: String,
    private: bool,
}
#[derive(Default)]
struct Job {
    private: bool,
    id: String,
    stopped: AtomicBool,
    cancelled: Notify,
    received: AtomicUsize,
}
impl Job {
    fn active(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }
    fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        self.cancelled.notify_one();
    }
}

type Jobs = HashMap<(String, String), Arc<Job>>;
static JOBS: LazyLock<Mutex<Jobs>> = LazyLock::new(Default::default);
fn remove(app: &AppHandle, match_job: impl Fn(&str, &str, &Job) -> bool) {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let mut removed = false;
    let mut private = false;
    jobs.retain(|(label, id), job| {
        if !match_job(label, id, job) {
            return true;
        }
        job.cancel();
        private |= job.private;
        removed = true;
        false
    });
    let unload = removed && (jobs.is_empty() || private);
    drop(jobs);
    if unload {
        worker::release(app)
    }
}
pub(crate) fn retain(label: &str, state: &zephium_ipc::ItemsState, app: &AppHandle) {
    remove(app, |window, id, _| {
        window == label && !state.tabs.iter().any(|tab| tab.id == id)
    });
}
pub(crate) fn close(label: &str, app: &AppHandle) {
    remove(app, |window, _, _| window == label);
}
pub(crate) fn pressure(app: &AppHandle) {
    worker::release(app)
}
async fn page(app: &AppHandle, window: WindowId, id: ItemId, input: Value) -> Option<Value> {
    let (tx, rx) = oneshot::channel();
    app.run_on_main_thread(move || {
        zephium_engine::translation_step(window, id, input, move |result| {
            let _ = tx.send(result);
        });
    })
    .ok()?;
    tokio::time::timeout(Duration::from_secs(8), rx)
        .await
        .ok()?
        .ok()
        .filter(|v| !v.is_null())
}

fn sources() -> Vec<&'static str> {
    let pairs = models::CATALOG.iter().filter(|pair| pair.target == "en");
    std::iter::once("en")
        .chain(pairs.map(|pair| pair.source.as_str()))
        .collect()
}

/// Replaces what the site declares with the language its text is in, or with
/// nothing when that does not tell. The text goes no further.
fn read_language(info: &mut Value) {
    let texts = info.as_object_mut().and_then(|info| info.remove("texts"));
    let Some(texts) = texts.and_then(|texts| serde_json::from_value::<Vec<String>>(texts).ok())
    else {
        return;
    };
    let hint = language::declared(info["lang"].as_str().unwrap_or_default());
    info["lang"] = json!(language::detect(&texts, hint, &sources()).unwrap_or_default());
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn translate(caller: WebviewWindow, request: String) -> Option<String> {
    if !authorize(&caller, CallerPolicy::Main, "translate")
        || shutdown_started(caller.app_handle())
        || request.len() > 2048
    {
        return None;
    }
    let input = serde_json::from_str(&request).ok()?;
    handle(&caller, input).await.map(|v| v.to_string())
}

async fn handle(caller: &WebviewWindow, r: Request) -> Option<Value> {
    let app = caller.app_handle();
    let label = caller.label();
    let window = crate::secondary_windows::window_id(label)?;
    if r.op == "catalog" {
        let mut targets = vec!["en"];
        for pair in models::CATALOG.iter().filter(|pair| pair.target != "en") {
            targets.push(&pair.target);
        }
        return Some(json!({"sources":sources(),"targets":targets}));
    }
    let id = ItemId::parse(&r.tab)?;
    let args = json!({"op":r.op,"doc":r.doc,"job":r.job,"from":r.from,"to":r.to});
    let key = (label.to_owned(), r.tab.clone());
    match r.op.as_str() {
        "info" => {
            let mut info = page(app, window, id, args).await?;
            read_language(&mut info);
            return Some(info);
        }
        // The selected text's own language; `from` is the page's.
        "language" => {
            let answer = page(app, window, id, json!({"op":"selection","doc":r.doc})).await?;
            let texts: Vec<String> = serde_json::from_value(answer["texts"].clone()).ok()?;
            let found = language::detect(&texts, &r.from, &sources());
            return Some(json!(found.unwrap_or_default()));
        }
        "release" | "restore" => {
            remove(app, |w, t, j| {
                w == label && t == r.tab && (r.job.is_empty() || j.id == r.job)
            });
            return if r.op == "restore" {
                page(app, window, id, args).await
            } else {
                Some(json!(true))
            };
        }
        "progress" => {
            let jobs = JOBS.lock().ok()?;
            let job = jobs.get(&key)?;
            return (job.id == r.job).then(|| json!(job.received.load(Ordering::Relaxed)));
        }
        "anchor" => {
            let mut answer = page(app, window, id, json!({"op":"selection","doc":r.doc})).await?;
            answer.as_object_mut()?.remove("texts");
            return Some(answer);
        }
        _ => {}
    }
    let route = models::route(&r.from, &r.to)?;
    let dir = app
        .path()
        .app_local_data_dir()
        .ok()?
        .join("translation-models-v1");
    if r.op == "quote" {
        return Some(json!(models::total(&models::missing(dir, route).await?)));
    }
    if !matches!(
        r.op.as_str(),
        "download" | "begin" | "next" | "resume" | "selection"
    ) || r.job.is_empty()
        || r.doc.is_empty()
    {
        return None;
    }
    let job = {
        let mut jobs = JOBS.lock().ok()?;
        if jobs.get(&key).is_some_and(|j| j.id != r.job) {
            if r.op == "next" {
                return None;
            }
            jobs.remove(&key)?.cancel();
        }
        jobs.entry(key)
            .or_insert_with(|| {
                Arc::new(Job {
                    id: r.job.clone(),
                    private: r.private,
                    ..Default::default()
                })
            })
            .clone()
    };
    if r.op == "download" {
        let files = models::missing(dir.clone(), route).await?;
        job.received.store(0, Ordering::Relaxed);
        models::install(&dir, files, &job).await?;
        return Some(json!(true));
    }
    let batch = page(app, window, id, args).await?;
    let texts: Vec<String> = serde_json::from_value(batch["texts"].clone()).ok()?;
    if texts.is_empty() {
        return Some(json!(false));
    }
    let output = worker::run(app, dir, route, &texts, &job).await?;
    if !job.active() {
        return None;
    }
    if r.op == "selection" {
        let info = page(app, window, id, json!({"op":"info"})).await?;
        return (info["doc"] == r.doc && job.active()).then(|| json!(output.first()));
    }
    page(
        app,
        window,
        id,
        json!({"op":"apply","doc":r.doc,"job":r.job,"batch":batch["batch"],"texts":output}),
    )
    .await?;
    Some(batch["more"].clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_revokes_a_pending_reply() {
        let job = Job::default();
        assert!(job.active());
        job.cancel();
        assert!(!job.active());
    }
    #[test]
    fn the_text_decides_the_language_and_stays_here() {
        let german = "Der Gletscher zieht sich jedes Jahr weiter zurück, und alle im Tal sehen es.";
        let mut info = json!({"doc":"d","lang":"en-US","texts":[german]});
        read_language(&mut info);
        assert_eq!(info, json!({"doc":"d","lang":"de"}));
        let mut open = json!({"doc":"d","lang":"de","texts":["OK"]});
        read_language(&mut open);
        assert_eq!(open, json!({"doc":"d","lang":""}));
        // A translated page sends no text and keeps its language.
        let mut translated = json!({"doc":"d","lang":"de","job":"j"});
        read_language(&mut translated);
        assert_eq!(translated["lang"], "de");
    }
    #[test]
    fn callers_cannot_supply_a_url_script_or_text() {
        for key in ["url", "script", "text", "path", "sha256"] {
            assert!(serde_json::from_value::<Request>(json!({key:"x"})).is_err());
        }
    }
}
