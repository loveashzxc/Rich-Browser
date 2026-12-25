//! Which window a privileged webview's commands act in. The label comes from
//! Tauri's invoke message, so a document cannot name another window.

use tauri::ipc::{CommandArg, CommandItem, InvokeError};
use tauri::{Manager, Runtime};
use zephium_app::Handle;
use zephium_core::ids::WindowId;

/// `Some(None)` is chrome that belongs to no window and acts in the one in
/// front; `None` is not browser chrome and gets no shell at all.
fn chrome_window(label: &str) -> Option<Option<WindowId>> {
    match label {
        crate::overlay::PANEL_LABEL => Some(None),
        _ => crate::secondary_windows::window_id(label).map(Some),
    }
}

/// The shell, sending on behalf of the window whose chrome is `label`.
pub(crate) fn shell_for<R: Runtime>(app: &impl Manager<R>, label: &str) -> Option<Handle> {
    let window = chrome_window(label)?;
    let shell = app.try_state::<Handle>()?;
    Some(match window {
        Some(window) => shell.for_window(window),
        None => shell.inner().clone(),
    })
}

/// [`shell_for`] the webview that invoked a command; other callers are refused.
pub(crate) struct CallerShell(Handle);

impl CallerShell {
    /// For Rust code calling a command: `shell` already speaks for its window.
    pub(crate) fn bound(shell: Handle) -> Self {
        Self(shell)
    }

    /// As `State::inner`: the handle itself, still bound to the window.
    pub(crate) fn inner(&self) -> &Handle {
        &self.0
    }
}

impl std::ops::Deref for CallerShell {
    type Target = Handle;

    fn deref(&self) -> &Handle {
        &self.0
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for CallerShell {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let webview = command.message.webview_ref();
        shell_for(webview, webview.label())
            .map(Self)
            .ok_or_else(|| InvokeError::from("no window for this caller"))
    }
}

// Injected, as Tauri's own state is: no part of the generated command.
impl specta::function::FunctionArg for CallerShell {
    fn to_datatype(_: &mut specta::Types) -> Option<specta::datatype::DataType> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::windows::FIRST_WINDOW;

    #[test]
    fn only_browser_chrome_gets_a_window() {
        assert_eq!(chrome_window(crate::MAIN_LABEL), Some(Some(FIRST_WINDOW)));
        assert_eq!(chrome_window(crate::overlay::PANEL_LABEL), Some(None));
        assert_eq!(chrome_window("window-2"), Some(Some(2)));
        for foreign in ["content", "panel-other", "main-2", "Main", ""] {
            assert_eq!(chrome_window(foreign), None, "{foreign}");
        }
    }
}
