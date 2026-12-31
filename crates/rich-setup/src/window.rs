//! The window. Its buttons, switches, texts and progress are ordinary Windows
//! controls, so the keyboard and screen readers work as everywhere else; only
//! their painting is ours.

use std::cell::{Cell, OnceCell, RefCell};
#[cfg(debug_assertions)]
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateRectRgn, DeleteObject, EndPaint, GetMonitorInfoW, InvalidateRect,
    MonitorFromWindow, HDC, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CAccPropServices, IAccPropServices, LiveSetting_Property_GUID, NotifyWinEvent,
};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, BST_CHECKED, BST_HOT, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX, PBM_SETPOS, PBM_SETRANGE32, PROGRESS_CLASSW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::Shell::{
    DefSubclassProc, FileOpenDialog, IFileOpenDialog, IShellItem, RemoveWindowSubclass,
    SHCreateItemFromParsingName, SetWindowSubclass, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::paint::{Align, Area, Canvas, Letters, Painter, Theme, DARK, LIGHT};
use crate::plan::{check_folder_content, is_newer, own_folder, Install, Problem, Remedy};
use crate::product::{PRODUCT, PROGRAM, PUBLISHER, VERSION};
use crate::system;
use crate::text::Language;
use crate::work::{self, Cancel, Event};

const WIDTH: f32 = 600.0;
const HEIGHT: f32 = 400.0;
const RADIUS: f32 = 18.0;
/// Between the title bar and the foot, with the side margins of the look.
const BODY: Area = Area::new(49.0, 41.0, 502.0, 318.0);
/// Room around a button for its focus ring.
const RING: f32 = 3.0;

const CLASS: PCWSTR = w!("RichBrowserSetup");
const WM_SCREEN: u32 = WM_APP + 1;
const WM_WORK: u32 = WM_APP + 2;
const WAITING: usize = 1;
const LEAVING: usize = 2;

const TITLE: i32 = 10;
const STATUS: i32 = 11;
const FOLDER: i32 = 12;
const TRACK: i32 = 13;
const FOOT: i32 = 14;
const INSTALL: i32 = 20;
const OPTIONS: i32 = 21;
const BACK: i32 = 22;
const CHANGE: i32 = 23;
const CANCEL: i32 = 24;
const RETRY: i32 = 25;
const OPEN: i32 = 26;
const CLOSE: i32 = 27;
const REMOVE: i32 = 28;
const DESKTOP: i32 = 30;
const OPEN_AFTER: i32 = 31;
const DATA: i32 = 32;

pub enum Task {
    Install,
    Update(u32),
    Remove(PathBuf),
    /// Neither carries an installer nor stands beside an installed browser.
    Damaged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    Hello,
    Options,
    Working,
    Done,
    Failed(Problem),
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Title,
    Text,
    Folder,
    Primary,
    Ghost,
    SmallGhost,
    Link,
    Close,
    Switch,
    Track,
    FootLeft,
    FootRight,
}

impl Look {
    fn is_button(self) -> bool {
        matches!(
            self,
            Self::Primary
                | Self::Ghost
                | Self::SmallGhost
                | Self::Link
                | Self::Close
                | Self::Switch
        )
    }
}

struct Child {
    hwnd: HWND,
    id: i32,
    look: Look,
    area: Area,
    on_card: bool,
    text: String,
}

/// What the window itself draws between its controls.
enum Shape {
    Logo(Area),
    Mark(Area),
    Card(Area),
    Line(Area),
    FolderIcon(f32, f32),
}

struct Switch {
    id: i32,
    text: String,
    on: bool,
}

enum Row {
    Folder,
    Switch(Switch),
}

/// One thing under another, centred as a whole.
enum Piece {
    Logo(f32),
    Mark,
    Title(String, f32),
    Text(String),
    Button(i32, Look, String),
    Buttons(Vec<(i32, Look, String)>),
    Rows(Vec<Row>),
    Track,
}

impl Row {
    fn height(&self) -> f32 {
        let lines = match self {
            Self::Folder => 1,
            Self::Switch(switch) => switch.text.lines().count() - 1,
        };
        41.0 + 16.0 * lines as f32
    }
}

impl Piece {
    /// Space before, own height, space after.
    fn size(&self) -> (f32, f32, f32) {
        match self {
            Self::Logo(size) => (0.0, *size, 0.0),
            Self::Mark => (0.0, 32.0, 0.0),
            Self::Title(_, before) => (*before, 32.0, if *before > 0.0 { 4.0 } else { 0.0 }),
            Self::Text(text) => (0.0, 21.0 * text.lines().count() as f32, 22.0),
            Self::Button(_, Look::Link, _) => (10.0, 20.0, 0.0),
            Self::Button(..) | Self::Buttons(_) => (0.0, 42.0, 0.0),
            Self::Rows(rows) => {
                let rows = rows.iter().map(|row| row.height() + 1.0).sum::<f32>();
                (16.0, rows + 1.0, 18.0)
            }
            Self::Track => (0.0, 4.0, 0.0),
        }
    }
}

struct App {
    window: Cell<HWND>,
    language: Cell<Language>,
    dark: Cell<bool>,
    dpi: Cell<u32>,
    painter: RefCell<Painter>,
    speaker: Option<IAccPropServices>,
    screen: RefCell<Screen>,
    children: RefCell<Vec<Child>>,
    shapes: RefCell<Vec<Shape>>,
    /// The folder of the browser being removed, or nothing for an install.
    removing: Option<PathBuf>,
    update: Cell<bool>,
    automatic: Cell<Option<u32>>,
    folder: RefCell<PathBuf>,
    desktop: Cell<bool>,
    open_after: Cell<bool>,
    data: Cell<bool>,
    events: RefCell<Option<Receiver<Event>>>,
    cancel: RefCell<Option<Cancel>>,
    /// The NSIS program is at work and must not be interrupted.
    committed: Cell<bool>,
    progress: Cell<Option<u16>>,
    phase: Cell<f32>,
    opened: Cell<bool>,
}

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

fn app() -> Option<Rc<App>> {
    APP.with(|app| app.get().cloned())
}

fn low(value: usize) -> i32 {
    (value & 0xffff) as i32
}

pub fn run(task: Task) -> Result<()> {
    let removing = match &task {
        Task::Remove(folder) => Some(folder.clone()),
        _ => None,
    };
    let app = start(removing)?;
    let first = match task {
        Task::Damaged => Screen::Failed(Problem::Damaged),
        Task::Remove(_) => Screen::Ask,
        Task::Install => app.look_around(),
        Task::Update(pid) => {
            app.automatic.set(Some(pid));
            app.update.set(true);
            Screen::Working
        }
    };
    app.show(first);
    if app.automatic.get().is_some() {
        app.begin();
    }
    // SAFETY: an ordinary message loop on the thread that owns the window.
    unsafe {
        let window = app.window.get();
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(window);
        app.focus_main();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            if message.message == WM_KEYDOWN && app.key(message.wParam.0) {
                continue;
            }
            if !IsDialogMessageW(window, &message).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    Ok(())
}

fn start(removing: Option<PathBuf>) -> Result<Rc<App>> {
    // SAFETY: COM and the controls are set up once, on the window's thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_PROGRESS_CLASS,
        });
        let app = Rc::new(App {
            window: Cell::default(),
            language: Cell::new(system::language()),
            dark: Cell::new(system::dark_theme()),
            dpi: Cell::new(96),
            painter: RefCell::new(Painter::new()?),
            speaker: CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER).ok(),
            screen: RefCell::new(Screen::Hello),
            children: RefCell::default(),
            shapes: RefCell::default(),
            removing,
            update: Cell::new(false),
            automatic: Cell::new(None),
            folder: RefCell::default(),
            desktop: Cell::new(true),
            open_after: Cell::new(true),
            data: Cell::new(false),
            events: RefCell::default(),
            cancel: RefCell::default(),
            committed: Cell::new(false),
            progress: Cell::new(None),
            phase: Cell::new(0.0),
            opened: Cell::new(false),
        });
        let _ = APP.with(|slot| slot.set(app.clone()));

        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        // tauri-winres gives the program's icon the first identifier.
        let icon = |size| {
            LoadImageW(
                Some(module),
                PCWSTR(std::ptr::without_provenance(1)),
                IMAGE_ICON,
                GetSystemMetrics(size),
                GetSystemMetrics(size),
                LR_DEFAULTCOLOR,
            )
            .map(|icon| HICON(icon.0))
            .unwrap_or_default()
        };
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            hIcon: icon(SM_CXICON),
            hIconSm: icon(SM_CXSMICON),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let window = CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_CONTROLPARENT,
            CLASS,
            &HSTRING::from(app.language.get().window(app.removing.is_some())),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(module),
            None,
        )?;
        app.window.set(window);
        // As in Windows' own dialogs, the focus ring waits for the first Tab.
        let hide_focus = UIS_SET as usize | (UISF_HIDEFOCUS as usize) << 16;
        SendMessageW(window, WM_CHANGEUISTATE, Some(WPARAM(hide_focus)), None);
        // An empty blurred region makes the window's own transparency count,
        // which its round corners need.
        let region = CreateRectRgn(0, 0, -1, -1);
        let _ = DwmEnableBlurBehindWindow(
            window,
            &DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                fEnable: true.into(),
                hRgnBlur: region,
                fTransitionOnMaximized: false.into(),
            },
        );
        let _ = DeleteObject(region.into());
        app.dpi.set(GetDpiForWindow(window).max(96));
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY),
            &mut monitor,
        );
        let (w, h) = (app.pixels(WIDTH), app.pixels(HEIGHT));
        let work = monitor.rcWork;
        SetWindowPos(
            window,
            None,
            work.left + (work.right - work.left - w) / 2,
            work.top + (work.bottom - work.top - h) / 2,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        Ok(app)
    }
}

impl App {
    fn pixels(&self, units: f32) -> i32 {
        (units * self.dpi.get() as f32 / 96.0).round() as i32
    }

    fn theme(&self) -> &'static Theme {
        if self.dark.get() {
            &DARK
        } else {
            &LIGHT
        }
    }

    /// Finds what is installed and decides between an install and an update.
    fn look_around(&self) -> Screen {
        let installed = system::installed().filter(|one| one.folder.join(PROGRAM).is_file());
        self.update.set(installed.is_some());
        if let Some(installed) = installed {
            if is_newer(&installed.version, VERSION) {
                return Screen::Failed(Problem::NewerInstalled {
                    version: installed.version,
                });
            }
            *self.folder.borrow_mut() = installed.folder;
        } else if self.folder.borrow().as_os_str().is_empty() {
            *self.folder.borrow_mut() = system::usual_folder();
        }
        Screen::Hello
    }

    fn pieces(&self, screen: &Screen) -> Vec<Piece> {
        let say = self.language.get();
        let update = self.update.get();
        let begin = if update { say.update() } else { say.install() };
        match screen {
            Screen::Hello => {
                let ready = if update {
                    say.ready_to_update()
                } else {
                    say.ready()
                };
                let mut pieces = vec![
                    Piece::Logo(92.0),
                    Piece::Title(PRODUCT.into(), 18.0),
                    Piece::Text(ready.into()),
                    Piece::Button(INSTALL, Look::Primary, begin.into()),
                ];
                // An update keeps the folder and the shortcuts there are.
                if !update {
                    pieces.push(Piece::Button(OPTIONS, Look::Link, say.options().into()));
                }
                pieces
            }
            Screen::Options => {
                let switch = |id, text: &str, on| {
                    Row::Switch(Switch {
                        id,
                        text: text.into(),
                        on,
                    })
                };
                vec![
                    Piece::Title(say.options().into(), 0.0),
                    Piece::Rows(vec![
                        Row::Folder,
                        switch(DESKTOP, say.desktop(), self.desktop.get()),
                        switch(OPEN_AFTER, say.open_after(), self.open_after.get()),
                    ]),
                    Piece::Buttons(vec![
                        (BACK, Look::Ghost, say.back().into()),
                        (INSTALL, Look::Primary, begin.into()),
                    ]),
                ]
            }
            Screen::Working => {
                let removing = self.removing.is_some();
                let title = match (removing, update) {
                    (true, _) => say.removing(),
                    (_, true) => say.updating(),
                    _ => say.installing(),
                };
                let status = if removing {
                    say.finishing()
                } else {
                    say.copying()
                };
                let mut pieces = vec![
                    Piece::Logo(92.0),
                    Piece::Title(title.into(), 18.0),
                    Piece::Text(status.into()),
                    Piece::Track,
                ];
                if !removing && self.automatic.get().is_none() {
                    pieces.push(Piece::Button(CANCEL, Look::Link, say.cancel().into()));
                }
                pieces
            }
            Screen::Done => {
                let mut pieces = vec![
                    Piece::Logo(92.0),
                    Piece::Title(say.done().into(), 18.0),
                    Piece::Text(if self.removing.is_some() {
                        say.removed()
                    } else if update {
                        say.updated()
                    } else {
                        say.installed()
                    }),
                ];
                if self.removing.is_some() {
                    pieces.push(Piece::Button(CLOSE, Look::Primary, say.close().into()));
                } else {
                    if !self.opened.get() {
                        pieces.push(Piece::Button(OPEN, Look::Primary, say.open()));
                    }
                    pieces.push(Piece::Button(CLOSE, Look::Link, say.close().into()));
                }
                pieces
            }
            Screen::Failed(problem) => {
                let (title, detail) = say.problem(problem);
                let buttons = match problem.remedy() {
                    _ if self.automatic.get().is_some() => {
                        vec![(CLOSE, Look::Primary, say.close().into())]
                    }
                    Remedy::Close => vec![(CLOSE, Look::Primary, say.close().into())],
                    Remedy::Retry => vec![
                        (CANCEL, Look::Ghost, say.cancel().into()),
                        (RETRY, Look::Primary, say.retry().into()),
                    ],
                    Remedy::ChooseFolder => vec![
                        (CANCEL, Look::Ghost, say.cancel().into()),
                        (CHANGE, Look::Primary, say.choose_other().into()),
                    ],
                };
                vec![
                    Piece::Mark,
                    Piece::Title(title, 18.0),
                    Piece::Text(detail),
                    Piece::Buttons(buttons),
                ]
            }
            Screen::Ask => vec![
                Piece::Logo(64.0),
                Piece::Title(say.remove_question(), 12.0),
                Piece::Rows(vec![Row::Switch(Switch {
                    id: DATA,
                    text: format!("{}\n{}", say.remove_data(), say.remove_data_detail()),
                    on: self.data.get(),
                })]),
                Piece::Buttons(vec![
                    (CANCEL, Look::Ghost, say.cancel().into()),
                    (REMOVE, Look::Primary, say.remove().into()),
                ]),
            ],
        }
    }

    /// Puts a screen in the window: new shapes and new controls.
    fn show(&self, screen: Screen) {
        let pieces = self.pieces(&screen);
        *self.screen.borrow_mut() = screen;
        let old = std::mem::take(&mut *self.children.borrow_mut());
        // Focus must not jump through controls that are going away.
        // SAFETY: the window and its controls belong to this thread.
        unsafe {
            let _ = SetFocus(Some(self.window.get()));
            for child in old {
                let _ = DestroyWindow(child.hwnd);
            }
        }
        self.shapes.borrow_mut().clear();

        let height = pieces
            .iter()
            .map(|piece| {
                let (before, own, after) = piece.size();
                before + own + after
            })
            .sum::<f32>();
        let mut y = BODY.y + (BODY.h - height) / 2.0;
        for piece in pieces {
            let (before, own, after) = piece.size();
            y += before;
            self.place(piece, y, own);
            y += own + after;
        }
        let say = self.language.get();
        let foot = HEIGHT - 41.0;
        self.add(
            FOOT,
            Look::FootLeft,
            PUBLISHER,
            Area::new(21.0, foot, 270.0, 40.0),
            false,
        );
        self.add(
            FOOT,
            Look::FootRight,
            &say.version(),
            Area::new(309.0, foot, 270.0, 40.0),
            false,
        );
        // Closing would leave half an install, so it is not offered then.
        if !self.committed.get() {
            self.add(
                CLOSE,
                Look::Close,
                say.close(),
                Area::new(WIDTH - 41.0, 7.0, 32.0, 28.0).inset(-RING),
                false,
            );
        }
        // SAFETY: the window belongs to this thread.
        unsafe {
            let window = self.window.get();
            let _ = InvalidateRect(Some(window), None, false);
            if IsWindowVisible(window).as_bool() {
                self.focus_main();
            }
        }
        self.announce(TITLE);
    }

    /// Asks for a screen after the current message: a button must not be
    /// destroyed while it is still reporting its own click.
    fn go(&self, screen: Screen) {
        *self.screen.borrow_mut() = screen;
        // SAFETY: the window belongs to this thread.
        unsafe {
            let _ = PostMessageW(Some(self.window.get()), WM_SCREEN, WPARAM(0), LPARAM(0));
        }
    }

    fn place(&self, piece: Piece, y: f32, h: f32) {
        let middle = BODY.x + BODY.w / 2.0;
        let shape = |shape| self.shapes.borrow_mut().push(shape);
        match piece {
            Piece::Logo(size) => shape(Shape::Logo(Area::new(middle - size / 2.0, y, size, size))),
            Piece::Mark => shape(Shape::Mark(Area::new(middle - 20.0, y, 40.0, h))),
            Piece::Title(text, _) => {
                self.add(
                    TITLE,
                    Look::Title,
                    &text,
                    Area::new(BODY.x, y, BODY.w, h),
                    false,
                );
            }
            Piece::Text(text) => {
                self.add(
                    STATUS,
                    Look::Text,
                    &text,
                    Area::new(BODY.x, y, BODY.w, h),
                    false,
                );
            }
            Piece::Button(id, look, text) => self.place_buttons(vec![(id, look, text)], y, h),
            Piece::Buttons(buttons) => self.place_buttons(buttons, y, h),
            Piece::Track => {
                self.add(
                    TRACK,
                    Look::Track,
                    "",
                    Area::new(middle - 140.0, y, 280.0, h),
                    false,
                );
            }
            Piece::Rows(rows) => {
                shape(Shape::Card(Area::new(BODY.x, y, BODY.w, h)));
                let mut top = y + 1.0;
                for (index, row) in rows.into_iter().enumerate() {
                    if index > 0 {
                        shape(Shape::Line(Area::new(BODY.x + 1.0, top, BODY.w - 2.0, 1.0)));
                        top += 1.0;
                    }
                    let height = row.height();
                    match row {
                        Row::Folder => self.place_folder(top, height),
                        Row::Switch(switch) => {
                            let area =
                                Area::new(BODY.x + 6.0, top + 2.0, BODY.w - 12.0, height - 4.0);
                            let child = self.add(switch.id, Look::Switch, &switch.text, area, true);
                            let state = if switch.on { BST_CHECKED.0 } else { 0 };
                            // SAFETY: the switch belongs to this thread.
                            unsafe {
                                SendMessageW(
                                    child,
                                    BM_SETCHECK,
                                    Some(WPARAM(state as usize)),
                                    None,
                                );
                            }
                        }
                    }
                    top += height;
                }
            }
        }
    }

    fn place_folder(&self, y: f32, h: f32) {
        let say = self.language.get();
        let left = BODY.x + 17.0;
        self.shapes
            .borrow_mut()
            .push(Shape::FolderIcon(left, y + h / 2.0 - 8.0));
        let wide = self.width(Look::SmallGhost, say.change());
        let button = BODY.x + BODY.w - 17.0 - wide;
        let text = format!("{}\n{}", say.folder(), self.folder.borrow().display());
        self.add(
            FOLDER,
            Look::Folder,
            &text,
            Area::new(left + 28.0, y + 11.0, button - 12.0 - left - 28.0, h - 22.0),
            true,
        );
        self.add(
            CHANGE,
            Look::SmallGhost,
            say.change(),
            Area::new(button, y + (h - 30.0) / 2.0, wide, 30.0).inset(-RING),
            true,
        );
    }

    fn width(&self, look: Look, text: &str) -> f32 {
        let (letters, sides) = match look {
            Look::Primary => (Letters::Button, 60.0),
            Look::Ghost => (Letters::Body, 44.0),
            Look::SmallGhost => (Letters::Link, 24.0),
            _ => (Letters::Link, 12.0),
        };
        self.painter.borrow().width(text, letters) + sides
    }

    fn place_buttons(&self, buttons: Vec<(i32, Look, String)>, y: f32, h: f32) {
        const GAP: f32 = 10.0;
        let widths = buttons
            .iter()
            .map(|(_, look, text)| self.width(*look, text))
            .collect::<Vec<_>>();
        let total = widths.iter().sum::<f32>() + GAP * (widths.len() - 1) as f32;
        let mut x = BODY.x + (BODY.w - total) / 2.0;
        for ((id, look, text), width) in buttons.into_iter().zip(widths) {
            self.add(
                id,
                look,
                &text,
                Area::new(x, y, width, h).inset(-RING),
                false,
            );
            x += width + GAP;
        }
    }

    fn add(&self, id: i32, look: Look, text: &str, area: Area, on_card: bool) -> HWND {
        let (class, style) = match look {
            Look::Track => (PROGRESS_CLASSW, 0),
            Look::Switch => (w!("BUTTON"), WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32),
            look if look.is_button() => (w!("BUTTON"), WS_TABSTOP.0 | BS_PUSHBUTTON as u32),
            _ => (w!("STATIC"), SS_OWNERDRAW | SS_NOPREFIX),
        };
        // What a screen reader says, in one line.
        let name = match look {
            Look::Track => self.language.get().copying().to_owned(),
            Look::Folder => text.replacen('\n', ": ", 1),
            _ => text.replace('\n', " "),
        };
        let name = if look.is_button() {
            name.replace('&', "&&")
        } else {
            name
        };
        // SAFETY: a child of our window, made and subclassed on its thread.
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                &HSTRING::from(name),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                self.pixels(area.x),
                self.pixels(area.y),
                self.pixels(area.w),
                self.pixels(area.h),
                Some(self.window.get()),
                Some(HMENU(id as isize as *mut _)),
                None,
                None,
            )
            .unwrap_or_default();
            self.children.borrow_mut().push(Child {
                hwnd,
                id,
                look,
                area,
                on_card,
                text: text.to_owned(),
            });
            if look == Look::Track {
                SendMessageW(hwnd, PBM_SETRANGE32, None, Some(LPARAM(1000)));
            }
            let _ = SetWindowSubclass(hwnd, Some(child_proc), 1, 0);
            if matches!(id, TITLE | STATUS) {
                if let Some(speaker) = &self.speaker {
                    const POLITE: i32 = 1;
                    let _ = speaker.SetHwndProp(
                        hwnd,
                        OBJID_CLIENT.0 as u32,
                        CHILDID_SELF,
                        LiveSetting_Property_GUID,
                        &VARIANT::from(POLITE),
                    );
                }
            }
            hwnd
        }
    }

    fn child(&self, id: i32) -> Option<HWND> {
        self.children
            .borrow()
            .iter()
            .find(|child| child.id == id)
            .map(|child| child.hwnd)
    }

    fn announce(&self, id: i32) {
        if let Some(child) = self.child(id) {
            // SAFETY: the control is alive.
            unsafe {
                NotifyWinEvent(
                    EVENT_OBJECT_LIVEREGIONCHANGED,
                    child,
                    OBJID_CLIENT.0,
                    CHILDID_SELF as i32,
                );
            }
        }
    }

    fn set_status(&self, text: &str) {
        let child = {
            let mut children = self.children.borrow_mut();
            let Some(child) = children.iter_mut().find(|child| child.id == STATUS) else {
                return;
            };
            if child.text == text {
                return;
            }
            child.text = text.to_owned();
            child.hwnd
        };
        // SAFETY: the control is alive and no borrow is held over the call.
        unsafe {
            let _ = SetWindowTextW(child, &HSTRING::from(text));
        }
        self.announce(STATUS);
    }

    /// The control Enter presses when nothing else is chosen.
    fn main_button(&self) -> Option<HWND> {
        let children = self.children.borrow();
        let find = |look| children.iter().find(|child| child.look == look);
        find(Look::Primary)
            .or_else(|| find(Look::Link))
            .map(|child| child.hwnd)
    }

    fn focus_main(&self) {
        let target = self.main_button().unwrap_or(self.window.get());
        // SAFETY: both windows belong to this thread.
        unsafe {
            let _ = SetFocus(Some(target));
        }
    }

    /// Enter and Escape. Tab, Shift+Tab and Space are Windows' own.
    fn key(&self, key: usize) -> bool {
        // SAFETY: messages go to live controls of this thread.
        unsafe {
            if key == VK_ESCAPE.0 as usize {
                self.leave();
                return true;
            }
            if key != VK_RETURN.0 as usize {
                return false;
            }
            let focus = GetFocus();
            let pressed = {
                let children = self.children.borrow();
                children
                    .iter()
                    .find(|child| child.hwnd == focus && child.look.is_button())
                    .filter(|child| child.look != Look::Switch)
                    .map(|child| child.hwnd)
            };
            if let Some(button) = pressed.or_else(|| self.main_button()) {
                SendMessageW(button, BM_CLICK, None, None);
            }
            true
        }
    }

    /// Escape, the cross and Alt+F4: stops what can be stopped, then leaves.
    fn leave(&self) {
        if self.committed.get() {
            return;
        }
        if let Some(cancel) = &*self.cancel.borrow() {
            cancel.request();
            return;
        }
        // SAFETY: the window belongs to this thread.
        unsafe {
            let _ = DestroyWindow(self.window.get());
        }
    }

    fn command(self: &Rc<Self>, id: i32) {
        match id {
            INSTALL => self.begin(),
            OPTIONS => self.go(Screen::Options),
            BACK => self.go(Screen::Hello),
            CHANGE => self.choose_folder(),
            REMOVE => self.begin(),
            RETRY => self.begin(),
            OPEN => self.open_and_leave(),
            CLOSE => self.leave(),
            CANCEL => {
                let failed = matches!(&*self.screen.borrow(), Screen::Failed(_));
                if failed && self.removing.is_none() {
                    self.go(Screen::Hello);
                } else {
                    self.leave();
                }
            }
            DESKTOP => self.desktop.set(self.is_on(id)),
            OPEN_AFTER => self.open_after.set(self.is_on(id)),
            DATA => self.data.set(self.is_on(id)),
            _ => {}
        }
    }

    fn open_and_leave(&self) {
        let opened = work::open_browser(&self.folder.borrow()).is_ok();
        if opened {
            self.leave();
        }
    }

    fn is_on(&self, id: i32) -> bool {
        self.child(id).is_some_and(|child| {
            // SAFETY: the switch is alive.
            unsafe { SendMessageW(child, BM_GETCHECK, None, None).0 == BST_CHECKED.0 as isize }
        })
    }

    /// Starts the worker, or starts it again after a problem.
    fn begin(&self) {
        if self.cancel.borrow().is_some() {
            return;
        }
        if self.removing.is_none() && self.automatic.get().is_none() {
            // Something may have been installed since the first look.
            let chosen = self.folder.borrow().clone();
            if let failed @ Screen::Failed(_) = self.look_around() {
                return self.go(failed);
            }
            if !self.update.get() {
                *self.folder.borrow_mut() = chosen;
            }
        }
        let (send, receive) = channel();
        let window = self.window.get().0 as isize;
        let tell = move |event| {
            let _ = send.send(event);
            // SAFETY: posting to a window that is gone only fails.
            unsafe {
                let _ = PostMessageW(Some(HWND(window as *mut _)), WM_WORK, WPARAM(0), LPARAM(0));
            }
        };
        let cancel = Cancel::default();
        *self.events.borrow_mut() = Some(receive);
        *self.cancel.borrow_mut() = Some(cancel.clone());
        self.progress.set(None);
        if let Some(pid) = self.automatic.get() {
            self.committed.set(true);
            std::thread::spawn(move || work::update(pid, tell));
        } else if let Some(folder) = self.removing.clone() {
            let data = self.data.get();
            std::thread::spawn(move || work::remove(&folder, data, tell));
        } else {
            let install = Install {
                folder: self.folder.borrow().clone(),
                desktop: self.desktop.get(),
                update: self.update.get(),
                webview_missing: !system::webview2_installed(),
            };
            std::thread::spawn(move || work::install(&install, &cancel, tell));
        }
        self.start_waiting();
        self.go(Screen::Working);
    }

    /// The bar moves by itself only until there is something real to show, and
    /// only if Windows is set to show animations.
    fn start_waiting(&self) {
        let mut animations = windows::core::BOOL(1);
        // SAFETY: one BOOL is read into a live local; the timer is ours.
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&raw mut animations).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            self.phase.set(0.0);
            if animations.as_bool() {
                SetTimer(Some(self.window.get()), WAITING, 16, None);
            }
        }
    }

    fn stop_waiting(&self) {
        // SAFETY: the timer is ours; stopping a stopped one only fails.
        unsafe {
            let _ = KillTimer(Some(self.window.get()), WAITING);
        }
    }

    fn repaint(&self, id: i32) {
        if let Some(child) = self.child(id) {
            // SAFETY: the control is alive.
            unsafe {
                let _ = InvalidateRect(Some(child), None, false);
            }
        }
    }

    fn hear(&self) {
        loop {
            let event = match &*self.events.borrow() {
                Some(events) => events.try_recv(),
                None => return,
            };
            let Ok(event) = event else { return };
            self.handle(event);
        }
    }

    fn handle(&self, event: Event) {
        match event {
            Event::Committed => {
                self.committed.set(true);
                // Nothing can be stopped any more, so nothing offers it.
                let gone = {
                    let mut children = self.children.borrow_mut();
                    let (gone, left) = std::mem::take(&mut *children)
                        .into_iter()
                        .partition::<Vec<_>, _>(|child| matches!(child.id, CANCEL | CLOSE));
                    *children = left;
                    gone
                };
                // SAFETY: the controls are ours and not handling a message.
                unsafe {
                    let _ = SetFocus(Some(self.window.get()));
                    for child in gone {
                        let _ = DestroyWindow(child.hwnd);
                    }
                }
            }
            Event::Waiting => {
                self.progress.set(None);
                self.start_waiting();
                self.repaint(TRACK);
                self.set_status(self.language.get().file_in_use());
            }
            Event::Copied(part) => {
                let waited = self.progress.replace(Some(part)).is_none();
                self.stop_waiting();
                if let Some(track) = self.child(TRACK) {
                    // SAFETY: the control is alive.
                    unsafe {
                        SendMessageW(track, PBM_SETPOS, Some(WPARAM(part as usize)), None);
                    }
                }
                self.repaint(TRACK);
                if part >= 1000 {
                    self.set_status(self.language.get().shortcuts());
                } else if waited {
                    self.set_status(self.language.get().copying());
                }
            }
            Event::Cancelled => {
                self.finish_work();
                self.go(Screen::Hello);
            }
            Event::Finished(Err(problem)) => {
                self.finish_work();
                self.go(Screen::Failed(problem));
            }
            Event::Finished(Ok(())) => {
                self.finish_work();
                if self.automatic.get().is_some() {
                    self.leave();
                    return;
                }
                if self.removing.is_none()
                    && self.open_after.get()
                    && work::open_browser(&self.folder.borrow()).is_ok()
                {
                    // The browser takes over; this window only says goodbye.
                    self.opened.set(true);
                    // SAFETY: the timer is ours.
                    unsafe {
                        SetTimer(Some(self.window.get()), LEAVING, 1500, None);
                    }
                }
                self.go(Screen::Done);
            }
        }
    }

    fn finish_work(&self) {
        self.stop_waiting();
        self.committed.set(false);
        *self.cancel.borrow_mut() = None;
    }

    fn choose_folder(&self) {
        let Some(picked) = self.pick_folder() else {
            return;
        };
        let folder = own_folder(&picked, PRODUCT);
        let refusal =
            system::folder_refusal(&folder).or_else(|| check_folder_content(&folder, None).err());
        match refusal {
            Some(refusal) => self.go(Screen::Failed(Problem::Folder(refusal))),
            None => {
                *self.folder.borrow_mut() = folder;
                self.go(Screen::Options);
            }
        }
    }

    fn pick_folder(&self) -> Option<PathBuf> {
        let current = self.folder.borrow().clone();
        // SAFETY: the dialog runs its own loop on this thread and no borrow is
        // held meanwhile; the returned string is freed once.
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog
                .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
                .ok()?;
            let _ = dialog.SetTitle(&HSTRING::from(self.language.get().folder()));
            if let Some(start) = current.ancestors().skip(1).find(|part| part.is_dir()) {
                if let Ok(start) =
                    SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None)
                {
                    let _ = dialog.SetFolder(&start);
                }
            }
            dialog.Show(Some(self.window.get())).ok()?;
            let name = dialog
                .GetResult()
                .ok()?
                .GetDisplayName(SIGDN_FILESYSPATH)
                .ok()?;
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0.cast()));
            path
        }
    }

    fn rescale(&self, dpi: u32, to: &RECT) {
        self.dpi.set(dpi);
        // SAFETY: the window and its controls belong to this thread.
        unsafe {
            let _ = SetWindowPos(
                self.window.get(),
                None,
                to.left,
                to.top,
                self.pixels(WIDTH),
                self.pixels(HEIGHT),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            for child in &*self.children.borrow() {
                let area = child.area;
                let _ = SetWindowPos(
                    child.hwnd,
                    None,
                    self.pixels(area.x),
                    self.pixels(area.y),
                    self.pixels(area.w),
                    self.pixels(area.h),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        self.repaint_all();
    }

    fn repaint_all(&self) {
        // SAFETY: the window and its controls belong to this thread.
        unsafe {
            let _ = InvalidateRect(Some(self.window.get()), None, false);
            for child in &*self.children.borrow() {
                let _ = InvalidateRect(Some(child.hwnd), None, false);
            }
        }
    }

    fn paint_window(&self, hdc: HDC) {
        let theme = self.theme();
        let size = (self.pixels(WIDTH), self.pixels(HEIGHT));
        let shapes = self.shapes.borrow();
        let _ = self
            .painter
            .borrow_mut()
            .draw(hdc, size, self.dpi.get(), |canvas| {
                let window = Area::new(0.0, 0.0, WIDTH, HEIGHT);
                canvas.fill(window, RADIUS, theme.background)?;
                canvas.outline(window, RADIUS, 1.0, theme.line)?;
                for shape in &*shapes {
                    match shape {
                        Shape::Logo(area) => canvas.logo(area.x, area.y, area.w, theme.dark)?,
                        Shape::Mark(area) => {
                            canvas.text("!", Letters::Title, Align::Center, *area, theme.text)?;
                        }
                        Shape::Card(area) => {
                            canvas.fill(*area, 15.0, theme.card)?;
                            canvas.outline(*area, 15.0, 1.0, theme.line)?;
                        }
                        Shape::Line(area) => canvas.fill(*area, 0.0, theme.line)?,
                        Shape::FolderIcon(x, y) => canvas.folder(*x, *y, theme.text)?,
                    }
                }
                Ok(())
            });
    }

    fn paint_child(&self, hwnd: HWND, hdc: HDC) {
        // SAFETY: questions to a live control, asked before anything is
        // borrowed for painting.
        let (state, checked, focused, size) = unsafe {
            let mut bounds = RECT::default();
            let _ = GetClientRect(hwnd, &mut bounds);
            let hidden = SendMessageW(hwnd, WM_QUERYUISTATE, None, None).0 as u32 & UISF_HIDEFOCUS;
            let is_button = self
                .children
                .borrow()
                .iter()
                .any(|child| child.hwnd == hwnd && child.look.is_button());
            let ask = |message| {
                if is_button {
                    SendMessageW(hwnd, message, None, None).0 as u32
                } else {
                    0
                }
            };
            (
                ask(BM_GETSTATE),
                ask(BM_GETCHECK) == BST_CHECKED.0,
                GetFocus() == hwnd && hidden == 0,
                (bounds.right, bounds.bottom),
            )
        };
        let children = self.children.borrow();
        let Some(child) = children.iter().find(|child| child.hwnd == hwnd) else {
            return;
        };
        let hot = state & (BST_HOT | BST_PUSHED) != 0;
        let _ = self
            .painter
            .borrow_mut()
            .draw(hdc, size, self.dpi.get(), |canvas| {
                self.draw_child(canvas, child, hot, checked, focused)
            });
    }

    fn draw_child(
        &self,
        canvas: &Canvas,
        child: &Child,
        hot: bool,
        checked: bool,
        focused: bool,
    ) -> Result<()> {
        let theme = self.theme();
        let whole = Area::new(0.0, 0.0, child.area.w, child.area.h);
        let button = whole.inset(RING);
        let text = child.text.as_str();
        canvas.clear(if child.on_card {
            theme.card
        } else {
            theme.background
        });
        let ring = |radius| {
            if focused {
                canvas.outline(whole, radius, 1.5, theme.text)
            } else {
                Ok(())
            }
        };
        let ghost = |radius, letters| {
            canvas.fill(button, radius, theme.fill)?;
            if hot {
                canvas.fill(button, radius, theme.fill)?;
            }
            canvas.text(text, letters, Align::Center, button, theme.text)?;
            ring(radius + RING)
        };
        match child.look {
            Look::Title => canvas.text(text, Letters::Title, Align::Center, whole, theme.text),
            Look::Text => canvas.text(text, Letters::Body, Align::Center, whole, theme.muted),
            Look::FootLeft => canvas.text(text, Letters::Small, Align::Left, whole, theme.muted),
            Look::FootRight => canvas.text(text, Letters::Small, Align::Right, whole, theme.muted),
            Look::Folder => draw_lines(canvas, theme, text, 0.0, 0.0, whole.w),
            Look::Primary => {
                let mut fill = theme.button;
                if hot {
                    fill.a = 0.88;
                }
                canvas.fill(button, 14.0, fill)?;
                canvas.text(
                    text,
                    Letters::Button,
                    Align::Center,
                    button,
                    theme.on_button,
                )?;
                ring(14.0 + RING)
            }
            Look::Ghost => ghost(14.0, Letters::Body),
            Look::SmallGhost => ghost(11.0, Letters::Link),
            Look::Link => {
                let color = if hot { theme.text } else { theme.muted };
                canvas.text(text, Letters::Link, Align::Center, button, color)?;
                ring(8.0)
            }
            Look::Close => {
                if hot {
                    canvas.fill(button, 8.0, theme.fill)?;
                }
                canvas.cross(whole.w / 2.0, whole.h / 2.0, 9.0, theme.muted)?;
                ring(8.0 + RING)
            }
            Look::Switch => {
                const BOX: f32 = 13.0;
                let mark = Area::new(whole.w - 11.0 - BOX, (whole.h - BOX) / 2.0, BOX, BOX);
                draw_lines(canvas, theme, text, 11.0, 9.0, mark.x - 23.0)?;
                if checked {
                    canvas.fill(mark, 2.5, theme.button)?;
                    canvas.check(mark.x, mark.y, theme.on_button)?;
                } else {
                    canvas.outline(mark, 2.5, 1.0, theme.muted)?;
                }
                ring(10.0)
            }
            Look::Track => {
                canvas.fill(whole, whole.h / 2.0, theme.fill)?;
                let filled = match self.progress.get() {
                    Some(part) => Area::new(0.0, 0.0, whole.w * f32::from(part) / 1000.0, whole.h),
                    None => {
                        // A short piece travels from one end to the other.
                        let piece = whole.w * 0.3;
                        let left = self.phase.get() * (whole.w + piece) - piece;
                        let (from, to) = (left.max(0.0), (left + piece).min(whole.w));
                        Area::new(from, 0.0, (to - from).max(0.0), whole.h)
                    }
                };
                if filled.w > 0.5 {
                    canvas.fill(filled, whole.h / 2.0, theme.button)?;
                }
                Ok(())
            }
        }
    }
}

/// A row's words: one line and smaller muted ones under it.
fn draw_lines(
    canvas: &Canvas,
    theme: &Theme,
    text: &str,
    x: f32,
    mut y: f32,
    w: f32,
) -> Result<()> {
    for (index, line) in text.lines().enumerate() {
        let (letters, color, h) = if index == 0 {
            (Letters::Body, theme.text, 19.0)
        } else {
            (Letters::Small, theme.muted, 16.0)
        };
        canvas.text(line, letters, Align::Left, Area::new(x, y, w, h), color)?;
        y += h;
    }
    Ok(())
}

extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: called by Windows on the window's thread with valid arguments
    // for each message; WM_DPICHANGED carries a rectangle.
    unsafe {
        let Some(app) = app().filter(|app| app.window.get() == window) else {
            return DefWindowProcW(window, message, wparam, lparam);
        };
        match message {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                app.paint_window(BeginPaint(window, &mut paint));
                let _ = EndPaint(window, &paint);
                return LRESULT(0);
            }
            WM_PRINTCLIENT => {
                app.paint_window(HDC(wparam.0 as *mut _));
                return LRESULT(0);
            }
            // The empty parts of the window move it.
            WM_NCHITTEST => return LRESULT(HTCAPTION as isize),
            WM_COMMAND if wparam.0 >> 16 == BN_CLICKED as usize => {
                app.command(low(wparam.0));
                return LRESULT(0);
            }
            WM_SCREEN => {
                let screen = app.screen.borrow().clone();
                app.show(screen);
                return LRESULT(0);
            }
            WM_WORK => {
                app.hear();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == WAITING => {
                app.phase.set((app.phase.get() + 0.011) % 1.0);
                app.repaint(TRACK);
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == LEAVING => {
                let _ = KillTimer(Some(window), LEAVING);
                app.leave();
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let to = *(lparam.0 as *const RECT);
                app.rescale(low(wparam.0) as u32, &to);
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                let dark = system::dark_theme();
                if app.dark.replace(dark) != dark {
                    app.repaint_all();
                }
            }
            WM_CLOSE => {
                app.leave();
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

unsafe extern "system" fn child_proc(
    child: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(child, &mut paint);
            if let Some(app) = app() {
                app.paint_child(child, hdc);
            }
            let _ = EndPaint(child, &paint);
            return LRESULT(0);
        }
        WM_PRINTCLIENT => {
            if let Some(app) = app() {
                app.paint_child(child, HDC(wparam.0 as *mut _));
            }
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(child, Some(child_proc), 1);
        }
        _ => {}
    }
    let result = DefSubclassProc(child, message, wparam, lparam);
    // Windows may draw its own look at once on these; ours goes over it.
    if matches!(
        message,
        BM_SETSTATE
            | BM_SETCHECK
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_UPDATEUISTATE
            | WM_MOUSELEAVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_ENABLE
            | WM_SETTEXT
            | PBM_SETPOS
    ) {
        let _ = InvalidateRect(Some(child), None, false);
    }
    result
}

// From headers the `windows` crate keeps elsewhere.
const WM_MOUSELEAVE: u32 = 0x02a3;
const SS_OWNERDRAW: u32 = 0x0d;
const SS_NOPREFIX: u32 = 0x80;

/// Pictures of every screen for review, taken from the real window. Only in
/// debug builds: nothing is installed or removed here.
#[cfg(debug_assertions)]
pub fn pictures(into: &Path, dpi: Option<u32>) -> Result<()> {
    use crate::paint::Picture;
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};

    const RENDER_FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    let app = start(None)?;
    *app.folder.borrow_mut() = r"D:\Programs\Rich Browser".into();
    let window = app.window.get();
    if let Some(dpi) = dpi {
        app.rescale(dpi, &RECT::default());
    }
    let open = Problem::BrowserOpen { removing: false };
    let newer = Problem::NewerInstalled {
        version: "1.1.0".into(),
    };
    let space = Problem::NoSpace {
        drive: "D:".into(),
        megabytes: 120,
    };
    let stopped = Problem::Stopped {
        code: Some(2),
        removing: false,
    };
    let occupied = Problem::Folder(crate::plan::FolderRefusal::Occupied);
    let left = Problem::DataLeft(vec![
        crate::plan::Left::Work,
        crate::plan::Left::Passwords,
        crate::plan::Left::Keys,
    ]);
    let screens = [
        ("1-hello", Screen::Hello),
        ("2-options", Screen::Options),
        ("3-install", Screen::Working),
        ("4-done", Screen::Done),
        ("5-browser-open", Screen::Failed(open)),
        ("5-unclean", Screen::Failed(Problem::UncleanExit)),
        ("5-held", Screen::Failed(Problem::ProgramHeld)),
        ("5-newer", Screen::Failed(newer)),
        ("5-space", Screen::Failed(space)),
        ("5-webview", Screen::Failed(Problem::NoWebView)),
        ("5-folder", Screen::Failed(occupied)),
        ("5-stopped", Screen::Failed(stopped)),
        ("6-remove", Screen::Ask),
        ("6-data-left", Screen::Failed(left)),
        ("7-update", Screen::Hello),
    ];
    // SAFETY: the window, its controls and the picture belong to this thread.
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        for (language, tongue) in [(Language::Russian, "ru"), (Language::English, "en")] {
            for (dark, shade) in [(false, "light"), (true, "dark")] {
                app.language.set(language);
                app.dark.set(dark);
                for (name, screen) in &screens {
                    if language == Language::English && *name != "1-hello" {
                        continue;
                    }
                    app.update.set(*name == "7-update");
                    app.progress
                        .set((*screen == Screen::Working).then_some(460));
                    app.show(screen.clone());
                    let mut message = MSG::default();
                    for _ in 0..12 {
                        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&message);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    let size = (app.pixels(WIDTH), app.pixels(HEIGHT));
                    let picture = Picture::new(size)?;
                    PrintWindow(window, picture.dc, RENDER_FULL_CONTENT).ok()?;
                    let mut file = (size.0 as u32).to_le_bytes().to_vec();
                    file.extend((size.1 as u32).to_le_bytes());
                    file.extend(picture.pixels());
                    let path = into.join(format!("{name}-{shade}-{tongue}.bgra"));
                    let _ = std::fs::write(path, file);
                }
            }
        }
        let _ = DestroyWindow(window);
    }
    Ok(())
}
