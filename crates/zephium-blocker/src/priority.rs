//! Runs list-update work below the priority of the pages being browsed.

/// Runs `work` at background priority on the calling thread, then restores the
/// thread's own priority, also when `work` unwinds. The compiler thread is
/// shared with the profile compiles that hold first pages, so it must never
/// stay lowered.
pub(crate) fn in_background<T>(work: impl FnOnce() -> T) -> T {
    let _restore = Lowered::begin();
    work()
}

struct Lowered {
    #[cfg(target_os = "macos")]
    previous: Option<u32>,
    #[cfg(target_os = "windows")]
    lowered: bool,
}

impl Lowered {
    #[cfg(target_os = "windows")]
    #[allow(unsafe_code)]
    fn begin() -> Self {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        };
        // SAFETY: the pseudo-handle names the calling thread.
        let lowered =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) }.is_ok();
        Self { lowered }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn begin() -> Self {
        Self {}
    }
}

impl Drop for Lowered {
    #[cfg(target_os = "windows")]
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_END,
        };
        if self.lowered {
            // SAFETY: the pseudo-handle names the calling thread.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn drop(&mut self) {}
}
