#[cfg(windows)]
mod handoff;
#[cfg(windows)]
mod manifest;
#[cfg(windows)]
mod private;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod storage;
#[cfg(windows)]
pub(crate) mod transport;
#[cfg(windows)]
pub(crate) use runtime::{fullscreen, start};

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReleaseAction {
    Status,
    Enable,
    Disable,
    Check,
    Later,
    Show,
    Download,
    Restart,
}

#[derive(Clone, Copy, Debug, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum ReleasePhase {
    Idle,
    Checking,
    Available,
    Downloading,
    Ready,
    Restarting,
    Failed,
}

#[derive(Clone, Copy, Debug, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum ReleaseFailure {
    Network,
    Integrity,
    Storage,
    Space,
    Launch,
}
#[cfg(windows)]
use ReleaseFailure as Failure;

#[derive(Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReleaseView {
    phase: ReleasePhase,
    automatic: bool,
    later: bool,
    version: Option<String>,
    ru: Vec<String>,
    en: Vec<String>,
    progress: u8,
    error: Option<ReleaseFailure>,
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn release_update(
    caller: tauri::WebviewWindow,
    app: tauri::AppHandle,
    action: ReleaseAction,
) -> Option<ReleaseView> {
    if !crate::authorize(&caller, crate::CallerPolicy::Main, "release_update")
        || crate::shutdown_started(&app)
    {
        return None;
    }
    #[cfg(windows)]
    {
        runtime::apply(&app, action)
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        None
    }
}
