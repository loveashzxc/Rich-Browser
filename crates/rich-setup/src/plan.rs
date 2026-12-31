//! Decisions that need no window and no system: what to install, where, and
//! with which words the NSIS programs are started.

use std::cmp::Ordering;
use std::path::{Component, Path, Prefix};

/// Why an install or a removal did not happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    BrowserOpen {
        removing: bool,
    },
    /// The browser closed for its update, but not in good order.
    UncleanExit,
    /// Windows did not let go of the old program, so nothing was changed.
    ProgramHeld,
    NewerInstalled {
        version: String,
    },
    NoSpace {
        drive: String,
        megabytes: u64,
    },
    NoWebView,
    Folder(FolderRefusal),
    NoAccess,
    Damaged,
    Stopped {
        code: Option<i32>,
        removing: bool,
    },
    /// The browser is gone, but not all of the data that was to go with it.
    DataLeft(Vec<Left>),
}

/// The parts of a person's data that are removed one by one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    Profile,
    Work,
    Passwords,
    Keys,
    Registry,
}

/// What the main button of a problem does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    Retry,
    ChooseFolder,
    Close,
}

impl Problem {
    pub fn remedy(&self) -> Remedy {
        match self {
            Self::NewerInstalled { .. }
            | Self::UncleanExit
            | Self::ProgramHeld
            | Self::Damaged
            | Self::DataLeft(_) => Remedy::Close,
            Self::Folder(_) | Self::NoAccess => Remedy::ChooseFolder,
            _ => Remedy::Retry,
        }
    }

    #[cfg(test)]
    pub fn examples() -> Vec<Self> {
        use FolderRefusal::*;
        let mut all = vec![
            Self::BrowserOpen { removing: false },
            Self::BrowserOpen { removing: true },
            Self::UncleanExit,
            Self::ProgramHeld,
            Self::NewerInstalled {
                version: "2.0.0".into(),
            },
            Self::NoSpace {
                drive: "D:".into(),
                megabytes: 120,
            },
            Self::NoWebView,
            Self::NoAccess,
            Self::Damaged,
            Self::Stopped {
                code: Some(2),
                removing: false,
            },
            Self::Stopped {
                code: None,
                removing: true,
            },
        ];
        all.push(Self::DataLeft(vec![
            Left::Profile,
            Left::Work,
            Left::Passwords,
            Left::Keys,
            Left::Registry,
        ]));
        all.extend([NotLocal, DriveRoot, System, Occupied, TooLong].map(Self::Folder));
        all
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderRefusal {
    NotLocal,
    DriveRoot,
    System,
    Occupied,
    TooLong,
}

/// NSIS writes deeper than this folder and knows only classic paths.
const LONGEST_FOLDER: usize = 180;

fn numbers(version: &str) -> Option<[u64; 3]> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// Whether the installed version must not be replaced by the offered one. A
/// version that cannot be read is replaced, as the NSIS installer does.
pub fn is_newer(installed: &str, offered: &str) -> bool {
    match (numbers(installed), numbers(offered)) {
        (Some(installed), Some(offered)) => installed.cmp(&offered) == Ordering::Greater,
        _ => false,
    }
}

fn plain(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches('\\').to_owned()
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    plain(a) == plain(b)
}

fn inside(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (plain(path), plain(folder));
    path == folder || path.starts_with(&format!("{folder}\\"))
}

/// Checks a folder by its name alone. `system` holds the Windows folders.
pub fn check_folder_name(folder: &Path, system: &[&Path]) -> Result<(), FolderRefusal> {
    let mut components = folder.components();
    let local = matches!(
        components.next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    ) && matches!(components.next(), Some(Component::RootDir));
    if !local {
        return Err(FolderRefusal::NotLocal);
    }
    let names = components.collect::<Vec<_>>();
    if names.is_empty() {
        return Err(FolderRefusal::DriveRoot);
    }
    // `..`, streams and characters Windows does not take in a name.
    if names.iter().any(|name| match name {
        Component::Normal(name) => name
            .to_string_lossy()
            .chars()
            .any(|c| c.is_control() || "\"<>|?*:".contains(c)),
        _ => true,
    }) {
        return Err(FolderRefusal::NotLocal);
    }
    if folder.as_os_str().len() > LONGEST_FOLDER {
        return Err(FolderRefusal::TooLong);
    }
    if system.iter().any(|system| inside(folder, system)) {
        return Err(FolderRefusal::System);
    }
    Ok(())
}

/// Whether a folder can take the browser: it is missing, empty, or the one the
/// browser already lives in.
pub fn check_folder_content(folder: &Path, installed: Option<&Path>) -> Result<(), FolderRefusal> {
    if installed.is_some_and(|installed| same_path(installed, folder)) {
        return Ok(());
    }
    match std::fs::read_dir(folder) {
        Ok(mut entries) => match entries.next() {
            None => Ok(()),
            Some(_) => Err(FolderRefusal::Occupied),
        },
        Err(_) if folder.exists() => Err(FolderRefusal::Occupied),
        Err(_) => Ok(()),
    }
}

/// A picked folder usually holds other programs, so the browser gets its own
/// inside it.
pub fn own_folder(picked: &Path, product: &str) -> std::path::PathBuf {
    let already = picked
        .file_name()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(product));
    if already {
        picked.to_owned()
    } else {
        picked.join(product)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub folder: std::path::PathBuf,
    pub desktop: bool,
    /// Over an installed version, whose shortcuts stay as the person left them.
    pub update: bool,
    pub webview_missing: bool,
}

/// The NSIS installer's arguments. `/D` takes the rest of the line unquoted.
pub fn install_arguments(install: &Install) -> String {
    let shortcuts = match (install.update, install.webview_missing, install.desktop) {
        // `/UPDATE` would also skip the missing WebView2.
        (true, true, _) => " /NS",
        (true, false, _) => " /UPDATE",
        (false, _, true) => "",
        // `/NS` alone leaves out the Start menu too.
        (false, _, false) => " /NS /STARTMENU",
    };
    format!("/S{shortcuts} /D={}", install.folder.display())
}

/// The NSIS uninstaller's arguments. `_?=` names the folder, is last and
/// unquoted, and makes the uninstaller wait instead of moving itself to TEMP.
pub fn remove_arguments(folder: &Path, data: bool) -> String {
    let data = if data { " /DELETEDATA" } else { "" };
    format!("/S{data} _?={}", folder.display())
}

/// The part of the work done, in thousandths, from bytes that are really on the
/// disk. NSIS unpacks everything into its temporary folder and then writes the
/// program file, so the whole is both. An update starts with the old program
/// file in place, which counts for nothing until it changes.
#[derive(Default)]
pub struct Progress {
    before: Option<u64>,
    started: bool,
}

impl Progress {
    pub fn new(before: Option<u64>) -> Self {
        Self {
            before,
            started: false,
        }
    }

    pub fn observe(&mut self, unpacked: u64, size: Option<u64>, whole: u64) -> Option<u16> {
        self.started |= size != self.before;
        let written = if self.started { size.unwrap_or(0) } else { 0 };
        if whole == 0 || unpacked + written == 0 {
            return None;
        }
        let done = unpacked.min(whole) + written.min(whole);
        Some((done * 500 / whole) as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: &str = r"C:\Windows";

    fn name(folder: &str) -> Result<(), FolderRefusal> {
        check_folder_name(Path::new(folder), &[Path::new(WINDOWS)])
    }

    #[test]
    fn a_newer_version_is_never_replaced() {
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("1.10.0", "1.9.9"));
        for installed in ["1.0.0", "0.9.9", "", "beta", "1.0"] {
            assert!(!is_newer(installed, "1.0.0"), "{installed}");
        }
    }

    #[test]
    fn unsafe_folders_are_refused_by_name() {
        assert_eq!(name(r"D:\"), Err(FolderRefusal::DriveRoot));
        assert_eq!(name(r"c:\windows"), Err(FolderRefusal::System));
        assert_eq!(
            name(r"C:\WINDOWS\System32\Rich"),
            Err(FolderRefusal::System)
        );
        assert_eq!(name(r"\\server\share\Rich"), Err(FolderRefusal::NotLocal));
        assert_eq!(name(r"Rich"), Err(FolderRefusal::NotLocal));
        assert_eq!(name(r"D:Rich"), Err(FolderRefusal::NotLocal));
        assert_eq!(name(r"D:\a\..\b"), Err(FolderRefusal::NotLocal));
        assert_eq!(name("D:\\a\" /X"), Err(FolderRefusal::NotLocal));
        assert_eq!(
            name(&format!(r"D:\{}", "a".repeat(200))),
            Err(FolderRefusal::TooLong)
        );
        assert_eq!(name(r"C:\Windows Apps\Rich Browser"), Ok(()));
        assert_eq!(name(r"D:\Программы\Rich Browser"), Ok(()));
    }

    #[test]
    fn a_folder_with_someone_elses_files_is_refused() {
        let root = std::env::temp_dir().join(format!("rich-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(check_folder_content(&root, None), Ok(()));
        assert_eq!(check_folder_content(&root.join("new"), None), Ok(()));
        std::fs::write(root.join("file"), b"theirs").unwrap();
        assert_eq!(
            check_folder_content(&root, None),
            Err(FolderRefusal::Occupied)
        );
        assert_eq!(
            check_folder_content(&root.join("file"), None),
            Err(FolderRefusal::Occupied)
        );
        assert_eq!(check_folder_content(&root, Some(&root)), Ok(()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_browser_gets_a_folder_of_its_own() {
        let own = |picked: &str| own_folder(Path::new(picked), "Rich Browser");
        assert_eq!(own(r"D:\"), Path::new(r"D:\Rich Browser"));
        assert_eq!(own(r"D:\Programs"), Path::new(r"D:\Programs\Rich Browser"));
        assert_eq!(own(r"D:\rich browser"), Path::new(r"D:\rich browser"));
    }

    #[test]
    fn the_folder_is_the_last_argument() {
        let mut install = Install {
            folder: r"D:\Programs\Rich Browser".into(),
            desktop: true,
            update: false,
            webview_missing: false,
        };
        assert_eq!(
            install_arguments(&install),
            r"/S /D=D:\Programs\Rich Browser"
        );
        install.desktop = false;
        assert_eq!(
            install_arguments(&install),
            r"/S /NS /STARTMENU /D=D:\Programs\Rich Browser"
        );
        install.update = true;
        assert_eq!(
            install_arguments(&install),
            r"/S /UPDATE /D=D:\Programs\Rich Browser"
        );
        install.webview_missing = true;
        assert!(install_arguments(&install).starts_with("/S /NS /D="));
        assert_eq!(
            remove_arguments(Path::new(r"D:\A B"), false),
            r"/S _?=D:\A B"
        );
        assert_eq!(
            remove_arguments(Path::new(r"D:\A B"), true),
            r"/S /DELETEDATA _?=D:\A B"
        );
    }

    #[test]
    fn progress_is_only_what_was_written() {
        let mut fresh = Progress::new(None);
        assert_eq!(fresh.observe(0, None, 100), None);
        assert_eq!(fresh.observe(50, None, 100), Some(250));
        assert_eq!(fresh.observe(120, Some(20), 100), Some(600));
        assert_eq!(fresh.observe(120, Some(100), 100), Some(1000));
        let mut update = Progress::new(Some(90));
        assert_eq!(update.observe(0, Some(90), 100), None, "the old file");
        assert_eq!(update.observe(100, Some(90), 100), Some(500));
        assert_eq!(update.observe(100, Some(0), 100), Some(500));
        assert_eq!(update.observe(100, Some(90), 100), Some(950));
    }
}
