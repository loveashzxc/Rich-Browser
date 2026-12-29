//! A controller belonging only to this document. It never uses a browser,
//! extension, Work or privileged Tauri environment.
use super::disk::Document;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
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
use zephium_core::ids::ItemId;

struct View {
    id: ItemId,
    controller: ICoreWebView2Controller,
    folder: Option<tempfile::TempDir>,
    path: String,
}
impl Drop for View {
    fn drop(&mut self) {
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
    covered: [bool; 2],
}
thread_local! {static SLOTS:RefCell<HashMap<String,Slot>>=RefCell::default();}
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
pub(crate) fn cover(label: &str, menu: bool, covered: bool) {
    SLOTS.with_borrow_mut(|slots| {
        let slot = slots.entry(label.into()).or_default();
        slot.covered[usize::from(menu)] = covered;
        if let Some(v) = &slot.view {
            // SAFETY: thread-local controller on its owner thread.
            unsafe {
                let _ = v.controller.SetIsVisible(!slot.covered.contains(&true));
            }
        }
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

fn fresh_address(mime: &str) -> Result<String> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| Error::from(E_FAIL))?;
    let extension = zephium_core::local_file::FORMATS
        .iter()
        .find(|(_, m)| *m == mime)
        .ok_or(Error::from(E_FAIL))?
        .0;
    Ok(format!(
        "rich-file://{:032x}/document.{extension}",
        u128::from_le_bytes(random)
    ))
}
fn allow(expected: &str, uri: &str, document: bool, consumed: &Cell<bool>) -> bool {
    document && uri == expected && !consumed.replace(true)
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
    fn link(&self, uri: String, user: bool, redirected: bool) {
        if outbound(&uri, user, redirected) {
            self.send(zephium_app::Command::OpenUrl {
                input: uri,
                new_tab: true,
            });
        }
    }
}
fn outbound(uri: &str, user: bool, redirected: bool) -> bool {
    user && !redirected
        && (uri.starts_with("https://") || uri.starts_with("http://"))
        && zephium_core::navigation::is_allowed_str(uri)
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
        (0x7a, false, false) => "window.fullscreen",
        _ => return None,
    })
}
fn create(hwnd: HWND, owner: Owner, folder: tempfile::TempDir, document: Document) -> Result<View> {
    // SAFETY: the window is owned by this UI thread, each callback holds its
    // resources, and no document navigation is admitted until all gates exist.
    unsafe {
        let options = CoreWebView2EnvironmentOptions::default();
        options.set_are_browser_extensions_enabled(false);
        let scheme = CoreWebView2CustomSchemeRegistration::new("rich-file".into());
        scheme.set_has_authority_component(true);
        scheme.set_treat_as_secure(true);
        options.set_scheme_registrations(vec![Some(scheme.into())]);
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

        let view = View {
            id: owner.id,
            controller,
            folder: Some(folder),
            path: document.path,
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
        let url = fresh_address(document.mime)?;
        let navigation = url.clone();
        let resource = url.clone();
        let mut token = 0;
        let navigated = Cell::new(false);
        let keys = owner.clone();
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
                    keys.send(zephium_app::Command::Run(command.into()));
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
        let links = owner.clone();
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
                        links.link(uri, user.as_bool(), redirected.as_bool());
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, args| {
                if let Some(a) = args {
                    a.SetCancel(true)?
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetHandled(true)?;
                    let mut raw = PWSTR::null();
                    let mut user = windows::core::BOOL::default();
                    a.IsUserInitiated(&mut user)?;
                    a.Uri(&mut raw)?;
                    owner.link(take_pwstr(raw), user.as_bool(), false);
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
        core.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        let bytes = RefCell::new(Some(document.data));
        let served = Cell::new(false);
        let headers=HSTRING::from(format!("Content-Type: {}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; object-src 'none'",document.mime));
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
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.Navigate(&HSTRING::from(url))?;
        Ok(view)
    }
}

pub(super) fn present(
    window: &tauri::WebviewWindow,
    id: ItemId,
    epoch: u64,
    folder: tempfile::TempDir,
    document: Document,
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
    let Ok(view) = create(hwnd, owner, folder, document) else {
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
mod tests {
    use super::*;
    #[test]
    fn local_links_need_a_direct_human_http_gesture() {
        assert!(outbound("https://example.org/", true, false));
        assert!(!outbound("https://example.org/", false, false));
        assert!(!outbound("https://example.org/", true, true));
        for uri in [
            "file:///D:/file",
            "rich-file://id/a",
            "mailto:a@b",
            "https://u:p@example.org/",
            "javascript:alert(1)",
            "about:blank",
        ] {
            assert!(!outbound(uri, true, false));
        }
    }
    #[test]
    fn local_accelerators_leave_copy_find_and_scroll_to_the_view() {
        for key in [0x54, 0x57, 9, 0x4c, 0x4f] {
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
        let a = fresh_address("application/pdf").unwrap();
        let b = fresh_address("application/pdf").unwrap();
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
