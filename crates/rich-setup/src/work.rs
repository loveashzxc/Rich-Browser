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
        && !system::installed().is_some_and(|old| {
            same_path(&old.folder, &install.folder) && is_newer(VERSION, &old.version)
        })
    {
        return Err(Problem::BrowserOpen { removing: false }.into());
    }
    let mut committed = false;
    let mut shown = 0;
    let code = persistently(
        automatic,
        NSIS_WAIT,
        NSIS_PAUSE,
        &waiting,
        |limit| {
            if !automatic {
                return Ok(());
            }
            if system::browser_open(&install.folder) {
                return Err(Problem::BrowserOpen { removing: false });
            }
            crate::update::ordinary(&install.folder).map_err(failed)?;
            released(&program, limit, &waiting)
        },
        || {
            if !std::mem::replace(&mut committed, true) {
                tell(Event::Committed);
            }
            run(
                &private.path().join(NAME),
                &install_arguments(install),
                private.path(),
                &waiting,
                || {
                    let unpacked =
                        system::folder_size(private.path()).saturating_sub(payload.length);
                    // An attempt that starts over does not move the bar back.
                    if let Some(copied) = progress
                        .observe(unpacked, size(), payload.program)
                        .filter(|copied| *copied >= shown)
                    {
                        shown = copied;
                        tell(Event::Copied(copied));
                    }
                },
            )
            .map_err(failed)
        },
    )?;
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

const NSIS_TRIES: u32 = 5;
/// For the pauses and waits between the attempts, not for the attempts.
const NSIS_WAIT: Duration = Duration::from_secs(30);
const NSIS_PAUSE: Duration = Duration::from_secs(1);
/// What NSIS ends with when it stops itself, as over a file that is in use.
const NSIS_STOPPED: Option<i32> = Some(2);

/// Runs NSIS, in an update again while it stops itself: something can open
/// the program in the moment between `ready` and the write. NSIS goes over
/// what a stopped attempt left, so nothing is put back in between.
fn persistently(
    automatic: bool,
    mut left: Duration,
    pause: Duration,
    waiting: &dyn Fn(),
    mut ready: impl FnMut(Duration) -> Result<(), Problem>,
    mut attempt: impl FnMut() -> Result<Option<i32>, Problem>,
) -> Result<Option<i32>, Problem> {
    let mut tries = 0;
    loop {
        let asked = std::time::Instant::now();
        ready(left)?;
        left = left.saturating_sub(asked.elapsed());
        let code = attempt()?;
        tries += 1;
        if !automatic || code != NSIS_STOPPED || tries == NSIS_TRIES || left < pause {
            return Ok(code);
        }
        waiting();
        std::thread::sleep(pause);
        left -= pause;
    }
}

/// Waits until nothing else has the program open. One that a stopped attempt
/// left missing is in nobody's hands.
fn released(program: &Path, limit: Duration, waiting: &dyn Fn()) -> Result<(), Problem> {
    match when_free(limit.min(BUSY_WAIT), waiting, || system::unused(program)) {
        Err(error) if held_elsewhere(&error) => Err(Problem::ProgramHeld),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(stopped(&error, false)),
        _ => Ok(()),
    }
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

    const SHORT: Duration = Duration::from_millis(1);

    fn attempts(automatic: bool, codes: &[i32]) -> (Option<i32>, usize) {
        let mut ran = 0;
        let code = persistently(
            automatic,
            NSIS_WAIT,
            SHORT,
            &|| (),
            |_| Ok(()),
            || {
                ran += 1;
                Ok(codes.get(ran - 1).or(codes.last()).copied())
            },
        );
        (code.ok().flatten(), ran)
    }

    #[test]
    fn only_an_update_that_nsis_stopped_is_tried_again() {
        assert_eq!(attempts(true, &[2, 0]), (Some(0), 2));
        assert_eq!(attempts(true, &[2]), (Some(2), NSIS_TRIES as usize));
        for code in [0, 1, 3, -1] {
            assert_eq!(attempts(true, &[code, 0]), (Some(code), 1));
        }
        assert_eq!(attempts(false, &[2, 0]), (Some(2), 1));
    }

    #[test]
    fn the_waits_between_attempts_have_one_limit_and_a_refusal_ends_them() {
        let mut ran = 0;
        let mut allowed = Vec::new();
        let code = persistently(
            true,
            Duration::from_millis(100),
            Duration::from_millis(40),
            &|| (),
            |left| {
                allowed.push(left);
                Ok(())
            },
            || {
                ran += 1;
                Ok(Some(2))
            },
        );
        assert_eq!(code.ok().flatten(), Some(2));
        assert_eq!(ran, 3);
        assert!(allowed.is_sorted_by(|before, after| before > after));

        let mut looks = 0;
        let mut ran = 0;
        let refused = persistently(
            true,
            NSIS_WAIT,
            SHORT,
            &|| (),
            |_| {
                looks += 1;
                match looks {
                    1 => Ok(()),
                    _ => Err(Problem::BrowserOpen { removing: false }),
                }
            },
            || {
                ran += 1;
                Ok(Some(2))
            },
        );
        assert!(matches!(refused, Err(Problem::BrowserOpen { .. })));
        assert_eq!(ran, 1);
    }

    /// Writes as NSIS does: straight over the file, and with code 2 if that is
    /// refused.
    fn write_over(program: &Path, bytes: &[u8]) -> Option<i32> {
        Some(std::fs::write(program, bytes).map_or(2, |()| 0))
    }

    #[test]
    fn a_program_opened_just_before_the_write_is_written_by_a_later_attempt() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = PrivateFolder::create().unwrap();
        let program = root.path().join(PROGRAM);
        std::fs::write(&program, b"version N").unwrap();
        let (mut codes, mut holder) = (Vec::new(), None);
        let code = persistently(
            true,
            NSIS_WAIT,
            Duration::from_millis(100),
            &|| (),
            |limit| released(&program, limit, &|| ()),
            || {
                // It was free a moment ago; now a service reads it.
                holder.get_or_insert_with(|| {
                    let open = std::fs::OpenOptions::new()
                        .read(true)
                        .share_mode(1)
                        .open(&program)
                        .unwrap();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(1));
                        drop(open);
                    })
                });
                codes.push(write_over(&program, b"version N+1"));
                Ok(*codes.last().unwrap())
            },
        );
        assert_eq!(code.ok().flatten(), Some(0));
        assert_eq!(codes, [Some(2), Some(0)]);
        assert_eq!(std::fs::read(&program).unwrap(), b"version N+1");
        holder.unwrap().join().unwrap();

        std::fs::remove_file(&program).unwrap();
        assert!(released(&program, SHORT, &|| ()).is_ok());
    }

    #[test]
    fn failed_attempts_leave_the_copy_for_one_rollback() {
        let root = PrivateFolder::create().unwrap();
        let folder = root.path().join("Rich");
        let program = folder.join(PROGRAM);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&program, b"version N").unwrap();
        let saved = crate::update::Backup::save(&folder, &|| ()).unwrap();
        let mut ran = 0;
        let code = persistently(
            true,
            NSIS_WAIT,
            SHORT,
            &|| (),
            |limit| released(&program, limit, &|| ()),
            || {
                ran += 1;
                write_over(&program, format!("part {ran}").as_bytes());
                Ok(Some(2))
            },
        );
        assert_eq!((code.ok().flatten(), ran), (Some(2), NSIS_TRIES));
        assert_eq!(std::fs::read(&program).unwrap(), b"part 5");
        // It takes the copy with it, so there cannot be a second one.
        saved.rollback(&folder, &|| ()).unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"version N");
    }
}
