//! The page menu while chrome draws it in place of WebView2's own.
//!
//! WebView2 waits on a deferral until the person chooses. That deferral and
//! the runtime's command numbers stay here, owned by the view that asked;
//! chrome gets a request number and a list of typed rows, and gives back the
//! request and a row. A choice is taken once, for the document, view and
//! window the menu was opened on, and whatever else ends the menu completes
//! the deferral without one.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{Interface, BOOL, PWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::MapWindowPoints;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetLastInputInfo, SetFocus, LASTINPUTINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, IsChild, WindowFromPoint, GA_ROOT,
};
use zephium_core::ids::ItemId;
use zephium_core::image_text::ImageText;
use zephium_core::page_menu::{
    extension_label, search_label, PageMenu, PageMenuAction, PageMenuCommand, PageMenuItem,
    PageMenuSubject,
};
use zephium_core::ports::engine::EngineEvent;

use super::page_open::{windows_context_foreground, ResourceSave};
use super::permits::{EventPermit, Sink};
use super::EngineHost;
use crate::navigation_epoch::{NavigationActivity, NavigationEpochTracker};
use crate::platform::imp::{schedule_browser_timeout, ContentPolicyTimeout};

/// How long a menu may keep its page waiting.
const MENU_TIMEOUT: Duration = Duration::from_secs(60);
/// Work that must not run inside the runtime's own callback, or while the
/// host is borrowed, waits for the next turn of the UI thread.
const NEXT_TURN: Duration = Duration::from_millis(1);
const MAX_ROWS: usize = 64;
const MAX_DEPTH: usize = 3;

static NEXT_REQUEST: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// The view whose menu is open: one for the whole window.
    static OPEN: RefCell<Weak<PageMenuBroker>> = const { RefCell::new(Weak::new()) };
}

/// What every view of the host shares: whether chrome can show a menu now.
#[derive(Default)]
pub(super) struct PageMenuHost {
    ready: Cell<bool>,
    /// A fullscreen page stands over chrome, which could not draw on it.
    fullscreen: Cell<bool>,
}

impl PageMenuHost {
    pub(super) fn set_ready(&self, ready: bool) {
        self.ready.set(ready);
    }

    pub(super) fn set_fullscreen(&self, fullscreen: bool) {
        self.fullscreen.set(fullscreen);
        if fullscreen {
            close_open(false);
        }
    }

    fn can_show(&self) -> bool {
        self.ready.get() && !self.fullscreen.get()
    }
}

/// The waiting native request.
trait NativeMenu {
    fn select(&self, command: i32);
    fn complete(&self);
}

/// Completes the native request exactly once, on every path.
struct Held<M: NativeMenu>(Option<M>);

impl<M: NativeMenu> Held<M> {
    fn finish(mut self, command: i32) {
        if let Some(menu) = self.0.take() {
            menu.select(command);
            menu.complete();
        }
    }
}

impl<M: NativeMenu> Drop for Held<M> {
    fn drop(&mut self) {
        if let Some(menu) = self.0.take() {
            menu.complete();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Native { command: i32, saves: bool },
    Own(PageMenuAction),
}

struct Pending<M: NativeMenu> {
    request: u32,
    activity: NavigationActivity,
    /// By row number; None for a row that cannot be chosen.
    choices: Vec<Option<Choice>>,
    menu: Held<M>,
}

/// The one menu a view may have open.
struct PageMenuTable<M: NativeMenu>(RefCell<Option<Pending<M>>>);

impl<M: NativeMenu> Default for PageMenuTable<M> {
    fn default() -> Self {
        Self(RefCell::new(None))
    }
}

impl<M: NativeMenu> PageMenuTable<M> {
    fn open(&self, pending: Pending<M>) {
        let replaced = self.0.borrow_mut().replace(pending);
        drop(replaced);
    }

    fn request(&self) -> Option<u32> {
        self.0.borrow().as_ref().map(|menu| menu.request)
    }

    /// Takes the menu `request` names, or with None whichever is open. A
    /// number that is not the open menu's leaves it open.
    fn take(&self, request: Option<u32>) -> Option<Pending<M>> {
        self.0
            .borrow_mut()
            .take_if(|menu| request.is_none_or(|request| request == menu.request))
    }

    /// Consumes `request` for the row the person chose. A row that was not
    /// offered, or one offered on a document that is gone, ends the menu
    /// without a choice.
    fn choose(
        &self,
        request: u32,
        row: u32,
        current: impl FnOnce(NavigationActivity) -> bool,
    ) -> Option<(Choice, Pending<M>)> {
        let pending = self.take(Some(request))?;
        let choice = pending
            .choices
            .get(row as usize)
            .cloned()
            .flatten()
            .filter(|_| current(pending.activity))?;
        Some((choice, pending))
    }
}

struct WebViewMenu {
    args: ICoreWebView2ContextMenuRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl NativeMenu for WebViewMenu {
    fn select(&self, command: i32) {
        // SAFETY: the event arguments are live until their deferral completes.
        let _ = unsafe { self.args.SetSelectedCommandId(command) };
    }

    fn complete(&self) {
        // SAFETY: called once by `Held`, on the thread that took the deferral.
        let _ = unsafe { self.deferral.Complete() };
    }
}

/// A data address holds the picture itself.
const MAX_IMAGE_ADDRESS: usize = 28 * 1024 * 1024;
const IMAGE_READING_STEP: std::time::Duration = std::time::Duration::from_millis(100);
const IMAGE_READING_STEPS: u32 = 300;
/// A key is let go of just after its row is chosen. Input later than this
/// many steps is the person at work again.
const IMAGE_CHOICE_STEPS: u32 = 3;

/// What opening one menu leaves to undo.
struct Opened {
    controller: ICoreWebView2Controller,
    container: HWND,
    root: HWND,
    /// The page had the keyboard, which chrome borrows for the menu.
    focused: bool,
    _timeout: ContentPolicyTimeout,
    _focus: Option<ContentPolicyTimeout>,
}

pub(super) struct PageMenuBroker {
    item: Rc<Cell<ItemId>>,
    permit: EventPermit,
    sink: Sink,
    navigation: NavigationEpochTracker,
    presentation: Arc<AtomicBool>,
    host: Rc<PageMenuHost>,
    save: Rc<ResourceSave>,
    table: PageMenuTable<WebViewMenu>,
    opened: RefCell<Option<Opened>>,
    finishing: RefCell<Option<ContentPolicyTimeout>>,
    /// The next look at a picture being read.
    reading: RefCell<Option<ContentPolicyTimeout>>,
    /// A test's own window is never the one in front.
    #[cfg(test)]
    pub(super) assume_foreground: Cell<bool>,
}

impl PageMenuBroker {
    pub(super) fn new(
        item: Rc<Cell<ItemId>>,
        permit: EventPermit,
        sink: Sink,
        navigation: NavigationEpochTracker,
        presentation: Arc<AtomicBool>,
        host: Rc<PageMenuHost>,
    ) -> Rc<Self> {
        Rc::new(Self {
            item,
            permit,
            sink,
            navigation,
            presentation,
            host,
            save: Rc::default(),
            table: PageMenuTable::default(),
            opened: RefCell::new(None),
            finishing: RefCell::new(None),
            reading: RefCell::new(None),
            #[cfg(test)]
            assume_foreground: Cell::new(false),
        })
    }

    pub(super) fn save(&self) -> Rc<ResourceSave> {
        self.save.clone()
    }

    /// The runtime asks for a menu. True leaves it to WebView2; false means
    /// chrome has it, or that none may be shown.
    pub(super) fn requested(
        self: &Rc<Self>,
        controller: &ICoreWebView2Controller,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
    ) -> bool {
        // A newer click ends whatever menu is still open, here or elsewhere.
        close_open(false);
        self.cancel();
        let admitted = super::page_open::filter_windows_context_menu(
            &self.permit,
            &self.navigation,
            &self.presentation,
            controller,
            args,
        );
        self.save.menu(&self.navigation, args, admitted);
        let taken = admitted && self.host.can_show() && self.open(controller, args).is_some();
        admitted && !taken
    }

    /// Hands the menu to chrome; None leaves the native request untouched.
    pub(super) fn open(
        self: &Rc<Self>,
        controller: &ICoreWebView2Controller,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
    ) -> Option<()> {
        let activity = self.navigation.activity_snapshot()?;
        let (items, choices) = read_rows(controller, args)?;
        if !choices.iter().any(Option::is_some) {
            return None;
        }
        let (container, root, x, y) = place(controller, args)?;
        let request = NEXT_REQUEST
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
                last.checked_add(1)
            })
            .ok()?
            .checked_add(1)?;
        let expiring = Rc::downgrade(self);
        let timeout = schedule_browser_timeout(MENU_TIMEOUT, move || {
            if let Some(broker) = expiring.upgrade() {
                broker.dismiss(request, true);
            }
        })?;
        // SAFETY: plain query of this thread's keyboard focus.
        let focused = within(container, unsafe { GetFocus() });
        // Chrome needs the keyboard for the menu, but not from inside the
        // runtime's callback, which is still handling the page's own click.
        let borrowing = Rc::downgrade(self);
        let focus = focused
            .then(|| {
                schedule_browser_timeout(NEXT_TURN, move || {
                    if let Some(broker) = borrowing.upgrade() {
                        broker.borrow_keyboard(request);
                    }
                })
            })
            .flatten();
        // Last of what can fail: a taken deferral must reach its completion.
        // SAFETY: the arguments of the event being handled.
        let deferral = unsafe { args.GetDeferral() }.ok()?;
        self.opened.replace(Some(Opened {
            controller: controller.clone(),
            container,
            root,
            focused,
            _timeout: timeout,
            _focus: focus,
        }));
        self.table.open(Pending {
            request,
            activity,
            choices,
            menu: Held(Some(WebViewMenu {
                args: args.clone(),
                deferral,
            })),
        });
        OPEN.with(|open| open.replace(Rc::downgrade(self)));
        self.permit.emit(
            &self.sink,
            EngineEvent::PageMenuRequested {
                id: self.item.get(),
                menu: PageMenu {
                    request,
                    x,
                    y,
                    items,
                },
            },
        );
        Some(())
    }

    /// The person chose `row` of `request`, or closed it.
    pub(super) fn answer(self: &Rc<Self>, request: u32, row: Option<u32>, refocus: bool) {
        let Some(row) = row else {
            self.dismiss(request, refocus);
            return;
        };
        if self.table.request() != Some(request) {
            return;
        }
        let chosen = self
            .table
            .choose(request, row, |activity| self.current(activity));
        let opened = self.opened.take();
        if let Some(opened) = &opened {
            opened.return_keyboard();
        }
        let (Some((choice, pending)), Some(opened)) = (chosen, opened) else {
            self.save.revoke();
            return;
        };
        let (command, saves) = match choice {
            Choice::Native { command, saves } => (command, saves),
            Choice::Own(action) => {
                self.save.revoke();
                // The runtime's own request ends without a command.
                let activity = pending.activity;
                drop(pending);
                if let PageMenuAction::CopyImageText(source) = &action {
                    // SAFETY: a plain query of this view's controller.
                    if let Ok(core) = unsafe { opened.controller.CoreWebView2() } {
                        let answer = crate::platform::imp::image_text::read(&core, source);
                        self.await_image_text(
                            activity,
                            answer,
                            opened.root,
                            IMAGE_READING_STEPS,
                            None,
                        );
                    }
                    return;
                }
                self.permit.emit(
                    &self.sink,
                    EngineEvent::PageMenuChosen {
                        id: self.item.get(),
                        action,
                    },
                );
                return;
            }
        };
        if !saves {
            self.save.revoke();
        }
        // The command may open a tab, which needs the host this call still
        // borrows, and edits the field that is only now getting focus back.
        let broker = Rc::downgrade(self);
        let finish = schedule_browser_timeout(NEXT_TURN, move || {
            let Some(broker) = broker.upgrade() else {
                return;
            };
            let Pending { activity, menu, .. } = pending;
            if broker.current(activity) && broker.foreground(&opened.controller) {
                menu.finish(command);
            } else {
                broker.save.revoke();
            }
        });
        if finish.is_none() {
            self.save.revoke();
        }
        self.finishing.replace(finish);
    }

    /// Looks again until the picture is read. Nothing is said for a page
    /// that moved on or a tab that closed.
    fn await_image_text(
        self: &Rc<Self>,
        activity: NavigationActivity,
        answer: std::sync::mpsc::Receiver<ImageText>,
        root: HWND,
        steps: u32,
        settled: Option<u32>,
    ) {
        let text = crate::platform::imp::image_text::poll(&answer)
            .or_else(|| (steps == 0).then_some(ImageText::Unreadable));
        if let Some(result) = text {
            if self.current(activity) {
                // The person asked for this card, so Esc is theirs to close
                // it with: chrome takes the keyboard from the page, unless
                // they have moved to another window or gone on typing or
                // clicking while the picture was read.
                let undisturbed = settled.is_none_or(|at| last_input() == Some(at));
                // SAFETY: plain query and move of this thread's focus.
                if undisturbed && within(root, unsafe { GetFocus() }) {
                    let _ = unsafe { SetFocus(Some(root)) };
                }
                self.permit.emit(
                    &self.sink,
                    EngineEvent::ImageText {
                        id: self.item.get(),
                        result,
                    },
                );
            }
            return;
        }
        let broker = Rc::downgrade(self);
        let next = schedule_browser_timeout(IMAGE_READING_STEP, move || {
            if let Some(broker) = broker.upgrade() {
                let settled = settled.or_else(|| {
                    (steps + IMAGE_CHOICE_STEPS <= IMAGE_READING_STEPS)
                        .then(last_input)
                        .flatten()
                });
                broker.await_image_text(activity, answer, root, steps - 1, settled);
            }
        });
        self.reading.replace(next);
    }

    /// Ends `request` without a choice and tells chrome.
    fn dismiss(&self, request: u32, refocus: bool) {
        if let Some(pending) = self.table.take(Some(request)) {
            self.end(pending, refocus);
        }
    }

    /// The page moved on or is going away.
    pub(super) fn cancel(&self) {
        if let Some(finishing) = self.finishing.take() {
            drop(finishing);
        }
        if let Some(pending) = self.table.take(None) {
            self.end(pending, false);
        }
    }

    fn end(&self, pending: Pending<WebViewMenu>, refocus: bool) {
        let request = pending.request;
        self.save.revoke();
        let opened = self.opened.take();
        if let Some(opened) = opened.filter(|_| refocus) {
            opened.return_keyboard();
        }
        drop(pending);
        self.permit.emit(
            &self.sink,
            EngineEvent::PageMenuEnded {
                id: self.item.get(),
                request,
            },
        );
    }

    fn current(&self, activity: NavigationActivity) -> bool {
        self.permit.active_token().is_some()
            && self.presentation.load(Ordering::Acquire)
            && self.navigation.matches_activity(activity)
    }

    fn foreground(&self, controller: &ICoreWebView2Controller) -> bool {
        #[cfg(test)]
        if self.assume_foreground.get() {
            return true;
        }
        windows_context_foreground(&self.permit, &self.presentation, controller)
    }

    fn borrow_keyboard(&self, request: u32) {
        if self.table.request() != Some(request) {
            return;
        }
        let root = self
            .opened
            .borrow()
            .as_ref()
            .filter(|opened| {
                // SAFETY: plain query of this thread's keyboard focus.
                within(opened.container, unsafe { GetFocus() })
            })
            .map(|opened| opened.root);
        if let Some(root) = root {
            // SAFETY: this thread's own window; its subclass passes the focus
            // on to the chrome WebView.
            let _ = unsafe { SetFocus(Some(root)) };
        }
    }
}

impl Opened {
    /// Gives the page back the keyboard it had, unless the person has since
    /// moved to another window.
    fn return_keyboard(&self) {
        // SAFETY: plain query of this thread's keyboard focus.
        if self.focused && within(self.root, unsafe { GetFocus() }) {
            // SAFETY: the controller of the view that asked, on its thread.
            let _ = unsafe {
                self.controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
            };
        }
    }
}

/// When a key or the mouse was last used, in system ticks.
fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: the struct carries its own size and is filled in place.
    unsafe { GetLastInputInfo(&mut info) }
        .as_bool()
        .then_some(info.dwTime)
}

fn within(container: HWND, window: HWND) -> bool {
    !window.0.is_null()
        // SAFETY: plain query of two handle values.
        && (container == window || unsafe { IsChild(container, window) }.as_bool())
}

fn open_broker() -> Option<Rc<PageMenuBroker>> {
    OPEN.with(|open| open.borrow().upgrade())
        .filter(|broker| broker.table.request().is_some())
}

fn close_open(refocus: bool) {
    if let Some(broker) = open_broker() {
        if let Some(request) = broker.table.request() {
            broker.dismiss(request, refocus);
        }
    }
}

/// Chrome opens a menu of its own. Runs on the UI thread, outside the host.
pub fn close_page_menu() {
    close_open(false);
}

/// Another window came to the front, or none of the browser's is there.
pub fn follow_page_menu_window(front: Option<HWND>) {
    let root =
        open_broker().and_then(|broker| broker.opened.borrow().as_ref().map(|opened| opened.root));
    if root.is_some() && root != front {
        close_open(false);
    }
}

/// The wheel turned. Over a page it scrolls what the menu was opened on.
pub fn close_page_menu_on_scroll() {
    let Some((container, root)) = open_broker().and_then(|broker| {
        broker
            .opened
            .borrow()
            .as_ref()
            .map(|opened| (opened.container, opened.root))
    }) else {
        return;
    };
    let mut point = POINT::default();
    // SAFETY: reads the pointer and window ownership on the UI thread.
    let over_page = unsafe {
        if GetCursorPos(&mut point).is_err() {
            return;
        }
        let target = WindowFromPoint(point);
        within(container, target)
            || (GetAncestor(target, GA_ROOT) == root && !within(GetFocus(), target))
    };
    if over_page {
        close_open(true);
    }
}

/// Whether the pointer is over a page rather than over chrome, which a menu
/// or a panel may have brought above one.
pub fn pointer_over_page() -> bool {
    let mut point = POINT::default();
    // SAFETY: reads the pointer on the UI thread.
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return false;
    }
    pointer_over_page_at(None, point)
}

/// Native pointer delivery already knows the message's exact point. Restrict
/// the hit to the foreground owner and an actual page HWND, not chrome.
pub fn pointer_over_page_at(owner: Option<HWND>, point: POINT) -> bool {
    // SAFETY: live handle queries only, no reads of the site's DOM or data.
    let target = unsafe { WindowFromPoint(point) };
    if target.0.is_null()
        || owner.is_some_and(|hwnd| unsafe { GetAncestor(target, GA_ROOT) } != hwnd)
    {
        return false;
    }
    let over = Rc::new(Cell::new(false));
    let found = over.clone();
    super::dispatch::try_with(move |host| {
        found.set(host.stages.values().any(|stage| stage.holds(target)));
    });
    over.get()
}

/// The view's container, its window, and the click in the window's own
/// logical pixels. The runtime reports the click in the view's physical
/// pixels, whatever the page's zoom.
fn place(
    controller: &ICoreWebView2Controller,
    args: &ICoreWebView2ContextMenuRequestedEventArgs,
) -> Option<(HWND, HWND, f64, f64)> {
    let mut container = HWND::default();
    let mut bounds = RECT::default();
    let mut location = POINT::default();
    // SAFETY: out pointers to live stack values, on the view's thread.
    let (root, dpi) = unsafe {
        controller.ParentWindow(&mut container).ok()?;
        controller.Bounds(&mut bounds).ok()?;
        args.Location(&mut location).ok()?;
        let root = GetAncestor(container, GA_ROOT);
        (root, GetDpiForWindow(root))
    };
    if root.0.is_null() || dpi == 0 {
        return None;
    }
    let mut point = [POINT {
        x: bounds.left.checked_add(location.x)?,
        y: bounds.top.checked_add(location.y)?,
    }];
    // SAFETY: maps one point between two live windows of this thread.
    unsafe { MapWindowPoints(Some(container), Some(root), &mut point) };
    let scale = f64::from(dpi) / 96.0;
    Some((
        container,
        root,
        f64::from(point[0].x) / scale,
        f64::from(point[0].y) / scale,
    ))
}

type Rows = (Vec<PageMenuItem>, Vec<Option<Choice>>);

enum Source {
    Native(ICoreWebView2ContextMenuItem),
    Own(PageMenuAction),
}

/// The rows chrome may show, from the items the Rust filter admits.
fn read_rows(
    controller: &ICoreWebView2Controller,
    args: &ICoreWebView2ContextMenuRequestedEventArgs,
) -> Option<Rows> {
    // SAFETY: the arguments of the event being handled.
    let items = unsafe { args.MenuItems() }.ok()?;
    let mut subject = subject(args);
    subject.private = in_private(controller);
    let selection = subject.selection.clone();
    let (mut back, mut forward) = (BOOL::default(), BOOL::default());
    // The runtime leaves Forward enabled with nowhere to go.
    // SAFETY: out pointers to live stack values, on the view's thread.
    unsafe {
        let core = controller.CoreWebView2().ok()?;
        core.CanGoBack(&mut back).ok()?;
        core.CanGoForward(&mut forward).ok()?;
    }
    let mut read = Vec::new();
    for item in collect(&items)? {
        // SAFETY: an out pointer the runtime fills with its own string.
        let Some(name) = read_string(|value| unsafe { item.Name(value) }, 128) else {
            continue;
        };
        if let Some(command) = super::page_open::windows_menu_item_allowed(&name)
            .then(|| PageMenuCommand::from_webview2(&name))
            .flatten()
            .filter(|command| match command {
                PageMenuCommand::Back => back.as_bool(),
                PageMenuCommand::Forward => forward.as_bool(),
                _ => true,
            })
        {
            read.push((command, Source::Native(item)));
        }
    }
    read.extend(
        subject
            .actions()
            .into_iter()
            .map(|action| (action.command(), Source::Own(action))),
    );
    read.sort_by_key(|(command, _)| *command);
    let mut rows = Rows::default();
    let mut previous = None;
    for (command, source) in read {
        let item = match source {
            Source::Native(item) => item,
            Source::Own(action) => {
                if rows.0.len() < MAX_ROWS {
                    rows.0.push(PageMenuItem {
                        command,
                        parent: None,
                        label: match &action {
                            PageMenuAction::SearchSelection(query) => Some(search_label(query)),
                            _ => None,
                        },
                        checked: None,
                        selectable: choosable(&action),
                    });
                    rows.1
                        .push(choosable(&action).then_some(Choice::Own(action)));
                }
                continue;
            }
        };
        // Two names of one command, such as opening in a tab or a window.
        let repeated = command != PageMenuCommand::Extension && previous == Some(command);
        if !repeated && add_row(&mut rows, command, &item, None, selection.as_deref(), 0).is_some()
        {
            previous = Some(command);
        }
    }
    Some(rows)
}

fn add_row(
    rows: &mut Rows,
    command: PageMenuCommand,
    item: &ICoreWebView2ContextMenuItem,
    parent: Option<u32>,
    selection: Option<&str>,
    depth: usize,
) -> Option<()> {
    let mut kind = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND::default();
    let (mut enabled, mut checked, mut native) = (BOOL::default(), BOOL::default(), 0);
    // SAFETY: out pointers to live stack values.
    unsafe {
        item.Kind(&mut kind).ok()?;
        item.IsEnabled(&mut enabled).ok()?;
        item.IsChecked(&mut checked).ok()?;
        item.CommandId(&mut native).ok()?;
    }
    let nested = kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU;
    let extension = command == PageMenuCommand::Extension;
    if rows.0.len() >= MAX_ROWS
        || !enabled.as_bool()
        || kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR
        // Only an extension may nest entries of its own.
        || (nested && (!extension || depth + 1 >= MAX_DEPTH))
    {
        return None;
    }
    let label = if extension {
        // SAFETY: an out pointer the runtime fills with its own string.
        let raw = read_string(|value| unsafe { item.Label(value) }, 4096)?;
        Some(extension_label(&raw, selection)?)
    } else {
        None
    };
    let switches = kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_CHECK_BOX
        || kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_RADIO;
    let row = rows.0.len();
    rows.0.push(PageMenuItem {
        command,
        parent,
        label,
        checked: switches.then_some(checked.as_bool()),
        selectable: !nested,
    });
    rows.1.push((!nested).then_some(Choice::Native {
        command: native,
        saves: command.saves(),
    }));
    if nested {
        // SAFETY: the collection of a submenu item.
        let children = unsafe { item.Children() }.ok().and_then(|c| collect(&c));
        for child in children.unwrap_or_default() {
            let _ = add_row(
                rows,
                command,
                &child,
                Some(row as u32),
                selection,
                depth + 1,
            );
        }
        if rows.0.len() == row + 1 {
            rows.0.pop();
            rows.1.pop();
            return None;
        }
    }
    Some(())
}

fn collect(
    items: &ICoreWebView2ContextMenuItemCollection,
) -> Option<Vec<ICoreWebView2ContextMenuItem>> {
    let mut count = 0;
    // SAFETY: an out pointer, then indices below the count just read.
    unsafe {
        items.Count(&mut count).ok()?;
        (0..count.min(MAX_ROWS as u32))
            .map(|index| items.GetValueAtIndex(index).ok())
            .collect()
    }
}

/// What was clicked. The selection also keeps itself out of an extension's
/// label. Whatever cannot be read is as if it were not there.
fn choosable(action: &PageMenuAction) -> bool {
    !matches!(action, PageMenuAction::TranslateSelection(url) if url.is_empty())
}

/// Unknown counts as private: nothing is offered to a translation service.
fn in_private(controller: &ICoreWebView2Controller) -> bool {
    let mut private = BOOL::from(true);
    // SAFETY: an out pointer to a live stack value, on the view's thread.
    let _ = unsafe {
        controller
            .CoreWebView2()
            .and_then(|core| core.cast::<ICoreWebView2_13>())
            .and_then(|core| core.Profile())
            .and_then(|profile| profile.IsInPrivateModeEnabled(&mut private))
    };
    private.as_bool()
}

fn subject(args: &ICoreWebView2ContextMenuRequestedEventArgs) -> PageMenuSubject {
    let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND::default();
    let (mut selected, mut linked, mut editable) =
        (BOOL::default(), BOOL::default(), BOOL::default());
    // SAFETY: the arguments of the event being handled, and out pointers.
    let target = unsafe {
        let Ok(target) = args.ContextMenuTarget() else {
            return PageMenuSubject::default();
        };
        let read = target
            .Kind(&mut kind)
            .and_then(|()| target.HasSelection(&mut selected))
            .and_then(|()| target.HasLinkUri(&mut linked))
            .and_then(|()| target.IsEditable(&mut editable));
        if read.is_err() {
            return PageMenuSubject::default();
        }
        target
    };
    // SAFETY: out pointers the runtime fills with its own strings.
    unsafe {
        PageMenuSubject {
            page: read_string(|value| target.PageUri(value), 32 * 1024),
            link: linked
                .as_bool()
                .then(|| read_string(|value| target.LinkUri(value), 32 * 1024))
                .flatten(),
            selection: selected
                .as_bool()
                .then(|| read_string(|value| target.SelectionText(value), usize::MAX))
                .flatten(),
            editable: editable.as_bool(),
            private: false,
            image: (kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE)
                .then(|| read_string(|value| target.SourceUri(value), MAX_IMAGE_ADDRESS))
                .flatten(),
            media: matches!(
                kind,
                COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE
                    | COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_VIDEO
                    | COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_AUDIO
            ),
        }
    }
}

/// Reads and frees one string the runtime allocated; None past `limit` units.
fn read_string(
    read: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>,
    limit: usize,
) -> Option<String> {
    let mut value = PWSTR::null();
    let result = read(&mut value);
    let text = (result.is_ok() && !value.is_null())
        .then(|| {
            // SAFETY: a null-terminated string, read no further than its end.
            let length = (0..limit).find(|at| unsafe { *value.0.add(*at) } == 0)?;
            // SAFETY: `length` units were just read above.
            let units = unsafe { std::slice::from_raw_parts(value.0, length) };
            Some(String::from_utf16_lossy(units))
        })
        .flatten();
    // SAFETY: frees the allocation the runtime handed over; null is allowed.
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    text
}

impl EngineHost {
    pub(crate) fn set_page_menu_host(&mut self, ready: bool) {
        self.page_menu_host.set_ready(ready);
        if !ready {
            close_open(true);
        }
    }

    pub(crate) fn answer_page_menu(
        &mut self,
        item: ItemId,
        request: u32,
        row: Option<u32>,
        refocus: bool,
    ) {
        if let Some(view) = self.views.get(&item) {
            view.page_menu.answer(request, row, refocus);
        }
    }

    /// A tab the window no longer shows has no menu either.
    pub(super) fn page_menu_layout_applied(&mut self, shown: &[ItemId]) {
        if open_broker().is_some_and(|broker| !shown.contains(&broker.item.get())) {
            close_open(false);
        }
    }
}

#[cfg(test)]
#[path = "page_menu_tests.rs"]
mod tests;
