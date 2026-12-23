//! A password the person copied. It carries the marks that keep it out of the
//! clipboard history and off other devices, and leaves the clipboard soon,
//! unless something else was copied since. It is never logged.
use std::sync::Mutex;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

/// Long enough to reach the field it is for.
pub(super) const KEPT: Duration = Duration::from_secs(45);
const CF_UNICODETEXT: u32 = 13;

/// Names the copy that is still ours to clear.
type Mark = [u8; 16];
static COPIED: Mutex<Option<Mark>> = Mutex::new(None);

struct Opened;

impl Opened {
    fn new(owner: Option<HWND>) -> Option<Self> {
        // Another program may hold the clipboard for a moment.
        (0..5).find_map(|attempt| {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            // SAFETY: opened for this thread, which closes it on drop.
            unsafe { OpenClipboard(owner) }.ok().map(|()| Self)
        })
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: this value exists only while this thread holds it open.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Marks a clipboard entry for Windows' own monitors. Any data does, so this
/// one also says which copy it is.
fn private_format() -> u32 {
    // SAFETY: a constant, terminated name.
    unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) }
}

/// Puts one format on the clipboard this thread has open and owns.
fn put(format: u32, bytes: &[u8]) -> Option<()> {
    if format == 0 {
        return None;
    }
    // SAFETY: the block is written within its own size while locked. The
    // system owns it once SetClipboardData succeeds, and it is freed here
    // when that fails.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let start = GlobalLock(memory).cast::<u8>();
        if !start.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
            let _ = GlobalUnlock(memory);
            if SetClipboardData(format, Some(HANDLE(memory.0))).is_ok() {
                return Some(());
            }
        }
        let _ = GlobalFree(Some(memory));
    }
    None
}

/// Whether the open clipboard still holds the copy with this mark.
fn holds(mark: &Mark) -> bool {
    // SAFETY: the clipboard is open on this thread, so the block stays valid
    // and unchanged. Only its own size is read.
    unsafe {
        let Ok(data) = GetClipboardData(private_format()) else {
            return false;
        };
        let memory = HGLOBAL(data.0);
        let size = GlobalSize(memory);
        let start = GlobalLock(memory).cast::<u8>().cast_const();
        if start.is_null() {
            return false;
        }
        // The system may round the block up.
        let same =
            size >= mark.len() && std::slice::from_raw_parts(start, mark.len()) == mark.as_slice();
        let _ = GlobalUnlock(memory);
        same
    }
}

fn copied() -> std::sync::MutexGuard<'static, Option<Mark>> {
    COPIED.lock().unwrap_or_else(|held| held.into_inner())
}

/// Copies a password for `window`. All of its marks go first, and without
/// every one of them the password does not go at all.
pub(super) fn copy(window: isize, secret: &str) -> Option<Mark> {
    let mut mark = Mark::default();
    getrandom::fill(&mut mark).ok()?;
    let mut copied = copied();
    let _opened = Opened::new(Some(HWND(window as *mut _)))?;
    // SAFETY: the clipboard is open on this thread; the names are constants.
    let (history, cloud) = unsafe {
        EmptyClipboard().ok()?;
        (
            RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
        )
    };
    // UTF-16 never takes more units than UTF-8 takes bytes, so it stays put.
    let mut text = Vec::<u8>::with_capacity(2 * secret.len() + 2);
    text.extend(secret.encode_utf16().chain([0]).flat_map(u16::to_ne_bytes));
    let put = put(private_format(), &mark)
        .and_then(|()| put(history, &0u32.to_ne_bytes()))
        .and_then(|()| put(cloud, &0u32.to_ne_bytes()))
        .and_then(|()| put(CF_UNICODETEXT, &text));
    text.fill(0);
    std::hint::black_box(&text);
    if put.is_none() {
        // SAFETY: still open on this thread.
        let _ = unsafe { EmptyClipboard() };
        return None;
    }
    *copied = Some(mark);
    Some(mark)
}

/// Clears that copy, or with `None` whichever is left when the app closes.
/// Whatever was copied since stays. False while another program holds the
/// clipboard: the copy is then still ours to clear.
pub(crate) fn clear(only: Option<Mark>) -> bool {
    let mut copied = copied();
    let Some(mark) = copied.take_if(|mark| only.is_none_or(|only| only == *mark)) else {
        return true;
    };
    let Some(_opened) = Opened::new(None) else {
        *copied = Some(mark);
        return false;
    };
    if holds(&mark) {
        // SAFETY: open on this thread.
        let _ = unsafe { EmptyClipboard() };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowStationW(
            name: *const u16,
            flags: u32,
            access: u32,
            security: *const std::ffi::c_void,
        ) -> *mut std::ffi::c_void;
        fn SetProcessWindowStation(station: *mut std::ffi::c_void) -> i32;
        fn CreateDesktopW(
            name: *const u16,
            device: *const u16,
            mode: *const std::ffi::c_void,
            flags: u32,
            access: u32,
            security: *const std::ffi::c_void,
        ) -> *mut std::ffi::c_void;
        fn SetThreadDesktop(desktop: *mut std::ffi::c_void) -> i32;
    }

    /// Moves this process to a window station of its own. A clipboard belongs
    /// to its station, so nothing here touches the person's.
    fn own_clipboard() -> isize {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
        };
        const ALL: u32 = 0x1000_0000;
        // SAFETY: plain creation calls with constant names; the station and
        // the desktop live as long as this test process.
        unsafe {
            let station = CreateWindowStationW(std::ptr::null(), 0, ALL, std::ptr::null());
            assert!(!station.is_null(), "{}", std::io::Error::last_os_error());
            assert_ne!(SetProcessWindowStation(station), 0);
            let desktop = CreateDesktopW(
                w!("synthetic").as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                ALL,
                std::ptr::null(),
            );
            assert!(!desktop.is_null(), "{}", std::io::Error::last_os_error());
            assert_ne!(SetThreadDesktop(desktop), 0);
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .unwrap()
            .0 as isize
        }
    }

    fn has(name: windows::core::PCWSTR) -> bool {
        // SAFETY: a constant name and no pointers kept.
        unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(name)) }.is_ok()
    }

    fn text() -> bool {
        // SAFETY: the call takes no pointers.
        unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_ok()
    }

    #[test]
    #[ignore = "moves its whole process to another window station; run alone"]
    fn native_copied_password_is_marked_private_and_only_its_own_copy_is_cleared() {
        std::thread::spawn(|| {
            let window = own_clipboard();
            let first = copy(window, "invented secret").unwrap();
            assert!(text());
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("CanUploadToCloudClipboard"),
            ] {
                assert!(has(name));
            }
            let second = copy(window, "another invented secret").unwrap();
            clear(Some(first));
            assert!(text(), "an earlier copy's time is not this one's");
            clear(Some(second));
            assert!(!text(), "its time is over");

            let third = copy(window, "a third").unwrap();
            {
                let _opened = Opened::new(Some(HWND(window as *mut _))).unwrap();
                // SAFETY: open on this thread.
                unsafe { EmptyClipboard() }.unwrap();
                put(CF_UNICODETEXT, &[b'x', 0, 0, 0]).unwrap();
            }
            clear(Some(third));
            assert!(text(), "what the person copied since stays");

            copy(window, "a fourth").unwrap();
            clear(None);
            assert!(!text(), "nothing stays behind the app");
        })
        .join()
        .unwrap();
    }
}
