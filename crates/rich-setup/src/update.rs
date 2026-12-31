//! Automatic upgrades never accept a path, URL or arbitrary program from the caller.
use crate::{
    plan::{is_newer, same_path, Problem},
    product::{PROGRAM, UNINSTALLER, VERSION},
    system::{self, Installed, PrivateFolder},
    work::{open_browser, when_free, BUSY_WAIT},
};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::{
    Foundation::{CloseHandle, GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0},
    Storage::FileSystem::{
        MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING,
        MOVEFILE_WRITE_THROUGH,
    },
    System::Console::{
        GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    },
    System::Threading::{
        CreateEventW, GetExitCodeProcess, OpenEventW, OpenProcess, SetEvent, WaitForSingleObject,
        EVENT_MODIFY_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    },
};

fn arguments(args: &[OsString]) -> Option<u32> {
    let [flag, raw] = args else { return None };
    let text = raw.to_str()?;
    let pid = text.parse::<u32>().ok()?;
    (flag == "--update" && pid != 0 && text == pid.to_string()).then_some(pid)
}

/// The first thing an automatic update does. Rich 1.7.0 and 1.7.1 hand their
/// log pipe to this program and do not end cleanly while it is held, so it goes
/// before the browser is told to close and before anything else is started.
pub fn begin(args: &[OsString]) -> Option<u32> {
    release_inherited_streams();
    arguments(args)
}

fn release_inherited_streams() {
    let streams = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    let mut inherited: Vec<HANDLE> = Vec::new();
    // SAFETY: only handles this program was started with are closed, each once,
    // and nothing here has used a standard stream yet.
    unsafe {
        for stream in streams {
            let handle = GetStdHandle(stream).unwrap_or_default();
            let _ = SetStdHandle(stream, HANDLE::default());
            let mut flags = 0;
            if !handle.is_invalid()
                && !inherited.contains(&handle)
                && GetHandleInformation(handle, &mut flags).is_ok()
                && flags & HANDLE_FLAG_INHERIT.0 != 0
            {
                inherited.push(handle);
            }
        }
        for handle in inherited {
            let _ = CloseHandle(handle);
        }
    }
}

fn clean_exit(pid: u32, program: &Path, timeout: u32) -> bool {
    // SAFETY: bind the PID before checking its image and keep the same handle until exit.
    unsafe {
        let Ok(process) = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        ) else {
            return false;
        };
        let ready = HSTRING::from(format!(r"Local\RichBrowser-Update-{pid}"));
        let mut code = 1;
        let done = system::image_path(pid).is_some_and(|p| same_path(&p, program))
            && OpenEventW(EVENT_MODIFY_STATE, false, &ready).is_ok_and(|event| {
                let notified = SetEvent(event).is_ok();
                let _ = CloseHandle(event);
                notified
            })
            && WaitForSingleObject(process, timeout) == WAIT_OBJECT_0
            && GetExitCodeProcess(process, &mut code).is_ok()
            && code == 0;
        let _ = CloseHandle(process);
        done
    }
}

pub fn wait(pid: u32, waiting: &dyn Fn()) -> Result<Installed, Problem> {
    let old = system::installed().ok_or(Problem::Damaged)?;
    if !is_newer(VERSION, &old.version) {
        return Err(Problem::NewerInstalled {
            version: old.version,
        });
    }
    if !system::webview2_installed() {
        return Err(Problem::NoWebView);
    }
    let clean = clean_exit(pid, &old.folder.join(PROGRAM), 60_000);
    if system::browser_open(&old.folder) {
        return Err(Problem::BrowserOpen { removing: false });
    }
    if !clean {
        let _ = when_free(BUSY_WAIT, waiting, || open_browser(&old.folder));
        return Err(Problem::UncleanExit);
    }
    if system::installed().as_ref() != Some(&old) {
        return Err(Problem::Damaged);
    }
    Ok(old)
}

// Mirror the two bundle resource maps and the removal window. A user's other files,
// shortcuts, browser storage and databases never enter the transaction.
const FILES: &[&str] = &[
    UNINSTALLER,
    "RichBrowser-Remove.exe",
    "WebView2Loader.dll",
    "icons/light.ico",
    "licenses/Zephium-MPL-2.0.txt",
    "licenses/blocker/CC-BY-SA-3.0.txt",
    "licenses/blocker/GPL-3.0.txt",
    "licenses/blocker/CC-BY-3.0.txt",
    "licenses/blocker/NOTICE.txt",
    "licenses/translation/NOTICE.txt",
    "licenses/translation/THIRD-PARTY.txt",
    "licenses/translation/MPL-2.0.txt",
    "licenses/translation/models.json",
    PROGRAM,
];

fn plain(path: &Path, dir: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
                && if dir { meta.is_dir() } else { meta.is_file() } =>
        {
            Ok(true)
        }
        Ok(_) => Err(io::Error::other("unexpected update target")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
fn checked(folder: &Path, name: &str) -> io::Result<PathBuf> {
    let path = folder.join(name);
    let mut parent = folder.to_owned();
    for component in Path::new(name).parent().unwrap_or(Path::new("")).iter() {
        parent.push(component);
        plain(&parent, true)?;
    }
    plain(&path, false)?;
    Ok(path)
}

/// Whether every place an update writes to is still an ordinary file or free,
/// reached through no link.
pub fn ordinary(folder: &Path) -> io::Result<()> {
    plain(folder, true)?;
    FILES
        .iter()
        .try_for_each(|name| checked(folder, name).map(drop))
}

pub struct Backup {
    private: PrivateFolder,
    names: Vec<&'static str>,
}

impl Backup {
    pub fn save(folder: &Path, waiting: &dyn Fn()) -> io::Result<Self> {
        let parent = folder
            .parent()
            .ok_or_else(|| io::Error::other("no parent"))?;
        if !plain(folder, true)? || !plain(&folder.join(PROGRAM), false)? {
            return Err(io::Error::other("no installation"));
        }
        let private = PrivateFolder::inside(parent)?;
        let mut names = Vec::new();
        for &name in FILES {
            let from = checked(folder, name)?;
            if !from.try_exists()? {
                continue;
            }
            let to = private.path().join(name);
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir)?
            }
            when_free(BUSY_WAIT, waiting, || fs::copy(&from, &to))?;
            names.push(name);
        }
        Ok(Self { private, names })
    }

    fn restore(&self, folder: &Path, limit: Duration, waiting: &dyn Fn()) -> io::Result<()> {
        if !plain(folder, true)? {
            fs::create_dir(folder)?
        }
        for name in &self.names {
            let from = self.private.path().join(name);
            when_free(limit, waiting, || {
                let target = checked(folder, name)?;
                if let Some(dir) = target.parent() {
                    fs::create_dir_all(dir)?
                }
                // SAFETY: both paths are known files on the same volume. Replacing the
                // entry, rather than truncating, never writes through a hard link.
                unsafe {
                    MoveFileExW(
                        &HSTRING::from(from.as_path()),
                        &HSTRING::from(target.as_path()),
                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                    )
                }
                .map_err(system::failed)
            })?;
        }
        Ok(())
    }

    pub fn rollback(self, folder: &Path, waiting: &dyn Fn()) -> io::Result<()> {
        if let Err(e) = self.restore(folder, BUSY_WAIT, waiting) {
            self.private.hand_over();
            return Err(e);
        }
        Ok(())
    }

    pub fn reopen(self, folder: &Path, waiting: &dyn Fn()) -> io::Result<()> {
        let parent = std::process::id().to_string();
        let started = started(waiting, Duration::from_secs(60), || {
            Command::new(folder.join(PROGRAM))
                .current_dir(folder)
                .env("RICH_UPDATE_PARENT", &parent)
                .spawn()
        });
        if !started {
            self.private.hand_over();
            return Err(io::Error::other("browser startup not confirmed"));
        }
        Ok(())
    }
}

/// Starts the browser once, however often Windows refuses before that, and
/// waits for it to say that it is up.
fn started(
    waiting: &dyn Fn(),
    limit: Duration,
    launch: impl FnMut() -> io::Result<std::process::Child>,
) -> bool {
    let name = HSTRING::from(format!(r"Local\RichBrowser-Started-{}", std::process::id()));
    // SAFETY: this worker owns the event through the wait. Keep the backup
    // whenever a completed browser startup cannot be confirmed.
    let ready = unsafe { CreateEventW(None, true, false, &name) };
    let child = when_free(BUSY_WAIT, waiting, launch);
    ready.is_ok_and(|event| unsafe {
        let signalled =
            child.is_ok() && WaitForSingleObject(event, limit.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(event);
        signalled
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_decimal_pid_is_accepted() {
        let parse = |args: &[&str]| arguments(&args.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(parse(&["--update", "42"]), Some(42));
        for args in [
            &["--update", "0"][..],
            &["--update", "1", "/D=D:\\"],
            &["--update", "+2"],
            &["--update", "http://example.test"],
            &["--update", "42 /S"],
            &["--update"],
            &["--install", "1"],
        ] {
            assert_eq!(parse(args), None);
        }
    }
    #[test]
    fn every_installed_resource_is_kept_for_a_rollback() {
        let mut installed = Vec::new();
        for config in [
            include_str!("../../../desktop/tauri.conf.json"),
            include_str!("../../../desktop/tauri.windows.conf.json"),
        ] {
            let config: serde_json::Value = serde_json::from_str(config).unwrap();
            for target in config["bundle"]["resources"].as_object().unwrap().values() {
                installed.push(target.as_str().unwrap().to_owned());
            }
        }
        let own = [
            UNINSTALLER,
            "RichBrowser-Remove.exe",
            "WebView2Loader.dll",
            PROGRAM,
        ];
        let mut kept: Vec<_> = FILES
            .iter()
            .copied()
            .filter(|name| !own.contains(name))
            .collect();
        installed.sort();
        kept.sort();
        assert_eq!(kept, installed.iter().collect::<Vec<_>>());
    }
    #[test]
    fn timeout_does_not_close_or_replace_a_running_browser() {
        let pid = std::process::id();
        let name = HSTRING::from(format!(r"Local\RichBrowser-Update-{pid}"));
        // SAFETY: the test owns this event and uses only its own process.
        unsafe {
            let event = CreateEventW(None, true, false, &name).unwrap();
            assert!(!clean_exit(pid, &system::image_path(pid).unwrap(), 1));
            let _ = CloseHandle(event);
        }
    }
    /// Rich 1.7.0 and 1.7.1 started from a shortcut: their only stderr is the
    /// log pipe, and the setup they start inherits it. They end with 1 when
    /// anything still holds that pipe a second after they detach from it.
    #[test]
    fn a_browser_that_shares_its_log_pipe_still_ends_cleanly() {
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;
        use std::time::{Duration, Instant};
        use windows::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE};
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;

        const ROLE: &str = "RICH_SETUP_TEST_ROLE";
        const FOLDER: &str = "RICH_SETUP_TEST_FOLDER";
        let again = |role: &str, folder: &Path| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args(["--exact", "--nocapture"])
                .arg("update::tests::a_browser_that_shares_its_log_pipe_still_ends_cleanly")
                .env(ROLE, role)
                .env(FOLDER, folder)
                .creation_flags(CREATE_NO_WINDOW.0);
            command
        };
        let folder = || PathBuf::from(std::env::var_os(FOLDER).unwrap());
        match std::env::var(ROLE).ok().as_deref() {
            Some("browser") => {
                let pid = std::process::id();
                let name = HSTRING::from(format!(r"Local\RichBrowser-Update-{pid}"));
                // SAFETY: this process alone owns the event and its streams.
                let event = unsafe {
                    SetStdHandle(STD_ERROR_HANDLE, Default::default()).unwrap();
                    CreateEventW(None, true, false, &name).unwrap()
                };
                crate::windows_log::redirect_stderr(&folder());
                let _setup = again(&format!("setup {pid}"), &folder()).spawn().unwrap();
                // SAFETY: the event is alive.
                assert_eq!(unsafe { WaitForSingleObject(event, 15_000) }, WAIT_OBJECT_0);
                let flushed =
                    crate::windows_log::flush_stderr_until(Instant::now() + Duration::from_secs(1));
                std::process::exit(if flushed { 0 } else { 1 });
            }
            Some(role) => {
                let pid =
                    begin(&["--update", role.strip_prefix("setup ").unwrap()].map(Into::into))
                        .unwrap();
                let own = std::env::current_exe().unwrap();
                let clean = clean_exit(pid, &own, 60_000);
                fs::write(folder().join("clean"), clean.to_string()).unwrap();
            }
            None => {
                let root = PrivateFolder::create().unwrap();
                let status = again("browser", root.path())
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .unwrap();
                let said = root.path().join("clean");
                let started = Instant::now();
                while !fs::read_to_string(&said).is_ok_and(|text| !text.is_empty())
                    && started.elapsed() < Duration::from_secs(10)
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                assert_eq!(status.code(), Some(0));
                assert_eq!(fs::read_to_string(said).unwrap(), "true");
            }
        }
    }
    /// Another program has the file open, sharing nothing but reading.
    fn held(file: &Path, share: u32, time: Duration) -> std::thread::JoinHandle<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let open = fs::OpenOptions::new()
            .read(true)
            .share_mode(share)
            .open(file)
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(time);
            drop(open);
        })
    }
    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_browser_held_for_a_moment_starts_exactly_once() {
        use std::cell::Cell;
        let root = PrivateFolder::create().unwrap();
        let program = root.path().join(PROGRAM);
        fs::copy(
            system::system_folder().unwrap().join("hostname.exe"),
            &program,
        )
        .unwrap();
        let (tries, runs, told) = (Cell::new(0), Cell::new(0), Cell::new(0));
        let waiting = || told.set(told.get() + 1);
        let launch = || {
            tries.set(tries.get() + 1);
            let child = Command::new(&program)
                .stdout(std::process::Stdio::null())
                .spawn()?;
            runs.set(runs.get() + 1);
            Ok(child)
        };
        let holder = held(&program, 0, SECOND);
        let browser = std::thread::spawn(|| {
            let name = HSTRING::from(format!(r"Local\RichBrowser-Started-{}", std::process::id()));
            std::thread::sleep(3 * SECOND);
            // SAFETY: the event belongs to the call under test and is only set.
            unsafe {
                let event = OpenEventW(EVENT_MODIFY_STATE, false, &name).unwrap();
                SetEvent(event).unwrap();
                let _ = CloseHandle(event);
            }
        });
        assert!(started(&waiting, 10 * SECOND, launch));
        assert!(tries.get() > 1);
        assert_eq!((runs.get(), told.get()), (1, 1));
        holder.join().unwrap();
        browser.join().unwrap();

        // One that starts but never says so is not started again.
        runs.set(0);
        assert!(!started(&waiting, SECOND, launch));
        assert_eq!(runs.get(), 1);

        // One that is not there is not waited for.
        fs::remove_file(&program).unwrap();
        tries.set(0);
        assert!(!started(&waiting, 10 * SECOND, launch));
        assert_eq!((tries.get(), told.get()), (1, 1));
    }
    #[test]
    fn a_rollback_waits_for_a_held_file_and_keeps_the_copy_when_it_stays_held() {
        let root = PrivateFolder::create().unwrap();
        let folder = root.path().join("Rich");
        fs::create_dir_all(folder.join("icons")).unwrap();
        let program = folder.join(PROGRAM);
        let icon = folder.join("icons/light.ico");
        let old = || {
            fs::write(&program, b"version N").unwrap();
            fs::write(&icon, b"old icon").unwrap();
        };
        old();
        let backup = Backup::save(&folder, &|| ()).unwrap();
        fs::write(&program, b"unfinished N+1").unwrap();
        fs::write(&icon, b"new icon").unwrap();
        let holder = held(&program, 1, SECOND);
        backup.rollback(&folder, &|| ()).unwrap();
        holder.join().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"version N");
        assert_eq!(fs::read(&icon).unwrap(), b"old icon");

        let backup = Backup::save(&folder, &|| ()).unwrap();
        fs::write(&program, b"unfinished N+1").unwrap();
        let holder = held(&program, 1, 2 * SECOND);
        let refused = backup.restore(&folder, SECOND, &|| ()).unwrap_err();
        assert_eq!(refused.raw_os_error(), Some(5));
        let copy = backup.private.path().join(PROGRAM);
        assert_eq!(fs::read(copy).unwrap(), b"version N");
        assert_eq!(fs::read(&program).unwrap(), b"unfinished N+1");
        holder.join().unwrap();
    }
    #[test]
    fn the_old_program_is_waited_for_and_left_as_it_is() {
        let root = PrivateFolder::create().unwrap();
        let program = root.path().join(PROGRAM);
        fs::write(&program, b"version N").unwrap();
        let written = || fs::metadata(&program).unwrap().modified().unwrap();
        let before = written();
        let holder = held(&program, 7, SECOND);
        when_free(BUSY_WAIT, &|| (), || system::unused(&program)).unwrap();
        holder.join().unwrap();

        let holder = held(&program, 7, 2 * SECOND);
        let refused = when_free(SECOND, &|| (), || system::unused(&program)).unwrap_err();
        assert_eq!(refused.raw_os_error(), Some(32));
        holder.join().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"version N");
        assert_eq!(written(), before);
    }
    #[test]
    fn interrupted_install_restores_program_and_resources_but_not_user_data() {
        let root = PrivateFolder::create().unwrap();
        let folder = root.path().join("Проверка с пробелами");
        fs::create_dir_all(folder.join("icons")).unwrap();
        let program = folder.join(PROGRAM);
        let icon = folder.join("icons/light.ico");
        let user = folder.join("personal.sqlite");
        fs::write(&program, b"version N").unwrap();
        fs::write(&icon, b"old icon").unwrap();
        fs::write(&user, b"initial").unwrap();
        let backup = Backup::save(&folder, &|| ()).unwrap();
        fs::write(&program, b"unfinished N+1").unwrap();
        fs::remove_file(&icon).unwrap();
        fs::write(&user, b"latest").unwrap();
        backup.rollback(&folder, &|| ()).unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"version N");
        assert_eq!(fs::read(&icon).unwrap(), b"old icon");
        assert_eq!(fs::read(&user).unwrap(), b"latest");
    }
}
