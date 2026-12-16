//! The desktop and Start menu shortcuts wear the icon of the theme the window
//! shows. Only this user's shortcuts to this very program are changed, and only
//! while they still wear one of its two icons: a picture the person chose
//! stays. Pinned taskbar shortcuts are left alone.

use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;

use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READWRITE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHChangeNotify, SHGetKnownFolderPath,
    ShellLink, KF_FLAG_DEFAULT, SHCNE_UPDATEITEM, SHCNF_PATHW, SLGP_RAWPATH,
};

/// Installed beside the program; the dark icon is the program's own.
const LIGHT_ICON: &str = r"icons\light.ico";
/// More links than this in one folder are not a desktop anyone reads.
const MAX_LINKS: usize = 1024;
const PATH_CAPACITY: usize = 1024;

const UNKNOWN: u8 = 0;
const LIGHT: u8 = 1;
const DARK: u8 = 2;
static WANTED: AtomicU8 = AtomicU8::new(UNKNOWN);
static WORKER: Mutex<()> = Mutex::new(());

/// Follows the theme the main window shows. Returns at once.
pub(crate) fn follow(dark: bool) {
    let wanted = if dark { DARK } else { LIGHT };
    if WANTED.swap(wanted, Ordering::AcqRel) == wanted {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("shortcut-icons".into())
        .spawn(|| {
            // One at a time, each with the newest theme, so a quick switch
            // back cannot be overtaken by the one before it.
            let _turn = WORKER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let dark = WANTED.load(Ordering::Acquire) == DARK;
            let Ok(program) = std::env::current_exe() else {
                return;
            };
            with_com(|| {
                let links = own_folders()
                    .iter()
                    .flat_map(|folder| links_in(folder))
                    .collect::<Vec<_>>();
                update(&links, &Icons::of(&program), dark);
            });
        });
    if spawned.is_err() {
        eprintln!("shortcuts: the icon worker could not start");
    }
}

/// Both pictures of one installed program.
struct Icons {
    program: PathBuf,
    light: PathBuf,
}

impl Icons {
    fn of(program: &Path) -> Self {
        Self {
            program: program.to_owned(),
            light: program.with_file_name("").join(LIGHT_ICON),
        }
    }
}

/// Where a link's picture comes from. An empty path means its target's own.
#[derive(Debug, PartialEq, Eq)]
struct IconLocation {
    path: PathBuf,
    index: i32,
}

fn same_path(a: &Path, b: &Path) -> bool {
    let plain = |path: &Path| {
        let text = path.to_string_lossy().to_lowercase();
        text.strip_prefix(r"\\?\")
            .map(str::to_owned)
            .unwrap_or(text)
    };
    plain(a) == plain(b)
}

/// The picture a link should change to, or nothing when it already fits, is
/// another program's link, or wears a picture the person chose.
fn change(icons: &Icons, target: &Path, worn: &IconLocation, dark: bool) -> Option<IconLocation> {
    if !same_path(target, &icons.program) {
        return None;
    }
    let own = worn.path.as_os_str().is_empty() || same_path(&worn.path, &icons.program);
    let wears_dark = own && worn.index == 0;
    let wears_light = same_path(&worn.path, &icons.light) && worn.index == 0;
    let wanted = match dark {
        true if wears_light => &icons.program,
        false if wears_dark => &icons.light,
        _ => return None,
    };
    Some(IconLocation {
        path: wanted.clone(),
        index: 0,
    })
}

fn update(links: &[PathBuf], icons: &Icons, dark: bool) {
    // A copy run on its own has no second picture beside it.
    if !dark && !icons.light.is_file() {
        return;
    }
    for link in links {
        if let Err(error) = update_link(link, icons, dark) {
            eprintln!(
                "shortcuts: one icon was not changed: 0x{:08x}",
                error.code().0
            );
        }
    }
}

fn update_link(link: &Path, icons: &Icons, dark: bool) -> windows::core::Result<()> {
    let path = HSTRING::from(link);
    let shell = open(&path)?;
    let (target, worn) = read(&shell)?;
    let Some(wanted) = change(icons, &target, &worn, dark) else {
        return Ok(());
    };
    // SAFETY: the link is open on this COM thread and every string outlives
    // its call. Saving the loaded link keeps everything else it stores.
    unsafe {
        shell.SetIconLocation(&HSTRING::from(wanted.path.as_path()), wanted.index)?;
        shell.cast::<IPersistFile>()?.Save(&path, true)?;
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(path.as_ptr().cast()),
            None,
        );
    }
    Ok(())
}

fn open(path: &HSTRING) -> windows::core::Result<IShellLinkW> {
    // SAFETY: called on a COM thread; loading reads the link without
    // resolving it, so a missing target is neither searched for nor changed.
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.cast::<IPersistFile>()?.Load(path, STGM_READWRITE)?;
        Ok(shell)
    }
}

fn read(shell: &IShellLinkW) -> windows::core::Result<(PathBuf, IconLocation)> {
    let mut target = [0_u16; PATH_CAPACITY];
    let mut icon = [0_u16; PATH_CAPACITY];
    let mut index = 0;
    // SAFETY: both buffers are writable for the length their slices carry.
    unsafe {
        shell.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        shell.GetIconLocation(&mut icon, &mut index)?;
    }
    Ok((
        text(&target),
        IconLocation {
            path: text(&icon),
            index,
        },
    ))
}

fn text(buffer: &[u16]) -> PathBuf {
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    std::ffi::OsString::from_wide(&buffer[..end]).into()
}

fn with_com(work: impl FnOnce()) {
    // SAFETY: this thread initializes COM once and leaves it after the work.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
            work();
            CoUninitialize();
        }
    }
}

fn own_folders() -> Vec<PathBuf> {
    [FOLDERID_Desktop, FOLDERID_Programs]
        .iter()
        .filter_map(|id| {
            // SAFETY: the returned string is read and then freed exactly once.
            unsafe {
                let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
                let path = std::ffi::OsString::from_wide(PCWSTR(raw.0).as_wide());
                CoTaskMemFree(Some(raw.0.cast()));
                Some(path.into())
            }
        })
        .collect()
}

/// The links in a folder and, for a Start menu group, one level below it.
fn links_in(folder: &Path) -> Vec<PathBuf> {
    let mut links = Vec::new();
    let mut groups = Vec::new();
    collect(folder, &mut links, Some(&mut groups));
    for group in groups {
        collect(&group, &mut links, None);
    }
    links
}

fn collect(folder: &Path, links: &mut Vec<PathBuf>, mut groups: Option<&mut Vec<PathBuf>>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if links.len() >= MAX_LINKS {
            return;
        }
        // Entry types do not follow folder links, so a junction is skipped.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if let Some(groups) = groups.as_mut().filter(|groups| groups.len() < MAX_LINKS) {
                groups.push(path);
            }
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
            && path.as_os_str().encode_wide().count() < PATH_CAPACITY
        {
            links.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icons(root: &Path) -> Icons {
        let program = root.join("RichBrowser.exe");
        std::fs::write(&program, b"program").unwrap();
        std::fs::create_dir_all(root.join("icons")).unwrap();
        std::fs::write(root.join(LIGHT_ICON), b"icon").unwrap();
        Icons::of(&program)
    }

    fn make(link: &Path, target: &Path, icon: Option<(&Path, i32)>) {
        unsafe {
            let shell: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            shell.SetPath(&HSTRING::from(target)).unwrap();
            shell.SetDescription(&HSTRING::from("kept")).unwrap();
            if let Some((icon, index)) = icon {
                shell.SetIconLocation(&HSTRING::from(icon), index).unwrap();
            }
            shell
                .cast::<IPersistFile>()
                .unwrap()
                .Save(&HSTRING::from(link), true)
                .unwrap();
        }
    }

    fn worn(link: &Path) -> PathBuf {
        let (_, icon) = read(&open(&HSTRING::from(link)).unwrap()).unwrap();
        icon.path
    }

    #[test]
    fn only_this_programs_links_in_its_own_pictures_change() {
        let root = tempfile::tempdir().unwrap();
        let icons = icons(root.path());
        let folder = root.path().join("desktop");
        std::fs::create_dir_all(folder.join("group")).unwrap();
        let other = root.path().join("Other.exe");
        std::fs::write(&other, b"other").unwrap();
        let chosen = root.path().join("chosen.ico");

        with_com(|| {
            let own = folder.join("own.lnk");
            let grouped = folder.join("group").join("own.lnk");
            let foreign = folder.join("foreign.lnk");
            let custom = folder.join("custom.lnk");
            make(&own, &icons.program, None);
            make(&grouped, &icons.program, Some((&icons.program, 0)));
            make(&foreign, &other, None);
            make(&custom, &icons.program, Some((&chosen, 0)));
            std::fs::write(folder.join("notes.txt"), b"text").unwrap();
            let links = links_in(&folder);
            assert_eq!(links.len(), 4);
            let untouched = [&foreign, &custom].map(|link| std::fs::read(link).unwrap());

            update(&links, &icons, false);
            assert!(same_path(&worn(&own), &icons.light));
            assert!(same_path(&worn(&grouped), &icons.light));
            let (target, _) = read(&open(&HSTRING::from(own.as_path())).unwrap()).unwrap();
            assert!(same_path(&target, &icons.program));

            // The right picture is not written again.
            let before = std::fs::read(&own).unwrap();
            let written = std::fs::metadata(&own).unwrap().modified().unwrap();
            update(&links, &icons, false);
            assert_eq!(std::fs::read(&own).unwrap(), before);
            assert_eq!(
                std::fs::metadata(&own).unwrap().modified().unwrap(),
                written
            );

            update(&links, &icons, true);
            assert!(same_path(&worn(&own), &icons.program));
            assert_eq!(
                [&foreign, &custom].map(|link| std::fs::read(link).unwrap()),
                untouched
            );
            assert_eq!(links_in(&folder).len(), 4, "no link was created");
        });
    }

    #[test]
    fn a_copy_without_the_light_picture_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let icons = icons(root.path());
        std::fs::remove_file(&icons.light).unwrap();
        with_com(|| {
            let link = root.path().join("own.lnk");
            make(&link, &icons.program, None);
            let before = std::fs::read(&link).unwrap();
            update(std::slice::from_ref(&link), &icons, false);
            assert_eq!(std::fs::read(&link).unwrap(), before);
        });
    }

    #[test]
    fn another_picture_of_the_program_is_the_persons_choice() {
        let icons = Icons::of(Path::new(r"C:\Apps\Rich Browser\RichBrowser.exe"));
        let target = Path::new(r"c:\apps\rich browser\richbrowser.EXE");
        let worn = |path: &str, index| IconLocation {
            path: path.into(),
            index,
        };
        assert!(change(&icons, target, &worn("", 0), false).is_some());
        assert!(change(&icons, target, &worn("", 0), true).is_none());
        assert!(change(&icons, target, &worn(r"C:\Windows\shell32.dll", 4), false).is_none());
        let program = r"C:\Apps\Rich Browser\RichBrowser.exe";
        assert!(change(&icons, target, &worn(program, 1), false).is_none());
        assert!(change(&icons, Path::new(r"C:\Other.exe"), &worn("", 0), false).is_none());
    }
}
