//! Signs the sound of this browser's own pages in the Windows volume mixer.
//! WebView2 plays through a process of its own, which the mixer would name
//! after that process's file. Only sessions of processes this browser started
//! are signed; volume and mute are never read or set.
//!
//! Nothing is polled: Windows tells of new sessions and of changed devices,
//! and one thread, started by the first page to play sound, answers.
use std::sync::mpsc::{channel, Sender};
use std::sync::Once;

use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eRender, EDataFlow, ERole, IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2,
    IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, DEVICE_STATE,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

use super::leftover_processes::started_here;

const NAME: &str = "Rich Browser";

/// A page began to play. The first one starts the signing.
pub(crate) fn sound_began() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // Without it the mixer shows the file's name, and nothing else is lost.
        let _ = std::thread::Builder::new()
            .name("audio-sessions".into())
            .spawn(|| drop(run()));
    });
}

fn run() -> windows::core::Result<()> {
    let (wake, woken) = channel();
    let icon = std::env::current_exe()
        .map(|path| HSTRING::from(path.as_path()))
        .unwrap_or_default();
    // SAFETY: this thread keeps its apartment for as long as the process runs,
    // and every interface below stays on it.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IMMNotificationClient = Listener(wake.clone()).into();
        devices.RegisterEndpointNotificationCallback(&client)?;
        let listener: IAudioSessionNotification = Listener(wake).into();
        let mut watched = watch(&devices, &listener);
        loop {
            for manager in &watched {
                sign(manager, &icon);
            }
            let Ok(mut devices_changed) = woken.recv() else {
                return Ok(());
            };
            // One change arrives as several notices.
            while let Ok(more) = woken.try_recv() {
                devices_changed |= more;
            }
            if devices_changed {
                for manager in watched.drain(..) {
                    let _ = manager.UnregisterSessionNotification(&listener);
                }
                watched = watch(&devices, &listener);
            }
        }
    }
}

/// Listens on every device that plays: a page may choose one for itself.
unsafe fn watch(
    devices: &IMMDeviceEnumerator,
    listener: &IAudioSessionNotification,
) -> Vec<IAudioSessionManager2> {
    let Ok(found) = (unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }) else {
        return Vec::new();
    };
    let count = unsafe { found.GetCount() }.unwrap_or(0);
    (0..count)
        .filter_map(|index| unsafe {
            let manager: IAudioSessionManager2 =
                found.Item(index).ok()?.Activate(CLSCTX_ALL, None).ok()?;
            manager.RegisterSessionNotification(listener).ok()?;
            Some(manager)
        })
        .collect()
}

/// Reading the sessions is also what makes Windows tell of later ones.
unsafe fn sign(manager: &IAudioSessionManager2, icon: &HSTRING) {
    let Ok(sessions) = (unsafe { manager.GetSessionEnumerator() }) else {
        return;
    };
    for index in 0..unsafe { sessions.GetCount() }.unwrap_or(0) {
        let session = unsafe { sessions.GetSession(index) }
            .and_then(|session| session.cast::<IAudioSessionControl2>());
        let Ok(session) = session else { continue };
        if !unsafe { session.GetProcessId() }.is_ok_and(started_here) || unsafe { signed(&session) }
        {
            continue;
        }
        unsafe {
            let _ = session.SetDisplayName(&HSTRING::from(NAME), std::ptr::null());
            let _ = session.SetIconPath(icon, std::ptr::null());
        }
    }
}

unsafe fn signed(session: &IAudioSessionControl2) -> bool {
    let Ok(name) = (unsafe { session.GetDisplayName() }) else {
        return false;
    };
    let same = unsafe { name.to_string() }.is_ok_and(|name| name == NAME);
    unsafe { CoTaskMemFree(Some(name.0.cast())) };
    same
}

/// Wakes the thread and does nothing else, as these calls must return at once.
/// The message says whether the devices themselves changed.
#[windows_core::implement(IMMNotificationClient, IAudioSessionNotification)]
struct Listener(Sender<bool>);

impl Listener_Impl {
    fn wake(&self, devices: bool) -> windows::core::Result<()> {
        let _ = self.0.send(devices);
        Ok(())
    }
}

impl IAudioSessionNotification_Impl for Listener_Impl {
    fn OnSessionCreated(
        &self,
        _: windows::core::Ref<'_, IAudioSessionControl>,
    ) -> windows::core::Result<()> {
        self.wake(false)
    }
}

impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.wake(true)
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.wake(true)
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.wake(true)
    }
    fn OnDefaultDeviceChanged(
        &self,
        _: EDataFlow,
        _: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.wake(true)
    }
    // Volume is among these; none of them bears on a name.
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The name and icon of each sound session this process's pages own.
#[cfg(test)]
pub(crate) fn own_sessions() -> Vec<(u32, String, String)> {
    let mut all = Vec::new();
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let found = devices
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .unwrap();
        for device in 0..found.GetCount().unwrap() {
            let manager: IAudioSessionManager2 = found
                .Item(device)
                .unwrap()
                .Activate(CLSCTX_ALL, None)
                .unwrap();
            let sessions = manager.GetSessionEnumerator().unwrap();
            for index in 0..sessions.GetCount().unwrap() {
                let session: IAudioSessionControl2 =
                    sessions.GetSession(index).unwrap().cast().unwrap();
                let id = session.GetProcessId().unwrap_or(0);
                if started_here(id) {
                    let name = session.GetDisplayName().unwrap();
                    let icon = session.GetIconPath().unwrap();
                    all.push((id, name.to_string().unwrap(), icon.to_string().unwrap()));
                    CoTaskMemFree(Some(name.0.cast()));
                    CoTaskMemFree(Some(icon.0.cast()));
                }
            }
        }
    }
    all
}
