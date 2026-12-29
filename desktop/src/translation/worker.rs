//! Single local worker. Its controller has a fresh profile and no Tauri bridge.
use super::{
    models::{self, Files, Route},
    Job,
};
use crate::local_files::profiles;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tauri::{AppHandle, Manager};
use tokio::sync::{oneshot, Mutex};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::{w, Error, Interface, Result, HSTRING, PWSTR},
    Win32::{Foundation::*, UI::Shell::SHCreateMemStream},
};

const ROOT: &str = "https://rich-translation.invalid/";
static SERIAL: Mutex<()> = Mutex::const_new(());
static GENERATION: AtomicU64 = AtomicU64::new(0);
thread_local! { static WORKER:RefCell<Option<View>>=const{RefCell::new(None)}; }

struct View {
    controller: ICoreWebView2Controller,
    folder: Option<tempfile::TempDir>,
    key: String,
    reply: Rc<RefCell<Option<oneshot::Sender<String>>>>,
}
impl Drop for View {
    fn drop(&mut self) {
        self.reply.borrow_mut().take();
        let mut pid = 0;
        // SAFETY: the controller is created and released on the same STA.
        unsafe {
            if let Ok(core) = self.controller.CoreWebView2() {
                let _ = core.BrowserProcessId(&mut pid);
            }
            if let Some(folder) = self.folder.take() {
                profiles::release(folder, pid, || {
                    let _ = self.controller.Close();
                });
            }
        }
    }
}

fn discard() {
    drop(WORKER.with(|w| w.take()));
}
pub(super) fn release(app: &AppHandle) {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    let _ = app.run_on_main_thread(discard);
}
async fn main<T: Send + 'static>(
    app: &AppHandle,
    task: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    let (tx, rx) = oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(task());
    })
    .ok()?;
    tokio::time::timeout(Duration::from_secs(30), rx)
        .await
        .ok()?
        .ok()?
}
pub(super) async fn run(
    app: &AppHandle,
    dir: PathBuf,
    route: Route,
    texts: &[String],
    job: &Job,
) -> Option<Vec<String>> {
    if texts.is_empty() || texts.len() > 128 || texts.iter().map(String::len).sum::<usize>() > 16384
    {
        return None;
    }
    let _guard = SERIAL.lock().await;
    if !job.active() {
        return None;
    }
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    let key = format!(
        "{}:{}:{}",
        job.private,
        route.first()?.source,
        route.last()?.target
    );
    let wanted = key.clone();
    let loaded = main(app, move || {
        let same = WORKER.with(|w| w.borrow().as_ref().is_some_and(|v| v.key == wanted));
        if !same {
            discard()
        }
        Some(same)
    })
    .await?;
    if !loaded {
        let files = models::load(dir, route.clone()).await?;
        if !job.active() {
            return None;
        }
        let parent = app.get_webview_window(crate::MAIN_LABEL)?.hwnd().ok()?.0 as usize;
        let base = app.path().app_local_data_dir().ok()?;
        let ready = main(app, move || {
            let (tx, rx) = oneshot::channel();
            let folder = profiles::create(&base)?;
            let view = create(HWND(parent as _), folder, key, files, tx).ok()?;
            if GENERATION.load(Ordering::Relaxed) != generation {
                return None;
            }
            WORKER.with(|w| w.replace(Some(view)));
            Some(rx)
        })
        .await?;
        if tokio::time::timeout(Duration::from_secs(15), ready)
            .await
            .ok()
            .and_then(|r| r.ok())
            .as_deref()
            != Some("ready")
        {
            release(app);
            return None;
        }
    }
    let payload = serde_json::json!({"texts":texts,"route":route}).to_string();
    let response = main(app, move || {
        WORKER.with(|w| {
            let view = w.borrow();
            let worker = view.as_ref()?;
            let (tx, rx) = oneshot::channel();
            worker.reply.replace(Some(tx));
            // SAFETY: payload is JSON data for our own host, never script.
            unsafe {
                worker
                    .controller
                    .CoreWebView2()
                    .ok()?
                    .PostWebMessageAsJson(&HSTRING::from(payload))
                    .ok()?;
            }
            Some(rx)
        })
    })
    .await?;
    let result = tokio::time::timeout(Duration::from_secs(90), response)
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .filter(|v| v.len() == texts.len());
    if result.is_none() {
        release(app);
        return None;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        let _ = handle.run_on_main_thread(move || {
            if GENERATION.load(Ordering::Relaxed) == generation {
                discard()
            }
        });
    });
    result
}

fn allow(expected: &str, uri: &str, clean: bool, done: &Cell<bool>) -> bool {
    clean && uri == expected && !done.replace(true)
}
fn create(
    hwnd: HWND,
    folder: tempfile::TempDir,
    key: String,
    files: Files,
    ready: oneshot::Sender<String>,
) -> Result<View> {
    // SAFETY: all WebView2 calls and handlers run on the Tauri STA. All
    // resources have fixed paths, the worker can consume each model once.
    unsafe {
        let options = CoreWebView2EnvironmentOptions::default();
        options.set_additional_browser_arguments("--mute-audio --disable-component-update".into());
        options.set_are_browser_extensions_enabled(false);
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
            controller,
            folder: Some(folder),
            key,
            reply: Default::default(),
        };
        let controller = &view.controller;
        controller.SetIsVisible(false)?;
        controller
            .cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        let core = controller.CoreWebView2()?;
        let settings = core.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(true)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        let forms = settings.cast::<ICoreWebView2Settings4>()?;
        forms.SetIsPasswordAutosaveEnabled(false)?;
        forms.SetIsGeneralAutofillEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        let url = ROOT.to_owned();
        let navigation = url.clone();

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
                    let address = take_pwstr(raw);
                    if allow(&navigation, &address, !redirected.as_bool(), &navigated) {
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

        let bytes = RefCell::new(files);
        core.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move|_,args|{
            let a=args.ok_or(Error::from(E_POINTER))?;
            a.SetResponse(&env.CreateWebResourceResponse(None,403,w!("Denied"),w!(""))?)?;
            let mut uri=PWSTR::null();a.Request()?.Uri(&mut uri)?;
            let uri=take_pwstr(uri);
            let Some(route)=uri.strip_prefix("https://rich-translation.invalid")else{return Ok(())};
            let data;
            let (body,kind):(&[u8],&str)=match route{
                "/"=> (b"<!doctype html><meta charset=utf-8><script defer src='/host.js'></script>","text/html"),
                "/host.js"=>(include_bytes!("host.js"),"text/javascript"),
                "/worker.js"=>(include_bytes!("worker.js"),"text/javascript"),
                "/bergamot-translator.js"=>(include_bytes!("bergamot-translator.js"),"text/javascript"),
                "/bergamot.wasm"=>(include_bytes!("bergamot.wasm"),"application/wasm"),
                _=>{
                    let Some(content)=bytes.borrow_mut().remove(route) else {return Ok(())};
                    data=content;
                    (data.as_slice(),"application/octet-stream")
                }
            };
            let policy=if route=="/worker.js"{"default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'"} else {"default-src 'none'; script-src 'self'; worker-src 'self'; frame-ancestors 'none'; base-uri 'none'"};
            let headers=HSTRING::from(format!("Content-Type: {kind}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {policy}"));
            let stream=SHCreateMemStream(Some(body)).ok_or(Error::from(E_FAIL))?;
            a.SetResponse(&env.CreateWebResourceResponse(&stream,200,w!("OK"),&headers)?)?;
            Ok(())
        })),&mut token)?;
        view.reply.replace(Some(ready));
        let reply = view.reply.clone();
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let a = args.ok_or(Error::from(E_POINTER))?;
                let mut src = PWSTR::null();
                a.Source(&mut src)?;
                if take_pwstr(src) != ROOT {
                    return Ok(());
                }
                let mut msg = PWSTR::null();
                a.TryGetWebMessageAsString(&mut msg)?;
                let value = take_pwstr(msg);
                if let Some(sender) = reply.borrow_mut().take() {
                    let _ = sender.send(value);
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.Navigate(&HSTRING::from(url))?;
        Ok(view)
    }
}
