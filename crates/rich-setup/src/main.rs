//! The window Rich Browser is installed, updated and removed with.
//!
//! One program in two roles. With an NSIS installer attached to its end it is
//! the file people download; without one it stands beside the installed
//! browser and Windows opens it to remove the browser. Either way the NSIS
//! programs do the work silently, and this window only checks, asks and shows.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod own_data;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod payload;
#[cfg(windows)]
mod plan;
#[cfg(windows)]
mod product;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod text;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod window;
#[cfg(all(test, windows))]
#[path = "../../../desktop/src/platform/windows_log.rs"]
mod windows_log;
#[cfg(windows)]
mod work;

#[cfg(windows)]
fn main() {
    use windows::Win32::System::LibraryLoader::{
        SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    // SAFETY: called before anything loads a library by name.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }

    #[cfg(debug_assertions)]
    {
        let arguments = std::env::args_os().collect::<Vec<_>>();
        if arguments.get(1).is_some_and(|first| first == "--pictures") {
            let into = arguments.get(2).expect("a folder for the pictures");
            let dpi = arguments
                .get(3)
                .and_then(|dpi| dpi.to_str())
                .and_then(|dpi| dpi.parse().ok());
            window::pictures(into.as_ref(), dpi).expect("pictures");
            return;
        }
    }

    let carried = payload::own_file().and_then(|mut file| payload::Payload::find(&mut file));
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--update") {
        let Some(pid) = update::begin(&args) else {
            std::process::exit(2)
        };
        if !matches!(carried, Ok(Some(_))) || window::run(window::Task::Update(pid)).is_err() {
            std::process::exit(1);
        }
        return;
    }
    let task = match carried {
        Ok(Some(_)) => window::Task::Install,
        Ok(None) => match work::folder_to_remove() {
            Some((folder, true)) => window::Task::Remove(folder),
            Some((folder, false)) => {
                if work::relocate(&folder).is_ok() {
                    return;
                }
                window::Task::Damaged
            }
            None => window::Task::Damaged,
        },
        Err(_) => window::Task::Damaged,
    };
    let shown = window::run(task);
    work::clean_up_after_exit();
    if shown.is_err() {
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This installer is for Windows.");
    std::process::exit(1);
}
