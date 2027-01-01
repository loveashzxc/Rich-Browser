//! A controller belonging only to this document. It never uses a browser,
//! extension, Work or privileged Tauri environment.
use super::{
    access::{Ledger, Listed, LocalFileAccess, LocalFileLink},
    disk::{self, Document},
    guard::{self, Launch},
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::Arc,
};
use tauri::Manager;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::{w, Error, Interface, Result, HSTRING, PWSTR},
    Win32::{
        Foundation::{E_FAIL, E_POINTER, HWND, RECT},
        UI::Shell::SHCreateMemStream,
    },
};
use zephium_core::{
    ids::ItemId,
    local_file::{link_site, Neighbour, Refusal, Scope, Use},
};

/// What tells one version of a document from another.
pub(super) type Mark = [u8; 32];
/// Longer addresses are not offered: nobody reads them, and they carry the most.
const MAX_LINK: usize = 2000;

/// The person's agreement: this tab, this very document, these names. Memory only.
#[derive(Clone)]
struct Grant {
    mark: Mark,
    listed: Listed,
}
/// An HTML page and what it asked for. Lives on the UI thread with its view.
struct Page {
    mark: Mark,
    ledger: RefCell<Ledger>,
    /// Reads wait here, so one page has one file in memory at a time.
    queue: RefCell<VecDeque<Waiting>>,
    reading: Cell<bool>,
    link: RefCell<Option<LocalFileLink>>,
    /// The names the chrome was last given: an agreement covers these and no
    /// name the page asked for since.
    offered: RefCell<Option<Listed>>,
    /// The chrome has been told and has not looked yet.
    told: Cell<bool>,
}
struct Waiting {
    file: Neighbour,
    args: ICoreWebView2WebResourceRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
    env: ICoreWebView2Environment,
}
struct View {
    id: ItemId,
    controller: ICoreWebView2Controller,
    folder: Option<tempfile::TempDir>,
    path: String,
    page: Option<Rc<Page>>,
}
impl Drop for View {
    fn drop(&mut self) {
        // Nobody waits for these files any more.
        if let Some(page) = &self.page {
            page.queue.take();
        }
        // SAFETY: this controller belongs to this UI thread and closes once.
        let Some(folder) = self.folder.take() else {
            return;
        };
        let mut pid = 0;
        // SAFETY: this controller belongs to this UI thread.
        unsafe {
            if let Ok(core) = self.controller.CoreWebView2() {
                let _ = core.BrowserProcessId(&mut pid);
            }
            super::profiles::release(folder, pid, || {
                let _ = self.controller.Close();
            });
        }
    }
}

#[derive(Default)]
struct Slot {
    generation: u64,
    requested: Option<ItemId>,
    view: Option<View>,
    covered: [bool; 3],
}
thread_local! {static SLOTS:RefCell<HashMap<String,Slot>>=RefCell::default();}
thread_local! {static GRANTS:RefCell<HashMap<ItemId,Grant>>=RefCell::default();}
thread_local! {static READS:RefCell<HashMap<u64,(Rc<Page>,Waiting)>>=RefCell::default();}
thread_local! {static HIDDEN:RefCell<std::collections::VecDeque<(String,View)>>=const{RefCell::new(std::collections::VecDeque::new())};}

fn park(label: &str, slot: &mut Slot) {
    if let Some(view) = slot.view.take() {
        // SAFETY: only the UI thread detaches a view from its active slot.
        if unsafe { view.controller.SetIsVisible(false) }.is_ok() {
            HIDDEN.with_borrow_mut(|views| views.push_back((label.to_owned(), view)));
        }
    }
}
pub(super) fn retire(id: ItemId) {
    GRANTS.with_borrow_mut(|grants| grants.remove(&id));
    HIDDEN.with_borrow_mut(|views| views.retain(|(_, view)| view.id != id));
    SLOTS.with_borrow_mut(|slots| {
        for slot in slots.values_mut() {
            if slot.requested == Some(id) {
                slot.requested = None;
                slot.view = None;
                slot.generation = slot.generation.wrapping_add(1);
            }
        }
    });
}

pub(super) fn resume(label: &str, id: ItemId, rect: RECT) -> Option<String> {
    let view = HIDDEN.with_borrow_mut(|views| {
        let i = views
            .iter()
            .position(|(owner, v)| owner == label && v.id == id)?;
        views.remove(i).map(|(_, view)| view)
    })?;
    SLOTS.with_borrow_mut(|slots| {
        let slot = slots.get_mut(label)?;
        if slot.requested != Some(id) {
            return None;
        }
        // SAFETY: the cached controller has the same tab and parent window.
        unsafe {
            view.controller.SetBounds(rect).ok()?;
            view.controller
                .SetIsVisible(!slot.covered.contains(&true))
                .ok()?;
        }
        let path = view.path.clone();
        slot.view = Some(view);
        Some(path)
    })
}

pub(super) fn reserve(label: &str, id: ItemId) -> u64 {
    HIDDEN.with_borrow_mut(|views| views.retain(|(owner, v)| v.id != id || owner == label));
    SLOTS.with_borrow_mut(|slots| {
        for (owner, slot) in slots.iter_mut() {
            if owner != label && slot.requested == Some(id) {
                slot.requested = None;
                slot.view = None;
                slot.generation = slot.generation.wrapping_add(1);
            }
        }
        let slot = slots.entry(label.into()).or_default();
        park(label, slot);
        slot.generation = slot.generation.wrapping_add(1);
        slot.requested = Some(id);
        slot.view = None;
        slot.generation
    })
}
pub(super) fn close(label: &str, id: Option<ItemId>) {
    if id.is_none() {
        HIDDEN.with_borrow_mut(|views| views.retain(|(owner, _)| owner != label));
        SLOTS.with_borrow_mut(|slots| slots.remove(label));
        return;
    }
    SLOTS.with_borrow_mut(|slots| {
        if let Some(slot) = slots.get_mut(label) {
            if id.is_none() || id == slot.requested {
                park(label, slot);
                slot.requested = None;
                slot.generation = slot.generation.wrapping_add(1);
            }
        }
    })
}
/// The open page of `label`'s current tab.
fn current(label: &str, id: ItemId) -> Option<Rc<Page>> {
    SLOTS.with_borrow(|slots| {
        let slot = slots.get(label).filter(|s| s.requested == Some(id))?;
        slot.view.as_ref()?.page.clone()
    })
}
pub(super) fn access(label: &str, id: ItemId) -> Option<LocalFileAccess> {
    let page = current(label, id)?;
    page.told.set(false);
    page.offered.replace(page.ledger.borrow().offer());
    let mut view = page.ledger.borrow().view();
    view.link = page.link.borrow().clone();
    Some(view)
}
/// Takes the person's agreement and closes the page that asked: the next one
/// starts in a new process, at a new address.
pub(super) fn agree(label: &str, id: ItemId) -> Option<LocalFileAccess> {
    let page = current(label, id)?;
    let listed = page.offered.take()?;
    let mark = page.mark;
    GRANTS.with_borrow_mut(|grants| grants.insert(id, Grant { mark, listed }));
    drop_view(label, id);
    let view = page.ledger.borrow().view();
    Some(view)
}
/// Ends the question about a link; the address comes back only once.
pub(super) fn answer_link(label: &str, id: ItemId) -> Option<String> {
    let link = current(label, id)?.link.take()?;
    Some(link.address)
}
fn drop_view(label: &str, id: ItemId) -> bool {
    SLOTS.with_borrow_mut(|slots| {
        let Some(slot) = slots.get_mut(label).filter(|s| s.requested == Some(id)) else {
            return false;
        };
        slot.view = None;
        slot.generation = slot.generation.wrapping_add(1);
        true
    })
}
/// Reads the tab's file again from disk, for the reload key and button.
pub(super) fn reload(app: &tauri::AppHandle, label: &str, id: Option<ItemId>) -> bool {
    let Some(shown) = SLOTS.with_borrow(|slots| slots.get(label)?.requested) else {
        return false;
    };
    if id.is_some_and(|id| id != shown) || !drop_view(label, shown) {
        return false;
    }
    super::tell(app, label, shown, true);
    true
}
pub(super) fn cover(label: &str, by: super::Cover, covered: bool) -> bool {
    SLOTS.with_borrow_mut(|slots| {
        let slot = slots.entry(label.into()).or_default();
        slot.covered[by as usize] = covered;
        if let Some(v) = &slot.view {
            // SAFETY: thread-local controller on its owner thread.
            unsafe {
                let _ = v.controller.SetIsVisible(!slot.covered.contains(&true));
            }
        }
        slot.view.is_some()
    })
}
pub(super) fn resize(label: &str, id: ItemId, rect: RECT) {
    SLOTS.with_borrow(|slots| {
        if let Some(v) = slots
            .get(label)
            .and_then(|s| s.view.as_ref())
            .filter(|v| v.id == id)
        {
            // SAFETY: the tab is still current in the caller's slot.
            unsafe {
                let _ = v.controller.SetBounds(rect);
            }
        }
    })
}

/// A new site for every opening: `https` and a name that exists nowhere. WebView2
/// loads fonts and modules into a page without an origin only from such a site.
struct Address {
    site: String,
    base: String,
    document: String,
}
fn fresh_address(mime: &str) -> Result<Address> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| Error::from(E_FAIL))?;
    let extension = zephium_core::local_file::FORMATS
        .iter()
        .find(|(_, m)| *m == mime)
        .ok_or(Error::from(E_FAIL))?
        .0;
    let site = format!("https://{:032x}.invalid", u128::from_le_bytes(random));
    // Below the top, so that a step out of the page's folder stays visible.
    let base = format!("{site}/p/");
    Ok(Address {
        document: format!("{base}document.{extension}"),
        site,
        base,
    })
}
fn allow(expected: &str, uri: &str, document: bool, consumed: &Cell<bool>) -> bool {
    document && uri == expected && !consumed.replace(true)
}

/// Runs work back on the thread the view lives on.
type Return = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;
/// The window around a view.
trait Host: Clone + Send + 'static {
    fn run(&self, command: &str);
    fn open(&self, address: String);
    /// What `access` answers has changed.
    fn changed(&self);
    fn back(&self) -> Return;
}
#[derive(Clone)]
struct Owner {
    app: tauri::AppHandle,
    label: String,
    id: ItemId,
}
impl Owner {
    fn send(&self, command: zephium_app::Command) {
        let Self { app, label, id } = self.clone();
        tauri::async_runtime::spawn(async move {
            let target = app.clone();
            let _ = app.run_on_main_thread(move || {
                if !SLOTS.with_borrow(|slots| {
                    slots
                        .get(&label)
                        .is_some_and(|s| s.requested == Some(id) && !s.covered.contains(&true))
                }) {
                    return;
                }
                let Some(shell) = crate::caller::shell_for(&target, &label) else {
                    return;
                };
                if let zephium_app::Command::Run(key) = command {
                    if crate::secondary_windows::front_label(&target) == label {
                        crate::execute_command_or(&target, &key, || {
                            crate::dispatch_operation(
                                &target,
                                &shell,
                                zephium_app::Command::Run(key.clone()),
                            )
                        });
                    }
                } else {
                    shell.dispatch(command);
                }
            });
        });
    }
}
impl Host for Owner {
    fn run(&self, command: &str) {
        self.send(zephium_app::Command::Run(command.into()));
    }
    fn open(&self, address: String) {
        self.send(zephium_app::Command::OpenUrl {
            input: address,
            new_tab: true,
        });
    }
    fn changed(&self) {
        let Self { app, label, id } = self.clone();
        tauri::async_runtime::spawn(async move { super::tell(&app, &label, id, false) });
    }
    fn back(&self) -> Return {
        let app = self.app.clone();
        Arc::new(move |work| {
            let _ = app.run_on_main_thread(work);
        })
    }
}
/// A link may leave only by the person's own press and only to a site. With files
/// beside it a page could put one into the address, so the person reads it first.
fn follow<H: Host>(
    host: &H,
    page: Option<&Page>,
    own: &str,
    uri: String,
    user: bool,
    redirected: bool,
) {
    let Some(site) = outbound(own, &uri, user, redirected) else {
        // A press that leads nowhere is answered with the reason.
        if let Some(page) = page.filter(|_| user && !redirected) {
            page.ledger.borrow_mut().blocked(&uri);
            page.tell(host);
        }
        return;
    };
    let Some(page) = page.filter(|page| page.ledger.borrow().granted()) else {
        return host.open(uri);
    };
    let mut link = page.link.borrow_mut();
    if link.is_none() && uri.len() <= MAX_LINK {
        *link = Some(LocalFileLink { site, address: uri });
        drop(link);
        page.tell(host);
    }
}
fn outbound(own: &str, uri: &str, user: bool, redirected: bool) -> Option<String> {
    (user && !redirected).then(|| link_site(own, uri))?
}
impl Page {
    fn tell<H: Host>(&self, host: &H) {
        if !self.told.replace(true) {
            host.changed();
        }
    }
}
/// Starts the next read, off this thread. Its answer comes back by number, since
/// WebView2's objects stay here.
fn read_next<H: Host>(host: &H, page: &Rc<Page>) {
    if page.reading.get() {
        return;
    }
    let Some(waiting) = page.queue.borrow_mut().pop_front() else {
        return;
    };
    page.reading.set(true);
    let (folder, left) = {
        let ledger = page.ledger.borrow();
        (ledger.folder().to_owned(), ledger.left())
    };
    thread_local! {static NEXT:Cell<u64>=const{Cell::new(0)};}
    let ticket = NEXT.replace(NEXT.get().wrapping_add(1));
    let file = waiting.file.clone();
    READS.with_borrow_mut(|reads| reads.insert(ticket, (page.clone(), waiting)));
    let (back, host) = (host.back(), host.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let read = disk::beside(&folder, &file, left);
        back(Box::new(move || finish(&host, ticket, read)));
    });
}
fn finish<H: Host>(host: &H, ticket: u64, read: std::result::Result<Vec<u8>, Refusal>) {
    let Some((page, waiting)) = READS.with_borrow_mut(|reads| reads.remove(&ticket)) else {
        return;
    };
    page.reading.set(false);
    let data = page.ledger.borrow_mut().settle(&waiting.file.path, read);
    if data.is_none() {
        page.tell(host);
    }
    // SAFETY: the request and its deferral belong to this thread; a view closed
    // meanwhile only makes these calls fail, and the deferral still ends once.
    unsafe {
        if let Some(data) = data {
            let _ = beside(&waiting.env, &waiting.file, &data)
                .and_then(|response| waiting.args.SetResponse(&response));
        }
        let _ = waiting.deferral.Complete();
    }
    read_next(host, &page);
}
/// The answer with a file beside the page. Only a font or a module script needs
/// leave to cross into a page without an origin, and only under its own kind.
unsafe fn beside(
    env: &ICoreWebView2Environment,
    file: &Neighbour,
    data: &[u8],
) -> Result<ICoreWebView2WebResourceResponse> {
    let open = matches!(file.usage, Use::Font | Use::Script);
    let headers = format!(
        "Content-Type: {}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer{}",
        file.mime,
        if open {
            "\r\nAccess-Control-Allow-Origin: *"
        } else {
            ""
        }
    );
    let stream = SHCreateMemStream(Some(data)).ok_or(Error::from(E_FAIL))?;
    env.CreateWebResourceResponse(&stream, 200, w!("OK"), &HSTRING::from(headers))
}
fn requested(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> Option<Use> {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => Some(Use::Style),
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => Some(Use::Script),
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => Some(Use::Image),
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => Some(Use::Font),
        _ => None,
    }
}
/// The text of a policy report, cut where no real one reaches.
unsafe fn body(request: &ICoreWebView2WebResourceRequest) -> Option<Vec<u8>> {
    let content = request.Content().ok()?;
    let mut data = vec![0; 16 * 1024];
    let mut filled = 0;
    while filled < data.len() {
        let mut read = 0;
        let rest = &mut data[filled..];
        content
            .Read(rest.as_mut_ptr().cast(), rest.len() as u32, Some(&mut read))
            .ok()
            .ok()?;
        if read == 0 {
            break;
        }
        filled += read as usize;
    }
    data.truncate(filled);
    Some(data)
}
fn accelerator(key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<&'static str> {
    if alt {
        return None;
    }
    Some(match (key, ctrl, shift) {
        (0x54, true, false) => "tab.new",
        (0x54, true, true) => "tab.reopen",
        (0x57, true, false) => "tab.close",
        (0x4e, true, false) => "window.new",
        (0x31, true, false) => "tab.select.1",
        (0x32, true, false) => "tab.select.2",
        (0x33, true, false) => "tab.select.3",
        (0x34, true, false) => "tab.select.4",
        (0x35, true, false) => "tab.select.5",
        (0x36, true, false) => "tab.select.6",
        (0x37, true, false) => "tab.select.7",
        (0x38, true, false) => "tab.select.8",
        (0x39, true, false) => "tab.select.last",
        (0x09, true, false) => "tab.next",
        (0x09, true, true) => "tab.previous",
        (0x4c, true, false) => "url.focus",
        (0x4f, true, false) => "document.open",
        (0x52, true, false) | (0x74, false, false) => "nav.reload",
        (0x7a, false, false) => "window.fullscreen",
        _ => return None,
    })
}
/// A document on its way into a view.
pub(super) struct Opening {
    pub folder: tempfile::TempDir,
    pub document: Document,
    pub mark: Mark,
    pub scope: Scope,
}
fn create<H: Host>(
    hwnd: HWND,
    id: ItemId,
    host: H,
    opening: Opening,
    listed: Option<Listed>,
    launch: &Launch,
) -> Result<View> {
    let Opening {
        folder,
        document,
        mark,
        scope,
    } = opening;
    // SAFETY: the window is owned by this UI thread, each callback holds its
    // resources, and no document navigation is admitted until all gates exist.
    unsafe {
        let options = CoreWebView2EnvironmentOptions::default();
        options.set_are_browser_extensions_enabled(false);
        options.set_additional_browser_arguments(launch.arguments.into());
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let data = HSTRING::from(folder.path());
        let (tx, rx) = std::sync::mpsc::channel();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                CreateCoreWebView2EnvironmentWithOptions(None, &data, &options, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |code, env| {
                code?;
                tx.send(env).ok();
                Ok(())
            }),
        )
        .map_err(|_| Error::from(E_FAIL))?;
        let env = rx.recv().ok().flatten().ok_or(Error::from(E_POINTER))?;
        let (tx, rx) = std::sync::mpsc::channel();
        let for_controller = env.clone();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                for_controller
                    .CreateCoreWebView2Controller(hwnd, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |code, controller| {
                code?;
                tx.send(controller).ok();
                Ok(())
            }),
        )
        .map_err(|_| Error::from(E_FAIL))?;
        let controller = rx.recv().ok().flatten().ok_or(Error::from(E_POINTER))?;

        let address = fresh_address(document.mime)?;
        let page = (document.mime == "text/html").then(|| {
            let folder = document
                .path
                .rsplit_once('\\')
                .map_or("", |(folder, _)| folder);
            Rc::new(Page {
                mark,
                ledger: RefCell::new(Ledger::new(
                    address.base.clone(),
                    folder.to_owned(),
                    scope,
                    listed,
                )),
                queue: RefCell::default(),
                reading: Cell::new(false),
                link: RefCell::default(),
                offered: RefCell::default(),
                told: Cell::new(false),
            })
        });
        let granted = page.as_ref().is_some_and(|p| p.ledger.borrow().granted());
        let view = View {
            id,
            controller,
            folder: Some(folder),
            path: document.path,
            page: page.clone(),
        };
        view.controller.SetIsVisible(false)?;
        view.controller
            .cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        let core = view.controller.CoreWebView2()?;
        let settings = core.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        // It would show the made-up address under every link.
        settings.SetIsStatusBarEnabled(false)?;
        let forms = settings.cast::<ICoreWebView2Settings4>()?;
        forms.SetIsPasswordAutosaveEnabled(false)?;
        forms.SetIsGeneralAutofillEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings7>()?
            .SetHiddenPdfToolbarItems(
                COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE_AS
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_PRINT,
            )?;
        for script in guard::scripts(granted) {
            let core = core.clone();
            let script = HSTRING::from(*script);
            AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| {
                    core.AddScriptToExecuteOnDocumentCreated(&script, &handler)
                        .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(|code, _| code),
            )
            .map_err(|_| Error::from(E_FAIL))?;
        }
        let navigation = address.document.clone();
        let resource = address.document.clone();
        let mut token = 0;
        let navigated = Cell::new(false);
        let keys = host.clone();
        view.controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                use windows::Win32::UI::Input::KeyboardAndMouse::{
                    GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
                };
                let Some(a) = args else {
                    return Ok(());
                };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                a.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                    return Ok(());
                }
                let mut key = 0;
                a.VirtualKey(&mut key)?;
                let down = |key: u16| GetKeyState(key.into()) < 0;
                let (ctrl, shift, alt) = (down(VK_CONTROL.0), down(VK_SHIFT.0), down(VK_MENU.0));
                if let Some(command) = accelerator(key, ctrl, shift, alt) {
                    a.SetHandled(true)?;
                    keys.run(command);
                } else if ctrl
                    && !alt
                    && !shift
                    && matches!(key, 0x46 | 0x30 | 0xbb | 0xbd | 0x6b | 0x6d)
                {
                    a.cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>()?
                        .SetIsBrowserAcceleratorKeyEnabled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let (links, from, own) = (host.clone(), page.clone(), address.site.clone());
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetCancel(true)?;
                    let mut raw = PWSTR::null();
                    a.Uri(&mut raw)?;
                    let mut redirected = windows::core::BOOL::default();
                    a.IsRedirected(&mut redirected)?;
                    let uri = take_pwstr(raw);
                    let anchor = navigated.get()
                        && !redirected.as_bool()
                        && uri
                            .strip_prefix(&navigation)
                            .is_some_and(|tail| tail.starts_with('#'));
                    if anchor || allow(&navigation, &uri, !redirected.as_bool(), &navigated) {
                        a.SetCancel(false)?
                    } else {
                        let mut user = windows::core::BOOL::default();
                        a.IsUserInitiated(&mut user)?;
                        follow(
                            &links,
                            from.as_deref(),
                            &own,
                            uri,
                            user.as_bool(),
                            redirected.as_bool(),
                        );
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        let (within, told) = (page.clone(), host.clone());
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetCancel(true)?;
                    if let Some(page) = &within {
                        let mut raw = PWSTR::null();
                        a.Uri(&mut raw)?;
                        page.ledger.borrow_mut().blocked(&take_pwstr(raw));
                        page.tell(&told);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        let (links, from, own) = (host.clone(), page.clone(), address.site.clone());
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetHandled(true)?;
                    let mut raw = PWSTR::null();
                    let mut user = windows::core::BOOL::default();
                    a.IsUserInitiated(&mut user)?;
                    a.Uri(&mut raw)?;
                    follow(
                        &links,
                        from.as_deref(),
                        &own,
                        take_pwstr(raw),
                        user.as_bool(),
                        false,
                    );
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(a) = args {
                    a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(a) = args {
                    a.SetCancel(true)?;
                    a.SetHandled(true)?
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(a) = args {
                        a.SetCancel(true)?
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        core.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        let bytes = RefCell::new(Some(document.data));
        let served = Cell::new(false);
        let headers = HSTRING::from(guard::headers(
            document.mime,
            &address.site,
            &address.base,
            granted,
        ));
        let report = format!("{}/report", address.site);
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetResponse(&env.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Forbidden"),
                        w!(""),
                    )?)?;
                    let mut raw = PWSTR::null();
                    a.Request()?.Uri(&mut raw)?;
                    let uri = take_pwstr(raw);
                    let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                    a.ResourceContext(&mut context)?;
                    if allow(
                        &resource,
                        &uri,
                        context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
                        &served,
                    ) {
                        let data = bytes.take().ok_or(Error::from(E_FAIL))?;
                        let stream = SHCreateMemStream(Some(&data)).ok_or(Error::from(E_FAIL))?;
                        a.SetResponse(&env.CreateWebResourceResponse(
                            &stream,
                            200,
                            w!("OK"),
                            &headers,
                        )?)?;
                    } else if let Some(page) = &page {
                        if uri == report {
                            if let Some(text) = body(&a.Request()?) {
                                page.ledger.borrow_mut().report(&text);
                                page.tell(&host);
                            }
                        } else if let Some(usage) = requested(context) {
                            let file = page.ledger.borrow_mut().ask(&uri, usage);
                            page.tell(&host);
                            if let Some(file) = file {
                                page.queue.borrow_mut().push_back(Waiting {
                                    file,
                                    deferral: a.GetDeferral()?,
                                    args: a,
                                    env: env.clone(),
                                });
                                read_next(&host, page);
                            }
                        }
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.Navigate(&HSTRING::from(address.document))?;
        Ok(view)
    }
}

pub(super) fn present(
    window: &tauri::WebviewWindow,
    id: ItemId,
    epoch: u64,
    opening: Opening,
    rect: RECT,
) -> bool {
    let label = window.label();
    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    if !SLOTS.with_borrow(|slots| {
        slots
            .get(label)
            .is_some_and(|s| s.generation == epoch && s.requested == Some(id))
    }) {
        return false;
    }
    let active = SLOTS.with_borrow(|slots| slots.values().filter(|s| s.view.is_some()).count());
    HIDDEN.with_borrow_mut(|views| {
        while !views.is_empty() && active + views.len() >= 3 {
            views.pop_front();
        }
    });
    if active >= 3 {
        return false;
    }
    let owner = Owner {
        app: window.app_handle().clone(),
        label: label.into(),
        id,
    };
    // An agreement is about the document the person saw. A changed one asks again.
    let listed = GRANTS.with_borrow_mut(|grants| {
        if grants.get(&id).is_some_and(|g| g.mark != opening.mark) {
            grants.remove(&id);
        }
        grants.get(&id).map(|grant| grant.listed.clone())
    });
    let Ok(view) = create(hwnd, id, owner, opening, listed, &guard::LAUNCH) else {
        return false;
    };
    // Environment creation pumps messages. The tab might already be closed.
    SLOTS.with_borrow_mut(|slots| {
        let Some(slot) = slots
            .get_mut(label)
            .filter(|s| s.generation == epoch && s.requested == Some(id))
        else {
            return false;
        };
        // SAFETY: the controller is current and the caller has validated the rectangle.
        unsafe {
            if view.controller.SetBounds(rect).is_err()
                || view
                    .controller
                    .SetIsVisible(!slot.covered.contains(&true))
                    .is_err()
            {
                return false;
            }
        }
        slot.view = Some(view);
        true
    })
}

#[cfg(test)]
#[path = "exits.rs"]
mod exits;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_links_need_a_direct_human_http_gesture() {
        let own = "https://ab.invalid";
        let to = "https://example.org/";
        assert_eq!(
            outbound(own, to, true, false).as_deref(),
            Some("example.org")
        );
        assert!(outbound(own, to, false, false).is_none());
        assert!(outbound(own, to, true, true).is_none());
        assert!(outbound(own, "https://ab.invalid/p/next.html", true, false).is_none());
    }
    #[derive(Clone, Default)]
    struct Told(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl Host for Told {
        fn run(&self, _: &str) {}
        fn open(&self, _: String) {
            unreachable!()
        }
        fn changed(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        fn back(&self) -> Return {
            unreachable!()
        }
    }
    #[test]
    fn a_press_on_a_link_to_a_file_beside_the_page_is_answered() {
        let own = "https://ab.invalid";
        let base = format!("{own}/p/");
        let page = Page {
            mark: [0; 32],
            ledger: RefCell::new(Ledger::new(
                base.clone(),
                r"D:\a".into(),
                Scope::Folder,
                Some(Listed::default()),
            )),
            queue: RefCell::default(),
            reading: Cell::new(false),
            link: RefCell::default(),
            offered: RefCell::default(),
            told: Cell::new(false),
        };
        let host = Told::default();
        let press = |user| {
            let uri = format!("{base}next.html");
            follow(&host, Some(&page), own, uri, user, false);
            serde_json::to_value(page.ledger.borrow().view()).unwrap()["missed"].clone()
        };
        assert_eq!(press(false), serde_json::json!([]));
        assert_eq!(
            press(true),
            serde_json::json!([{"name": "next.html", "reason": "page"}])
        );
        assert_eq!(host.0.load(std::sync::atomic::Ordering::Relaxed), 1);
    }
    #[test]
    fn local_accelerators_leave_copy_find_and_scroll_to_the_view() {
        assert_eq!(accelerator(0x74, false, false, false), Some("nav.reload"));
        for key in [0x54, 0x57, 9, 0x4c, 0x4f, 0x52] {
            assert!(accelerator(key, true, false, false).is_some());
        }
        assert_eq!(
            accelerator(0x7a, false, false, false),
            Some("window.fullscreen")
        );
        assert_eq!(accelerator(0x54, true, true, false), Some("tab.reopen"));
        for key in (0x31..=0x39).chain([0x4e]) {
            let command = accelerator(key, true, false, false).unwrap();
            assert!(zephium_core::commands::get(command).is_some(), "{command}");
        }
        for key in [0x43, 0x46, 0x28] {
            assert!(accelerator(key, true, false, false).is_none());
        }
    }
    #[test]
    fn only_the_first_main_document_of_the_right_controller_gets_the_bytes() {
        let a = fresh_address("application/pdf").unwrap().document;
        let b = fresh_address("application/pdf").unwrap().document;
        let once = Cell::new(false);
        assert_ne!(a, b);
        for bad in [
            &b,
            &format!("{a}/next"),
            &format!("{a}?fake"),
            "file:///a.pdf",
            "https://example.test/",
        ] {
            assert!(!allow(&a, bad, true, &once));
        }
        assert!(!allow(&a, &a, false, &once));
        assert!(allow(&a, &a, true, &once));
        assert!(!allow(&a, &a, true, &once));
    }
}
