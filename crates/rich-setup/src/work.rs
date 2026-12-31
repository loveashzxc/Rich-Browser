//! The worker: it checks, unpacks and starts the NSIS program, and tells the
//! window what really happened. It never closes the browser itself.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::own_data::OwnData;
use crate::payload::{own_file, CopyError, Payload};
use crate::plan::{
    check_folder_content, install_arguments, is_newer, remove_arguments, same_path, Install,
    Problem, Progress,
};
use crate::product::{PROGRAM, UNINSTALLER, VERSION};
use crate::system::{self, PrivateFolder};

const SPARE_SPACE: u64 = 32 * 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_millis(50);
pub const REMOVE: &str = "--remove";

pub enum Event {
    /// The NSIS program starts now; from here nothing can be cancelled.
    Committed,
    /// Thousandths of the unpacking and copying that are on the disk.
    Copied(u16),
    /// Something else still has a file open, and it is tried again.
    Waiting,
    Finished(Result<(), Problem>),
    Cancelled,
}

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release);
    }
}

enum Stop {
    Cancelled,
    Problem(Problem),
}

impl From<Problem> for Stop {
    fn from(problem: Problem) -> Self {
        Self::Problem(problem)
    }
}

fn stopped(error: &io::Error, removing: bool) -> Problem {
    const DISK_FULL: i32 = 112;
    if error.raw_os_error() == Some(DISK_FULL) {
        return no_space(&std::env::temp_dir(), SPARE_SPACE);
    }
    Problem::Stopped {
        code: error.raw_os_error(),
        removing,
    }
}

fn no_space(folder: &Path, missing: u64) -> Problem {
    Problem::NoSpace {
        drive: folder
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .chars()
            .take(2)
            .collect(),
        megabytes: missing.div_ceil(1024 * 1024).max(1),
    }
}

/// The first version that can wait hidden next to the clock.
const HIDES_SINCE: &str = "1.3.0";

/// Asks a browser waiting hidden next to the clock to close, saving as "Quit
/// Completely" does. One with an open window ignores this and is reported.
fn close_hidden(folder: &Path, version: &str) {
    // An older browser would only come forward.
    if is_newer(HIDES_SINCE, version) || !system::browser_open(folder) {
        return;
    }
    if Command::new(folder.join(PROGRAM))
        .arg("--quit")
        .current_dir(folder)
        .spawn()
        .is_err()
    {
        return;
    }
    let asked = std::time::Instant::now();
    while asked.elapsed() < std::time::Duration::from_secs(20) && system::browser_open(folder) {
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Everything that can refuse an install before a byte is written.
fn check_install(install: &Install, payload: &Payload, automatic: bool) -> Result<(), Problem> {
    let installed = system::installed();
    if let Some(installed) = &installed {
        if is_newer(&installed.version, VERSION) {
            return Err(Problem::NewerInstalled {
                version: installed.version.clone(),
            });
        }
        if !automatic {
            close_hidden(&installed.folder, &installed.version);
        }
        if system::browser_open(&installed.folder) {
            return Err(Problem::BrowserOpen { removing: false });
        }
    }
    let folder = &install.folder;
    if let Some(refusal) = system::folder_refusal(folder) {
        return Err(Problem::Folder(refusal));
    }
    check_folder_content(folder, installed.as_ref().map(|one| one.folder.as_path()))
        .map_err(Problem::Folder)?;
    if !system::writable(folder) {
        return Err(Problem::NoAccess);
    }
    let temp = std::env::temp_dir();
    for (place, needed) in [
        (folder.as_path(), payload.installed),
        // The carried installer, and what NSIS unpacks from it.
        (temp.as_path(), payload.length + payload.installed),
    ] {
        let needed = needed + SPARE_SPACE;
        if let Some(free) = system::free_space(place).filter(|free| *free < needed) {
            return Err(no_space(place, needed - free));
        }
    }
    Ok(())
}

pub fn install(install: &Install, cancel: &Cancel, tell: impl Fn(Event)) {
    finish(run_install(install, cancel, &tell, false), &tell);
}

pub fn update(pid: u32, tell: impl Fn(Event)) {
    let waiting = || tell(Event::Waiting);
    let result = (|| {
        let old = crate::update::wait(pid, &waiting)?;
        let install = Install {
            folder: old.folder.clone(),
            desktop: false,
            update: true,
            webview_missing: false,
        };
        let open_old = || when_free(BUSY_WAIT, &waiting, || open_browser(&install.folder));
        let saved = match crate::update::Backup::save(&install.folder, &waiting) {
            Ok(saved) => saved,
            Err(error) => {
                let _ = open_old();
                return Err(stopped(&error, false).into());
            }
        };
        let notified = std::cell::Cell::new(false);
        let forward = |event| {
            if matches!(event, Event::Committed) {
                notified.set(true);
            }
            tell(event);
        };
        let result = run_install(&install, &Cancel::default(), &forward, true);
        if let Err(error) = result {
            if !system::browser_open(&install.folder) {
                if notified.get() {
                    saved
                        .rollback(&install.folder, &waiting)
                        .map_err(|e| stopped(&e, false))?;
                    let restored = system::restore_version(&old);
                    let _ = open_old();
                    restored.map_err(|e| stopped(&e, false))?;
                    return Err(error);
                }
                let _ = open_old();
            }
            return Err(error);
        }
        saved
            .reopen(&install.folder, &waiting)
            .map_err(|e| Stop::Problem(stopped(&e, false)))
    })();
    finish(result, &tell);
}

pub fn remove(folder: &Path, data: bool, tell: impl Fn(Event)) {
    finish(run_remove(folder, data, &tell), &tell);
}

fn finish(result: Result<(), Stop>, tell: &impl Fn(Event)) {
    tell(match result {
        Ok(()) => Event::Finished(Ok(())),
        Err(Stop::Cancelled) => Event::Cancelled,
        Err(Stop::Problem(problem)) => Event::Finished(Err(problem)),
    });
}

fn run_install(
    install: &Install,
    cancel: &Cancel,
    tell: &impl Fn(Event),
    automatic: bool,
) -> Result<(), Stop> {
    let failed = |error: io::Error| stopped(&error, false);
    let waiting = || tell(Event::Waiting);
    let mut own = own_file().map_err(failed)?;
    let payload = Payload::find(&mut own)
        .ok()
        .flatten()
        .ok_or(Problem::Damaged)?;
    check_install(install, &payload, automatic)?;

    const NAME: &str = "RichBrowser-NSIS.exe";
    let private = PrivateFolder::create().map_err(failed)?;
    let mut target = private.new_file(NAME).map_err(failed)?;
    payload
        .copy(&mut own, &mut target, &cancel.0)
        .map_err(|error| match error {
            CopyError::Cancelled => Stop::Cancelled,
            CopyError::Io(error) => failed(error).into(),
        })?;
    // A file open for writing cannot be run, so it is checked through the
    // handle that keeps it unchanged until NSIS has ended.
    drop(target);
    let mut held = when_free(BUSY_WAIT, &waiting, || private.hold(NAME)).map_err(failed)?;
    if !payload.verify(&mut held).map_err(failed)? {
        return Err(Problem::Damaged.into());
    }
    if cancel.0.load(Ordering::Acquire) {
        return Err(Stop::Cancelled);
    }

    let program = install.folder.join(PROGRAM);
    let size = || std::fs::metadata(&program).ok().map(|file| file.len());
    let mut progress = Progress::new(size());
    if automatic
        && (!system::installed().is_some_and(|old| {
            same_path(&old.folder, &install.folder) && is_newer(VERSION, &old.version)
        }) || system::browser_open(&install.folder))
    {
        return Err(Problem::BrowserOpen { removing: false }.into());
    }
    // NSIS waits without end for a program that is in use, so nothing starts
    // until it is free.
    if automatic {
        when_free(BUSY_WAIT, &waiting, || system::unused(&program)).map_err(|error| {
            if held_elsewhere(&error) {
                Problem::ProgramHeld
            } else {
                failed(error)
            }
        })?;
    }
    tell(Event::Committed);
    let code = run(
        &private.path().join(NAME),
        &install_arguments(install),
        private.path(),
        &waiting,
        || {
            let unpacked = system::folder_size(private.path()).saturating_sub(payload.length);
            if let Some(copied) = progress.observe(unpacked, size(), payload.program) {
                tell(Event::Copied(copied));
            }
        },
    )
    .map_err(failed)?;
    let recorded = system::installed().is_some_and(|installed| {
        installed.version == VERSION && same_path(&installed.folder, &install.folder)
    });
    if code == Some(0) && recorded && program.is_file() {
        return Ok(());
    }
    Err(if !system::webview2_installed() {
        Problem::NoWebView
    } else if system::browser_open(&install.folder) {
        Problem::BrowserOpen { removing: false }
    } else {
        Problem::Stopped {
            code,
            removing: false,
        }
    }
    .into())
}

fn run(
    program: &Path,
    arguments: &str,
    folder: &Path,
    waiting: &dyn Fn(),
    mut meanwhile: impl FnMut(),
) -> io::Result<Option<i32>> {
    let mut child = when_free(BUSY_WAIT, waiting, || {
        Command::new(program)
            .raw_arg(arguments)
            .current_dir(folder)
            // What NSIS unpacks for itself stays private as well, and can be
            // measured.
            .env("TEMP", folder)
            .env("TMP", folder)
            .spawn()
    })?;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.code());
        }
        meanwhile();
        std::thread::sleep(LOOK_EVERY);
    }
}

fn run_remove(folder: &Path, data: bool, tell: &impl Fn(Event)) -> Result<(), Stop> {
    let failed = |error: io::Error| stopped(&error, true);
    if !is_installed_in(folder) {
        return Err(Problem::Stopped {
            code: None,
            removing: true,
        }
        .into());
    }
    if let Some(installed) = system::installed() {
        close_hidden(folder, &installed.version);
    }
    if system::browser_open(folder) {
        return Err(Problem::BrowserOpen { removing: true }.into());
    }
    // Run from a copy, so the uninstaller can delete its own file as well.
    let own_data = data.then(OwnData::find);
    let private = PrivateFolder::create().map_err(failed)?;
    let copy = private.path().join(UNINSTALLER);
    std::fs::copy(folder.join(UNINSTALLER), &copy).map_err(failed)?;
    tell(Event::Committed);
    let removed = || !is_installed_in(folder) && !folder.join(PROGRAM).exists();
    let arguments = remove_arguments(folder, data);
    // Windows can hold a freshly written program for a moment, and the
    // uninstaller then stops without saying why.
    let code = patiently(REMOVE_WAIT, REMOVE_PAUSE, || {
        let code = run(
            &copy,
            &arguments,
            private.path(),
            &|| tell(Event::Waiting),
            || {},
        )?;
        let done = (code == Some(0) && removed()) || system::browser_open(folder);
        Ok((done, code))
    })
    .map_err(failed)?;
    if code == Some(0) && removed() {
        let left = own_data.map(OwnData::remove).unwrap_or_default();
        return if left.is_empty() {
            Ok(())
        } else {
            Err(Problem::DataLeft(left).into())
        };
    }
    Err(if system::browser_open(folder) {
        Problem::BrowserOpen { removing: true }
    } else {
        Problem::Stopped {
            code,
            removing: true,
        }
    }
    .into())
}

const REMOVE_WAIT: std::time::Duration = std::time::Duration::from_secs(12);
const REMOVE_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// Repeats `attempt` until it is done or `limit` has passed, and returns what
/// the last one said.
fn patiently<T>(
    limit: std::time::Duration,
    pause: std::time::Duration,
    mut attempt: impl FnMut() -> io::Result<(bool, T)>,
) -> io::Result<T> {
    let started = std::time::Instant::now();
    loop {
        let (done, said) = attempt()?;
        if done || started.elapsed() + pause >= limit {
            return Ok(said);
        }
        std::thread::sleep(pause);
    }
}

pub const BUSY_WAIT: Duration = Duration::from_secs(20);
const BUSY_PAUSE: Duration = Duration::from_millis(200);

/// Access denied, a sharing violation or a lock: what Windows answers while
/// something else, such as a virus scanner, has a fresh file open.
fn held_elsewhere(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// Repeats `attempt` while its file is held elsewhere. Any other error comes
/// back at once, and the first refusal is told to `waiting`.
pub fn when_free<T>(
    limit: Duration,
    waiting: &dyn Fn(),
    mut attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let mut told = false;
    patiently(limit, BUSY_PAUSE, || {
        let said = attempt();
        let held = said.as_ref().is_err_and(held_elsewhere);
        if held && !std::mem::replace(&mut told, true) {
            waiting();
        }
        Ok((!held, said))
    })?
}

/// Only the folder Windows has on record is ever removed.
pub fn is_installed_in(folder: &Path) -> bool {
    system::installed().is_some_and(|installed| same_path(&installed.folder, folder))
        && folder.join(UNINSTALLER).is_file()
}

/// Starts this program again from a private folder, so that nothing in the
/// browser's folder is in use while it is removed.
pub fn relocate(folder: &Path) -> io::Result<()> {
    let private = PrivateFolder::create()?;
    let copy = private.path().join("RichBrowser-Remove.exe");
    std::fs::copy(std::env::current_exe()?, &copy)?;
    let child = Command::new(&copy)
        .arg(REMOVE)
        .arg(folder)
        .current_dir(private.path())
        .spawn()?;
    // SAFETY: lets the new window come to the front instead of this one.
    unsafe {
        let _ = AllowSetForegroundWindow(child.id());
    }
    private.hand_over();
    Ok(())
}

/// Deletes the private folder this program ran from, once it has ended. A
/// running program cannot delete its own file.
pub fn clean_up_after_exit() {
    let (Some(own), Some(system)) = (system::own_private_folder(), system::system_folder()) else {
        return;
    };
    let own = own.display();
    let _ = Command::new(system.join("cmd.exe"))
        .raw_arg(format!(
            "/d /s /c \"for /l %i in (1,1,20) do @(rd /s /q \"{own}\" 2>nul & \
             if not exist \"{own}\" (exit) else (ping -n 2 127.0.0.1 >nul))\""
        ))
        .current_dir(&system)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn();
}

pub fn open_browser(folder: &Path) -> io::Result<std::process::Child> {
    Command::new(folder.join(PROGRAM))
        .current_dir(folder)
        .spawn()
}

/// The folder a removal is about: named by the first run, or this program's.
pub fn folder_to_remove() -> Option<(PathBuf, bool)> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == REMOVE) {
        return Some((arguments.next()?.into(), true));
    }
    let own = std::env::current_exe().ok()?.parent()?.to_owned();
    is_installed_in(&own).then_some((own, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_removal_is_tried_again_until_it_works_or_the_time_is_up() {
        let pause = Duration::from_millis(1);
        let mut tries = 0;
        let third = patiently(Duration::from_secs(5), pause, || {
            tries += 1;
            Ok((tries == 3, tries))
        });
        assert_eq!(third.unwrap(), 3);

        let mut tries = 0;
        let last = patiently(Duration::from_millis(20), pause, || {
            tries += 1;
            Ok((false, tries))
        })
        .unwrap();
        assert!(last > 1 && last == tries);

        let refused = patiently::<()>(Duration::from_secs(5), pause, || {
            Err(io::Error::other("cannot start"))
        });
        assert!(refused.is_err());
    }
}
