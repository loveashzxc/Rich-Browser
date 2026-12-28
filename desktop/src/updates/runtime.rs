//! Single owner across all browser windows. No network or installer operations on the UI thread.
use super::{
    handoff,
    manifest::{Keys, Release},
    storage::{self, Download},
    transport, Failure, ReleaseAction as Action, ReleasePhase as Phase, ReleaseView as View,
};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use zephium_core::ports::store::Store as _;

const AUTOMATIC: &str = "rich.update.auto";
const LATER: &str = "rich.update.later";
const RETRY: &str = "rich.update.retry";
const NEWS: &str = "rich.update.notes";
const DAY: u64 = 86400;

// Only the card can acknowledge an installation or queue a restart.
#[derive(Clone, serde::Serialize)]
struct Card {
    #[serde(flatten)]
    view: View,
    waiting: bool,
    queued: bool,
    installed: bool,
}

struct State {
    keys: Keys,
    automatic: bool,
    later: u64,
    due: u64,
    phase: Phase,
    error: Option<Failure>,
    release: Option<Release>,
    progress: u8,
    file: Option<Download>,
    news: Option<super::manifest::ReleaseNotes>,
    waiting: bool,
    queued: bool,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn timestamp(key: &str) -> u64 {
    crate::app_setting(key)
        .and_then(|s| s.parse().ok())
        .unwrap_or_default()
}
fn persist(key: &str, value: impl ToString) -> bool {
    crate::APP_STORE
        .get()
        .is_some_and(|s| s.set_app_setting(key.into(), value.to_string()))
}
fn next_check(start: u64, failed: bool) -> u64 {
    if failed {
        start + 3600
    } else {
        start + DAY + u64::from(getrandom::u32().unwrap_or_default() % 1800)
    }
}
impl State {
    fn card(&self) -> Card {
        let mut view = self.view();
        if let Some(news) = &self.news {
            view.phase = Phase::Available;
            view.version = Some(env!("CARGO_PKG_VERSION").into());
            view.ru.clone_from(&news.ru);
            view.en.clone_from(&news.en);
            view.later = false;
        }
        Card {
            view,
            waiting: self.waiting && matches!(self.phase, Phase::Ready | Phase::Available),
            queued: self.queued,
            installed: self.news.is_some(),
        }
    }

    fn view(&self) -> View {
        let r = self.release.as_ref();
        View {
            automatic: self.automatic,
            later: self.later > now(),
            phase: self.phase,
            version: r.map(|r| r.version.clone()),
            ru: r.map(|r| r.notes.ru.clone()).unwrap_or_default(),
            en: r.map(|r| r.notes.en.clone()).unwrap_or_default(),
            progress: self.progress,
            error: self.error,
        }
    }
    fn fail(&mut self, reason: Failure) {
        self.error = Some(reason);
        self.phase = Phase::Failed;
    }
    fn check(&mut self, app: &AppHandle, manual: bool, retry: bool) {
        if !matches!(self.phase, Phase::Idle | Phase::Failed | Phase::Available) {
            return;
        }
        self.phase = Phase::Checking;
        self.error = None;
        let keys = self.keys;
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let result = transport::check(&keys).await;
            change(&app, |s| {
                s.due = next_check(now(), result.is_err());
                persist(RETRY, if result.is_err() { s.due } else { 0 });
                match result {
                    Ok(r) => {
                        s.release = r;
                        s.phase = if s.release.is_some() {
                            Phase::Available
                        } else {
                            Phase::Idle
                        };
                    }
                    Err(()) if manual => s.fail(Failure::Network),
                    Err(()) => {
                        s.phase = if s.release.is_some() {
                            Phase::Available
                        } else {
                            Phase::Idle
                        }
                    }
                }
                if retry && s.phase == Phase::Available {
                    s.download(&app);
                }
            });
        });
    }
    fn download(&mut self, app: &AppHandle) {
        let Some(release) = self.release.clone() else {
            return;
        };
        if self.phase != Phase::Available {
            return;
        }
        let Ok(base) = app.path().app_local_data_dir() else {
            return self.fail(Failure::Storage);
        };
        self.phase = Phase::Downloading;
        self.progress = 0;
        self.error = None;
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let result = storage::download(base, release, |progress| {
                change(&app, |s| s.progress = progress)
            })
            .await;
            change(&app, |s| match result {
                Ok(file) => {
                    s.file = Some(file);
                    s.phase = Phase::Ready;
                }
                Err(reason) => s.fail(reason),
            });
        });
    }
    fn restart(&mut self, app: &AppHandle) {
        if self.phase != Phase::Ready {
            return;
        }
        self.queued = false;
        if cfg!(feature = "rich-update-qa") {
            return self.fail(Failure::Launch);
        }
        let (Some(file), Some(release)) = (self.file.take(), self.release.clone()) else {
            return;
        };
        self.phase = Phase::Restarting;
        if let Ok(notes) = serde_json::to_string(&release.notes) {
            persist(NEWS, notes);
        }
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || match file.launch(&release) {
            Ok(()) => app.exit(0),
            Err(reason) => change(&app, |s| s.fail(reason)),
        });
    }
}

fn change(app: &AppHandle, f: impl FnOnce(&mut State)) {
    if crate::shutdown_started(app) {
        return;
    }
    let state = app.state::<Mutex<State>>();
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut s);
    drop(s);
    publish(app);
}
pub(super) fn apply(app: &AppHandle, action: Action) -> Option<View> {
    let state = app.try_state::<Mutex<State>>()?;
    let mut s = state.lock().ok()?;
    match action {
        Action::Status => return Some(s.view()),
        Action::Enable | Action::Disable => {
            let value = matches!(action, Action::Enable);
            if persist(AUTOMATIC, value) {
                s.automatic = value
            } else {
                return None;
            }
        }
        Action::Later if s.news.is_some() => s.news = None,
        Action::Later | Action::Show => {
            s.queued = false;
            let until = if matches!(action, Action::Later) {
                now() + DAY
            } else {
                0
            };
            if persist(LATER, until) {
                s.later = until
            } else {
                return None;
            }
        }
        Action::Check => {
            s.news = None;
            s.queued = false;
            if persist(LATER, 0) {
                s.later = 0
            }
            s.check(app, true, false);
        }
        Action::Download if s.phase == Phase::Failed => s.check(app, true, true),
        Action::Download if s.waiting && s.phase == Phase::Available => s.queued = true,
        Action::Download => s.download(app),
        Action::Restart if s.phase == Phase::Ready => s.queued = true,
        Action::Restart => return None,
    }
    let view = s.view();
    drop(s);
    publish(app);
    Some(view)
}

// Never evaluate JavaScript while holding the updater mutex. Read the
// current visibility on the UI thread, in order with fullscreen transitions.
fn publish(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || fullscreen(&handle));
}

pub(crate) fn fullscreen(app: &AppHandle) {
    let Some(state) = app.try_state::<Mutex<State>>() else {
        return;
    };
    let view = state.lock().ok().map(|s| s.card());
    let windows = crate::secondary_windows::all(app);
    let front = crate::secondary_windows::front_label(app);
    let owner = card_owner(
        &front,
        crate::content_fullscreen::held(),
        windows.iter().map(|w| {
            (
                w.label(),
                w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true),
            )
        }),
    );
    for window in windows.iter().filter(|w| Some(w.label()) != owner) {
        crate::emit_to_privileged(app, window.label(), "rich:release-card", &None::<Card>);
    }
    if let Some(label) = owner {
        crate::emit_to_privileged(app, label, "rich:release-card", &view);
    }
    let status = state.lock().ok().map(|s| s.view());
    if let Some(s) = status {
        crate::secondary_windows::broadcast(app, "rich:release", &s);
    }
}

fn card_owner<'a>(
    front: &str,
    fullscreen: bool,
    windows: impl Iterator<Item = (&'a str, bool)>,
) -> Option<&'a str> {
    if fullscreen {
        return None;
    }
    windows
        .filter(|(_, visible)| *visible)
        .map(|(label, _)| label)
        .max_by_key(|label| *label == front)
}

pub(super) fn keys_for(identity: &str) -> Option<Keys> {
    #[cfg(not(feature = "rich-update-qa"))]
    {
        if identity != "app.richbrowser" {
            return None;
        }
        super::manifest::production_keys()
    }
    #[cfg(feature = "rich-update-qa")]
    {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        if identity != "app.richbrowser.nightcheck" {
            return None;
        }
        let public = |seed| {
            Ed25519KeyPair::from_seed_unchecked(&[seed; 32])
                .ok()?
                .public_key()
                .as_ref()
                .try_into()
                .ok()
        };
        Some([public(31)?, public(42)?])
    }
}

fn monitor_downloads(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        while !crate::shutdown_started(&app) {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let needs_check = app.state::<Mutex<State>>().lock().is_ok_and(|s| {
                matches!(s.phase, Phase::Available | Phase::Ready) && s.later <= now()
            });
            if !needs_check {
                continue;
            }
            let target = app.clone();
            let _ = app.run_on_main_thread(move || {
                // Only an explicit restart queues installation. Failure to acquire
                // the host leaves the file ready and can never close the browser.
                zephium_engine::downloads_in_progress(move |active| {
                    if crate::shutdown_started(&target) {
                        return;
                    }
                    let state = target.state::<Mutex<State>>();
                    let Ok(mut s) = state.lock() else { return };
                    if !matches!(s.phase, Phase::Available | Phase::Ready) {
                        return;
                    }
                    if active == s.waiting && (active || !s.queued) {
                        return;
                    }
                    s.waiting = active;
                    if !active && s.queued {
                        s.queued = false;
                        if s.phase == Phase::Ready {
                            s.restart(&target);
                        } else {
                            s.download(&target);
                        }
                    }
                    drop(s);
                    publish(&target);
                });
            });
        }
    });
}

pub(crate) fn start(app: &AppHandle) {
    let installed = handoff::startup_complete();
    let identity = app.config().identifier.as_str();
    if identity == "app.richbrowser"
        || (cfg!(feature = "rich-update-qa") && identity == "app.richbrowser.nightcheck")
    {
        if let Ok(root) = app.path().app_local_data_dir() {
            let started = SystemTime::now();
            tauri::async_runtime::spawn_blocking(move || storage::cleanup(&root, started));
        }
    }
    let Some(keys) = keys_for(identity) else {
        return;
    };
    let t = now();
    app.manage(Mutex::new(State {
        keys,
        automatic: crate::app_setting(AUTOMATIC).as_deref() != Some("false"),
        later: timestamp(LATER).min(t + DAY),
        due: timestamp(RETRY).clamp(t + 60, t + 3600),
        phase: Phase::Idle,
        error: None,
        release: None,
        progress: 0,
        file: None,
        waiting: false,
        queued: false,
        news: installed.then(|| {
            crate::app_setting(NEWS)
                .filter(|n| n.len() <= super::manifest::MAX_METADATA)
                .and_then(|n| serde_json::from_str(&n).ok())
                .unwrap_or(super::manifest::ReleaseNotes {
                    ru: vec![],
                    en: vec![],
                })
        }),
    }));
    monitor_downloads(app.clone());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            if crate::shutdown_started(&app) {
                break;
            }
            let owner = app.state::<Mutex<State>>();
            let Ok(mut s) = owner.lock() else { break };
            let t = now();
            let elapsed = s.later > 0 && s.later <= t;
            if elapsed {
                s.later = 0;
            }
            if s.automatic && t >= s.due {
                s.check(&app, false, false);
            }
            drop(s);
            if elapsed {
                publish(&app);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_windows_receive_the_card_only_when_in_front() {
        let both = [("main", true), ("second", true)];
        assert_eq!(
            card_owner("second", false, both.into_iter()),
            Some("second")
        );
        assert_eq!(
            card_owner(
                "main",
                false,
                [("main", false), ("second", true)].into_iter()
            ),
            Some("second")
        );
        assert_eq!(
            card_owner("late", false, both.into_iter().chain([("late", true)])),
            Some("late")
        );
        assert_eq!(card_owner("second", true, both.into_iter()), None);
        assert_eq!(
            card_owner("main", false, [("main", false)].into_iter()),
            None
        );
    }
    #[test]
    fn checks_are_daily_and_failed_automatic_checks_wait_an_hour() {
        assert_eq!(next_check(100, true), 3700);
        assert!((DAY..DAY + 1800).contains(&next_check(0, false)));
    }
}
