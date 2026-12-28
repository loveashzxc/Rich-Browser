//! Single owner across all browser windows. No network or installer operations on the UI thread.
use super::{
    handoff,
    manifest::{production_keys, Keys, Release},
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
const DAY: u64 = 86400;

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
    fn check(&mut self, app: &AppHandle, manual: bool) {
        if !matches!(self.phase, Phase::Idle | Phase::Failed | Phase::Available)
            || (self.release.is_some() && self.phase == Phase::Failed)
        {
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
                    Err(()) if manual && s.release.is_none() => s.fail(Failure::Network),
                    Err(()) => {
                        s.phase = if s.release.is_some() {
                            Phase::Available
                        } else {
                            Phase::Idle
                        }
                    }
                }
            });
        });
    }
    fn download(&mut self, app: &AppHandle) {
        let Some(release) = self.release.clone() else {
            return;
        };
        if !matches!(self.phase, Phase::Available | Phase::Failed) {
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
        let (Some(file), Some(release)) = (self.file.take(), self.release.clone()) else {
            return;
        };
        self.phase = Phase::Restarting;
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
        Action::Later | Action::Show => {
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
            if persist(LATER, 0) {
                s.later = 0
            }
            s.check(app, true);
        }
        Action::Download => s.download(app),
        Action::Restart => s.restart(app),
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
    let visible = if crate::content_fullscreen::held() {
        None
    } else {
        state.lock().ok().map(|s| s.view())
    };
    crate::emit_to_privileged(app, crate::MAIN_LABEL, "rich:release", &visible);
}

pub(crate) fn start(app: &AppHandle) {
    handoff::startup_complete();
    if app.config().identifier != "app.richbrowser" {
        return;
    }
    let Some(keys) = production_keys() else {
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
    }));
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
                s.check(&app, false);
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
    fn checks_are_daily_and_failed_automatic_checks_wait_an_hour() {
        assert_eq!(next_check(100, true), 3700);
        assert!((DAY..DAY + 1800).contains(&next_check(0, false)));
    }
}
