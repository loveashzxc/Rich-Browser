//! Rendezvous with the verified installer. An event does not grant permission to install.
use super::Failure;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
};

pub(super) struct Pending(HANDLE);

impl Pending {
    pub(super) fn new() -> Result<Self, Failure> {
        let name = HSTRING::from(format!(r"Local\RichBrowser-Update-{}", std::process::id()));
        // SAFETY: the name lives through the call and Pending owns the resulting handle.
        unsafe { CreateEventW(None, true, false, &name) }
            .map(Self)
            .map_err(|_| Failure::Launch)
    }

    pub(super) fn wait(&self, child: &mut std::process::Child) -> Result<(), Failure> {
        for _ in 0..150 {
            // SAFETY: self retains the event until the end of the wait.
            if unsafe { WaitForSingleObject(self.0, 100) } == WAIT_OBJECT_0 {
                return Ok(());
            }
            if !matches!(child.try_wait(), Ok(None)) {
                break;
            }
        }
        Err(Failure::Launch)
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of the handle.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) fn startup_complete() -> bool {
    let Some(pid) = std::env::var("RICH_UPDATE_PARENT")
        .ok()
        .and_then(|n| n.parse::<u32>().ok())
    else {
        return false;
    };
    let name = HSTRING::from(format!(r"Local\RichBrowser-Started-{pid}"));
    // SAFETY: the handle is valid until closed here. No paths come from the parent.
    unsafe {
        if let Ok(handle) = OpenEventW(EVENT_MODIFY_STATE, false, &name) {
            let signalled = SetEvent(handle).is_ok();
            let _ = CloseHandle(handle);
            return signalled;
        }
    }
    false
}
