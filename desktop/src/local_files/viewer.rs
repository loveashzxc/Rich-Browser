//! A controller belonging only to this document. It never uses a browser,
//! extension, Work or privileged Tauri environment.
use super::disk::Document;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};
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
    _folder: tempfile::TempDir,
}
impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: this controller belongs to this UI thread and closes once.
        unsafe {
            let _ = self.controller.Close();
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

pub(super) fn reserve(label: &str, id: ItemId) -> u64 {
    SLOTS.with_borrow_mut(|slots| {
        let slot = slots.entry(label.into()).or_default();
        slot.generation = slot.generation.wrapping_add(1);
        slot.requested = Some(id);
        slot.view = None;
        slot.generation
    })
}
pub(super) fn close(label: &str, id: Option<ItemId>) {
    SLOTS.with_borrow_mut(|slots| {
        if let Some(slot) = slots.get_mut(label) {
            if id.is_none() || id == slot.requested {
                slot.view = None;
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

fn create(hwnd: HWND, id: ItemId, folder: tempfile::TempDir, document: Document) -> Result<View> {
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
            id,
            controller,
            _folder: folder,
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
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetCancel(true)?;
                    let mut raw = PWSTR::null();
                    a.Uri(&mut raw)?;
                    let mut redirected = windows::core::BOOL::default();
                    a.IsRedirected(&mut redirected)?;
                    if allow(
                        &navigation,
                        &take_pwstr(raw),
                        !redirected.as_bool(),
                        &navigated,
                    ) {
                        a.SetCancel(false)?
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
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(a) = args {
                    a.SetHandled(true)?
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
    let Ok(view) = create(hwnd, id, folder, document) else {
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
