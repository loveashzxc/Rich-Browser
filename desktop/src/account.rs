//! The Rich account's privileged surface. Chrome sends intents and shows the
//! view it gets back; keys, tokens and copies never leave the native side.
//! The recovery code is the one secret chrome shows, once.
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;
use tauri_specta::Event;

#[cfg(all(windows, feature = "work-product"))]
mod native;
#[cfg(all(windows, feature = "work-product"))]
pub(crate) use native::{before_quit, install};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, specta::Type)]
#[serde(deny_unknown_fields)]
pub(crate) struct AccountKeep {
    pub passwords: bool,
    pub tabs: bool,
    pub bookmarks: bool,
    pub settings: bool,
    pub notes: bool,
    pub extensions: bool,
    pub history: bool,
}

#[derive(Clone, Copy, Debug, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AccountTrouble {
    Unavailable,
    Offline,
    SignedOut,
    NoAccess,
    Full,
    Busy,
    Cancelled,
    WrongPassword,
    WrongCode,
    MistypedCode,
    UnusablePassword,
    Damaged,
    Newer,
    /// The key on the Drive is gone or another one.
    KeyGone,
    TooLarge,
    Unreadable,
    Passwords,
    Failed,
}

/// Where the dialog of turning the account on stands.
#[derive(Clone, Default, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AccountStep {
    #[default]
    Idle,
    /// The person is at Google.
    Waiting,
    /// `existing`: the Drive already holds an account.
    Password {
        existing: bool,
    },
    /// `replacing`: a new code for a standing account.
    Code {
        code: String,
        replacing: bool,
    },
    Failed {
        trouble: AccountTrouble,
    },
}

#[derive(Clone, Serialize, specta::Type)]
pub(crate) struct AccountView {
    pub available: bool,
    pub on: bool,
    pub email: String,
    pub keep: AccountKeep,
    /// Unix seconds of the newest copy from this computer.
    pub last_taken: Option<u32>,
    pub last_size: u32,
    pub trouble: Option<AccountTrouble>,
    pub saving: bool,
    /// A restore is in and the restart it needs was called off.
    pub restart_held: bool,
    pub step: AccountStep,
    /// Extensions of a restored copy that are still to be installed.
    pub offered: Vec<AccountExtension>,
}

#[derive(Clone, Serialize, specta::Type, Event)]
pub(crate) struct AccountChanged(pub(crate) AccountView);

#[derive(Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum AccountAction {
    Show,
    /// `external`: in the computer's usual browser rather than a tab.
    SignIn {
        external: bool,
    },
    Cancel,
    Create {
        password: String,
    },
    Unlock {
        secret: String,
        code: bool,
    },
    /// The person says the recovery code is kept.
    Confirm,
    Save,
    Keep {
        keep: AccountKeep,
    },
    Copies,
    Read {
        file: String,
    },
    Restore {
        keep: AccountKeep,
        save_first: bool,
    },
    ChangePassword {
        password: String,
    },
    NewCode,
    CopyCode,
    SaveCode,
    SignOut,
    DeleteAll,
    /// Stops offering the extensions of a restored copy.
    ForgetExtensions,
}

#[derive(Serialize, specta::Type)]
pub(crate) struct AccountCopy {
    pub file: String,
    pub computer: String,
    pub taken: u32,
    pub here: bool,
}

#[derive(Default, Serialize, specta::Type)]
pub(crate) struct AccountCounts {
    pub passwords: u32,
    pub tabs: u32,
    pub spaces: u32,
    pub bookmarks: u32,
    pub notes: u32,
    pub extensions: u32,
}

#[derive(Clone, Serialize, specta::Type)]
pub(crate) struct AccountExtension {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AccountReply {
    View {
        view: AccountView,
    },
    Copies {
        copies: Vec<AccountCopy>,
    },
    /// What the chosen copy holds.
    Summary {
        counts: AccountCounts,
        holds: AccountKeep,
    },
    /// What came back. The browser has to restart to show it. `partial`:
    /// not all of it did, and it can be done again.
    Restored {
        counts: AccountCounts,
        extensions: Vec<AccountExtension>,
        partial: bool,
    },
    /// The recovery code went to a file.
    Saved {
        on_system_drive: bool,
    },
    Copied,
    Done,
    /// The copy asked for before a restore could not be made; nothing of the
    /// restore was started.
    SaveFailed {
        trouble: AccountTrouble,
    },
    Refused {
        trouble: AccountTrouble,
    },
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn account_call(
    caller: WebviewWindow,
    action: AccountAction,
) -> Result<Option<AccountReply>, ()> {
    if !super::authorize(&caller, super::CallerPolicy::Main, "account_call")
        || super::shutdown_started(tauri::Manager::app_handle(&caller))
    {
        return Ok(None);
    }
    #[cfg(all(windows, feature = "work-product"))]
    return Ok(native::answer(caller, action).await);
    #[cfg(not(all(windows, feature = "work-product")))]
    {
        let _ = action;
        Ok(None)
    }
}
