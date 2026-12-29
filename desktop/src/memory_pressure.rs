//! OS-driven residency input. No process sampling; only a critically low
//! state on Windows is read again periodically, to notice it easing.
#[cfg(target_os = "windows")]
use tauri::Manager;

pub(crate) fn install(app: &tauri::AppHandle) {
    #[cfg(target_os = "windows")]
    if let Some(shell) = app.try_state::<zephium_app::Handle>() {
        if let Some(monitor) = native::Monitor::new(shell.inner().clone(), app.clone()) {
            app.manage(monitor);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app;
}

/// Windows signals two documented states: available memory is low, or it
/// is high (three times the low threshold). Between the two, memory is
/// tight: macOS's warning.
#[cfg(any(test, target_os = "windows"))]
fn windows_tier(low: bool, high: bool) -> zephium_core::ports::engine::MemoryPressure {
    use zephium_core::ports::engine::MemoryPressure;
    if low {
        MemoryPressure::Critical
    } else if high {
        MemoryPressure::Normal
    } else {
        MemoryPressure::Warning
    }
}

/// The notifications that can end `tier`, as (low, high, recheck). Only an
/// unsignaled notification can be waited for, so a signaled one is never in
/// the set. Leaving the low state cannot be waited for at all: while
/// critical, the state is read again after a pause.
#[cfg(any(test, target_os = "windows"))]
fn windows_watch(tier: zephium_core::ports::engine::MemoryPressure) -> (bool, bool, bool) {
    use zephium_core::ports::engine::MemoryPressure;
    match tier {
        MemoryPressure::Normal => (true, false, false),
        MemoryPressure::Warning => (true, true, false),
        MemoryPressure::Critical => (false, true, true),
    }
}

/// Whole-percent share, 100 for an unknown total (no pressure assumed).
#[cfg(any(test, target_os = "windows"))]
fn percent_of(part: u64, total: u64) -> u8 {
    if total == 0 {
        return 100;
    }
    ((part as u128 * 100) / total as u128).min(100) as u8
}

/// Total CPU utilization from `GetSystemTimes` deltas. Kernel time
/// includes idle time, so busy = kernel + user - idle.
#[cfg(any(test, target_os = "windows"))]
fn cpu_percent(idle_delta: u64, kernel_delta: u64, user_delta: u64) -> u8 {
    let total = kernel_delta.saturating_add(user_delta);
    if total == 0 {
        return 0;
    }
    let busy = total.saturating_sub(idle_delta);
    (busy as u128 * 100 / total as u128).min(100) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::ports::engine::MemoryPressure;

    #[test]
    fn windows_tiers_follow_the_two_memory_notifications() {
        assert_eq!(windows_tier(true, false), MemoryPressure::Critical);
        assert_eq!(windows_tier(false, false), MemoryPressure::Warning);
        assert_eq!(windows_tier(false, true), MemoryPressure::Normal);
    }

    #[test]
    fn system_sample_math_bounds_percents() {
        assert_eq!(percent_of(50, 200), 25);
        assert_eq!(percent_of(0, 200), 0);
        assert_eq!(percent_of(200, 200), 100);
        assert_eq!(percent_of(300, 200), 100);
        assert_eq!(percent_of(1, 0), 100);
        assert_eq!(cpu_percent(25, 100, 0), 75);
        assert_eq!(cpu_percent(100, 100, 0), 0);
        assert_eq!(cpu_percent(0, 40, 60), 100);
        assert_eq!(cpu_percent(0, 0, 0), 0);
        assert_eq!(cpu_percent(150, 100, 0), 0);
    }

    #[test]
    fn each_windows_tier_waits_only_for_what_can_end_it() {
        for (low, high) in [(true, false), (false, false), (false, true)] {
            let (watch_low, watch_high, _) = windows_watch(windows_tier(low, high));
            assert!(
                !(watch_low && low),
                "a signaled notification never returns a wait"
            );
            assert!(!(watch_high && high));
            assert!(watch_low || watch_high);
        }
        assert_eq!(windows_watch(MemoryPressure::Critical), (false, true, true));
        assert!(!windows_watch(MemoryPressure::Normal).2);
        assert!(!windows_watch(MemoryPressure::Warning).2);
    }
}

#[cfg(target_os = "windows")]
mod native {
    use std::sync::{Arc, Mutex};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::System::Memory::{
        CreateMemoryResourceNotification, HighMemoryResourceNotification,
        LowMemoryResourceNotification, QueryMemoryResourceNotification,
    };
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::{
        CreateEventW, GetSystemTimes, SetEvent, WaitForMultipleObjects,
    };
    use zephium_app::{Command, Handle};
    use zephium_core::ports::engine::MemoryPressure;

    /// How often a critical state is read again to notice it easing.
    const CRITICAL_RECHECK_MS: u32 = 10_000;
    /// Periodic available-memory/CPU sample cadence for Auto mode. The
    /// wait also wakes on tier transitions, so samples ride those too.
    const SAMPLE_MS: u32 = 30_000;

    fn system_sample(previous: &mut Option<(u64, u64, u64)>) -> Option<(u8, u8)> {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            dwMemoryLoad: 0,
            ullTotalPhys: 0,
            ullAvailPhys: 0,
            ullTotalPageFile: 0,
            ullAvailPageFile: 0,
            ullTotalVirtual: 0,
            ullAvailVirtual: 0,
            ullAvailExtendedVirtual: 0,
        };
        // SAFETY: status outlives the call and its length is set above.
        unsafe { GlobalMemoryStatusEx(std::ptr::addr_of_mut!(status)) }.ok()?;
        let available = super::percent_of(status.ullAvailPhys, status.ullTotalPhys);
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: all three out-params are owned across the call.
        unsafe {
            GetSystemTimes(
                Some(std::ptr::addr_of_mut!(idle)),
                Some(std::ptr::addr_of_mut!(kernel)),
                Some(std::ptr::addr_of_mut!(user)),
            )
        }
        .ok()?;
        fn ticks(time: &FILETIME) -> u64 {
            ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
        }
        let now = (ticks(&idle), ticks(&kernel), ticks(&user));
        let cpu = match previous {
            Some(prev) => super::cpu_percent(
                now.0.saturating_sub(prev.0),
                now.1.saturating_sub(prev.1),
                now.2.saturating_sub(prev.2),
            ),
            None => 0,
        };
        *previous = Some(now);
        Some((available, cpu))
    }

    fn signaled(event: &Event) -> Option<bool> {
        let mut state = windows::core::BOOL::default();
        // SAFETY: a live memory resource notification handle.
        unsafe { QueryMemoryResourceNotification(event.handle(), &mut state) }.ok()?;
        Some(state.as_bool())
    }

    struct Event(HANDLE);
    impl Event {
        fn handle(&self) -> HANDLE {
            self.0
        }
    }
    // SAFETY: these are owned kernel waitable handles. They are closed only
    // after the last Arc/user has gone; no GUI-thread affinity is involved.
    unsafe impl Send for Event {}
    // SAFETY: concurrent waiting/signaling is explicitly supported by Win32.
    unsafe impl Sync for Event {}
    impl Drop for Event {
        fn drop(&mut self) {
            // SAFETY: this wrapper owns exactly one successful handle creation.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    pub(super) struct Monitor {
        stop: Arc<Event>,
        worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    }

    impl Monitor {
        pub(super) fn new(shell: Handle, app: tauri::AppHandle) -> Option<Self> {
            // SAFETY: unnamed, noninherited handles; all successful creations
            // immediately acquire one RAII owner, including failure paths.
            let (stop, low, high) = unsafe {
                (
                    Arc::new(Event(CreateEventW(None, true, false, PCWSTR::null()).ok()?)),
                    Event(CreateMemoryResourceNotification(LowMemoryResourceNotification).ok()?),
                    Event(CreateMemoryResourceNotification(HighMemoryResourceNotification).ok()?),
                )
            };
            let stopped = stop.clone();
            let worker = std::thread::Builder::new()
                .name("memory-pressure".into())
                .spawn(move || {
                    let read = || Some(super::windows_tier(signaled(&low)?, signaled(&high)?));
                    let Some(mut tier) = read() else {
                        return;
                    };
                    // Launching under pressure is not a normal machine.
                    if tier != MemoryPressure::Normal {
                        let _ = shell.dispatch(Command::SetMemoryPressure(tier));
                    }
                    let mut previous_sample: Option<(u64, u64, u64)> = None;
                    loop {
                        // Waiting on a signaled notification would return at
                        // once, so each tier waits only for what can end it.
                        let (watch_low, watch_high, recheck) = super::windows_watch(tier);
                        let mut handles = vec![stopped.handle()];
                        if watch_low {
                            handles.push(low.handle());
                        }
                        if watch_high {
                            handles.push(high.handle());
                        }
                        let timeout = if recheck {
                            CRITICAL_RECHECK_MS
                        } else {
                            SAMPLE_MS
                        };
                        // SAFETY: every handle remains owned across this wait;
                        // shutdown signals index zero before joining this thread.
                        let result = unsafe { WaitForMultipleObjects(&handles, false, timeout) };
                        let notified = (WAIT_OBJECT_0.0 + 1
                            ..WAIT_OBJECT_0.0 + handles.len() as u32)
                            .contains(&result.0);
                        if !notified && result != WAIT_TIMEOUT {
                            break;
                        }
                        let Some(next) = read() else {
                            break;
                        };
                        if next == MemoryPressure::Critical {
                            crate::translation::pressure(&app);
                        }
                        if next != tier {
                            tier = next;
                            let _ = shell.dispatch(Command::SetMemoryPressure(tier));
                        }
                        if let Some((available_percent, cpu_percent)) =
                            system_sample(&mut previous_sample)
                        {
                            let _ = shell.dispatch(Command::SystemLoadSample {
                                available_percent,
                                cpu_percent,
                            });
                        }
                    }
                })
                .ok()?;
            Some(Self {
                stop,
                worker: Mutex::new(Some(worker)),
            })
        }
    }

    impl Drop for Monitor {
        fn drop(&mut self) {
            // SAFETY: the stop handle outlives both signaling and worker join.
            let _ = unsafe { SetEvent(self.stop.0) };
            if let Ok(worker) = self.worker.get_mut() {
                if let Some(worker) = worker.take() {
                    let _ = worker.join();
                }
            }
        }
    }
}
