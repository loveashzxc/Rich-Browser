//! The clipboard's text, for the paste a person chose in a field of chrome.
//!
//! Chrome's own documents may not read the clipboard, and pages never reach
//! this. It is read once for each choice, is not kept and is not logged.

use tauri::WebviewWindow;

/// The longest text a field is given, in UTF-16 units. A longer one is
/// refused whole: part of it would look like all of it.
const MAX_UNITS: usize = 2 * 1024 * 1024;

/// The text on the clipboard, or None when there is none or it is too long.
#[tauri::command]
#[specta::specta]
pub(crate) async fn clipboard_text(caller: WebviewWindow) -> Option<String> {
    use tauri::Manager;
    if !super::authorize(&caller, super::CallerPolicy::Main, "clipboard_text")
        || super::shutdown_started(caller.app_handle())
    {
        return None;
    }
    // The owner of the clipboard may take its time to render the text.
    tauri::async_runtime::spawn_blocking(read)
        .await
        .ok()
        .flatten()
}

/// The text before the first NUL, if it fits.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn text(units: &[u16]) -> Option<String> {
    let end = units.iter().position(|unit| *unit == 0)?;
    (end > 0 && end <= MAX_UNITS).then(|| String::from_utf16_lossy(&units[..end]))
}

#[cfg(target_os = "windows")]
fn read() -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;
    const ATTEMPTS: u32 = 5;

    struct Opened;
    impl Drop for Opened {
        fn drop(&mut self) {
            // SAFETY: this value exists only while this thread holds it open.
            let _ = unsafe { CloseClipboard() };
        }
    }

    // SAFETY: the call takes no pointers.
    unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.ok()?;
    // Another program may hold the clipboard for a moment.
    let _opened = (0..ATTEMPTS).find_map(|attempt| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // SAFETY: no window is named, so this thread alone owns the opening.
        unsafe { OpenClipboard(None) }.ok().map(|()| Opened)
    })?;
    // SAFETY: the clipboard is open on this thread until `_opened` drops, so
    // the handle stays valid and nobody writes to it. The lock is released
    // before that, and the slice stays inside the size the system reports.
    unsafe {
        let memory = HGLOBAL(GetClipboardData(CF_UNICODETEXT).ok()?.0);
        let units = GlobalSize(memory) / size_of::<u16>();
        let start = GlobalLock(memory).cast::<u16>().cast_const();
        if start.is_null() {
            return None;
        }
        let read = text(std::slice::from_raw_parts(start, units.min(MAX_UNITS + 1)));
        let _ = GlobalUnlock(memory);
        read
    }
}

#[cfg(not(target_os = "windows"))]
fn read() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_ends_at_its_terminator_and_is_never_cut_short() {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        assert_eq!(text(&wide("привет 🌿\0rest")).as_deref(), Some("привет 🌿"));
        assert_eq!(text(&wide("\0")), None);
        assert_eq!(text(&[]), None);
        assert_eq!(text(&wide("no end")), None, "an unterminated block");
        let mut long = vec![u16::from(b'a'); MAX_UNITS];
        long.push(0);
        assert!(text(&long).is_some());
        long.insert(0, u16::from(b'a'));
        assert_eq!(text(&long), None, "too long is refused whole");
        assert_eq!(text(&long[..=MAX_UNITS]), None);
        assert_eq!(text(&[0xd800, 0]).as_deref(), Some("\u{fffd}"));
    }

    #[test]
    fn only_the_main_window_reads_it_and_nothing_is_written_down() {
        let source = include_str!("clipboard.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let command = source.split("fn clipboard_text(").nth(1).unwrap();
        let guard = command.find("CallerPolicy::Main").unwrap();
        assert!(guard < command.find("spawn_blocking(read)").unwrap());
        assert!(command.contains("shutdown_started("));
        for log in ["println!", "eprintln!", "log::", "tracing::", "emit"] {
            assert!(!source.contains(log), "{log}");
        }
    }
}
