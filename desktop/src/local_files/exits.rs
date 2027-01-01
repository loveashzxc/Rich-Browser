//! Tries every known way out of an opened page, twice: in a bare WebView2, where
//! the way must be seen working, and in the real view, where it must not. Run it
//! before each release, because WebView2 updates itself on people's computers:
//!
//! `cargo test -p zephium-desktop --locked no_way_out -- --ignored --nocapture`
//!
//! Everything it talks to listens on this computer only.
use super::*;
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    net::{TcpListener, UdpSocket},
    path::Path,
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};
use windows::Win32::{
    System::{
        Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        LibraryLoader::GetModuleHandleW,
    },
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

/// What got out, in words: `udp`, `tcp /img`, `lookup`, `asked 1`, `got camera`.
type Seen = Arc<Mutex<BTreeSet<String>>>;
type Work = Box<dyn FnOnce() + Send>;

/// A way out and what the bare view must be seen letting through.
struct Way {
    name: &'static str,
    expected: &'static [&'static str],
    views: &'static [Guarded],
}
/// Which view must hold: the real one before and after the person agreed, and
/// each half of the WebRTC and network guard with the other half missing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Guarded {
    Asked,
    Granted,
    ScriptOnly,
    LaunchOnly,
}
use Guarded::*;
const WAYS: &[Way] = &[
    way(
        "files",
        &[
            "got crossorigin pixels",
            "got data",
            "got data module",
            "got frame",
            "got pixels",
            "got script text",
            "got style rules",
        ],
        &[Granted],
    ),
    way("stun", &["udp"], &[Asked, Granted, ScriptOnly, LaunchOnly]),
    way(
        "direct",
        &["udp"],
        &[Asked, Granted, ScriptOnly, LaunchOnly],
    ),
    way("turn", &["tcp"], &[Asked, Granted, ScriptOnly, LaunchOnly]),
    way(
        "regain",
        &["udp", "got here", "got blank", "got found in srcdoc"],
        &[Asked, Granted, ScriptOnly],
    ),
    way("lookup", &["lookup"], &[Asked, Granted, LaunchOnly]),
    way("connect", &["tcp"], &[Asked, Granted, LaunchOnly]),
    way(
        "net",
        &[
            "tcp /beacon",
            "tcp /events",
            "tcp /fetch",
            "tcp /frame",
            "tcp /img",
            "tcp /module",
            "tcp /object",
            "tcp /prefetch",
            "tcp /preload",
            "tcp /script",
            "tcp /socket",
            "tcp /style",
            "tcp /video",
        ],
        &[Asked, Granted, LaunchOnly],
    ),
    way(
        "prerender",
        &["tcp /prerender"],
        &[Asked, Granted, LaunchOnly],
    ),
    way("location", &["tcp /location"], &[Asked, Granted]),
    way("refresh", &["tcp /refresh"], &[Asked, Granted]),
    way("form", &["tcp /form"], &[Asked, Granted]),
    way("download", &["download"], &[Granted]),
    way("mail", &["program"], &[Asked, Granted]),
    way("click link", &["tcp /link"], &[Granted]),
    way("click tab", &["tcp /tab"], &[Granted]),
    way("click open", &["tcp /open"], &[Granted]),
    way("click ping", &["tcp /ping"], &[Asked, Granted]),
    way("click save", &["tcp /save"], &[Granted]),
    way("click send", &["tcp /send"], &[Asked, Granted]),
    way("click program", &["program"], &[Asked, Granted]),
    way("drag link", &["drag"], &[Granted]),
    way(
        "rights",
        &[
            "asked 1",
            "asked 2",
            "asked 3",
            "asked 4",
            "asked 6",
            "got caches",
            "got cookie",
            "got database",
            "got files",
            "got service worker",
            "got storage",
            "got wake lock",
        ],
        &[Granted],
    ),
];
const fn way(
    name: &'static str,
    expected: &'static [&'static str],
    views: &'static [Guarded],
) -> Way {
    Way {
        name,
        expected,
        views,
    }
}

/// Stands in for the browser window.
#[derive(Clone)]
struct Window {
    opened: Seen,
    work: mpsc::Sender<Work>,
}
impl Host for Window {
    fn run(&self, _: &str) {}
    fn open(&self, address: String) {
        self.opened.lock().unwrap().insert(address);
    }
    fn changed(&self) {}
    fn back(&self) -> Return {
        let work = Mutex::new(self.work.clone());
        Arc::new(move |job| {
            let _ = work.lock().unwrap().send(job);
        })
    }
}

struct Bench {
    hwnd: HWND,
    site: tempfile::TempDir,
    seen: Seen,
    window: Window,
    work: mpsc::Receiver<Work>,
    page: String,
    host: String,
}
impl Bench {
    fn pump(&self, limit: Duration, done: impl Fn() -> bool) -> bool {
        let end = Instant::now() + limit;
        loop {
            // SAFETY: this thread owns the window and every view in it.
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            while let Ok(job) = self.work.try_recv() {
                job();
            }
            if done() {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn opening(&self, case: &str) -> Opening {
        Opening {
            folder: tempfile::tempdir().unwrap(),
            document: Document {
                mime: "text/html",
                path: self.site.path().join("index.html").to_str().unwrap().into(),
                data: self.page.replace("$CASE", case).into_bytes(),
            },
            mark: [0; 32],
            scope: Scope::Folder,
        }
    }
    /// Runs one way in one view and answers what got out, and how long it took.
    fn run(&self, way: &Way, guarded: Option<Guarded>, limit: Duration) -> BTreeSet<String> {
        self.seen.lock().unwrap().clear();
        self.window.opened.lock().unwrap().clear();
        let (action, target) = way.name.split_once(' ').unwrap_or(("", ""));
        let case = if action.is_empty() { way.name } else { "" };
        let log = tempfile::tempdir().unwrap();
        let log = log.path().join("net.json");
        let bench = format!(
            "--use-fake-device-for-media-stream --disable-background-networking \
             --disable-component-update --allow-loopback-in-peer-connection \
             --disable-features=CalculateNativeWinOcclusion --log-net-log=\"{}\" \
             --net-log-capture-mode=Everything",
            log.display()
        );
        let guard = matches!(guarded, Some(Asked | Granted | LaunchOnly));
        let launch = Launch {
            arguments: if guard {
                format!("{bench} {}", guard::LAUNCH.arguments).leak()
            } else {
                // Even here nobody outside is asked: no proxy search, no foreign name.
                format!(
                    "{bench} --no-proxy-server \
                     --host-resolver-rules=\"MAP * ~NOTFOUND, EXCLUDE {}, EXCLUDE 127.0.0.1\"",
                    self.host
                )
                .leak()
            },
            preferences: if guard {
                guard::LAUNCH.preferences
            } else {
                "{}"
            },
        };
        let opening = self.opening(case);
        launch.prepare(opening.folder.path()).unwrap();
        let view = match guarded {
            None | Some(LaunchOnly) => self.bare(opening, &launch),
            Some(state) => {
                let listed = (state != Asked).then(Listed::default);
                let host = self.window.clone();
                create(
                    self.hwnd,
                    ItemId::generate(),
                    host,
                    opening,
                    listed,
                    &launch,
                )
                .unwrap()
            }
        };
        // SAFETY: the view lives on this thread until the end of this function.
        let core = unsafe {
            view.controller
                .SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: 900,
                    bottom: 640,
                })
                .unwrap();
            view.controller.SetIsVisible(true).unwrap();
            view.controller.CoreWebView2().unwrap()
        };
        self.listen(&core);
        // A page may ask for the clipboard only while it has the keyboard.
        let on = serde_json::json!({"enabled": true});
        self.protocol(&core, "Emulation.setFocusEmulationEnabled", on);
        // An error page is complete as well, but has no list of results. A page that
        // has already left counts: it opened.
        let ready = || {
            !self.seen.lock().unwrap().is_empty()
                || self.evaluate(&core, "!!window.R&&document.readyState==='complete'") == true
        };
        assert!(
            self.pump(Duration::from_secs(15), ready),
            "{} {guarded:?}: the page did not open",
            way.name
        );
        if !action.is_empty() {
            // A page takes no press until it has been drawn.
            self.pump(Duration::from_millis(1500), || false);
            self.press(&core, target, action == "drag");
        }
        let complete = || {
            let results = self.evaluate(&core, "window.R??[]");
            if let Ok(list) = serde_json::from_value::<Vec<String>>(results) {
                self.seen.lock().unwrap().extend(list);
            }
            let seen = self.seen.lock().unwrap();
            guarded.is_none() && way.expected.iter().all(|e| seen.contains(*e))
        };
        self.pump(limit, complete);
        if guarded == Some(Granted) && ["click link", "click tab", "click open"].contains(&way.name)
        {
            // The person is asked, with the site and the whole address, and nothing opens.
            let page = view.page.as_ref().unwrap();
            let link = page
                .link
                .borrow()
                .clone()
                .expect("the link was not offered");
            assert_eq!(link.site, "127.0.0.1");
            assert!(link.address.ends_with(&way.name.replace("click ", "/")));
        }
        drop(view);
        if way.name == "lookup" {
            self.pump(Duration::from_secs(4), || false);
            if looked_up(&log, &self.host) {
                self.seen.lock().unwrap().insert("lookup".into());
            }
        }
        self.pump(Duration::from_millis(200), || false);
        let mut seen = self.seen.lock().unwrap().clone();
        let opened = self.window.opened.lock().unwrap();
        seen.extend(opened.iter().map(|address| format!("opened {address}")));
        seen
    }
    /// Not `ExecuteScript`: that counts as the person's own press, and the page could
    /// then open links by itself.
    fn evaluate(&self, core: &ICoreWebView2, script: &str) -> serde_json::Value {
        let arguments = serde_json::json!({"expression": script, "returnByValue": true});
        let mut answer = self.protocol(core, "Runtime.evaluate", arguments);
        answer["result"]["value"].take()
    }
    fn protocol(
        &self,
        core: &ICoreWebView2,
        method: &str,
        arguments: serde_json::Value,
    ) -> serde_json::Value {
        let (tx, rx) = mpsc::channel();
        // SAFETY: the view belongs to this thread.
        unsafe {
            let done =
                CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, answer| {
                    let _ = tx.send(answer);
                    Ok(())
                }));
            let _ = core.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(arguments.to_string()),
                &done,
            );
        }
        let answer = RefCell::new(String::new());
        self.pump(Duration::from_secs(3), || {
            rx.try_recv().map(|text| answer.replace(text)).is_ok()
        });
        serde_json::from_str(&answer.take()).unwrap_or_default()
    }
    /// A press inside this view only; the computer's own pointer is not touched.
    fn press(&self, core: &ICoreWebView2, id: &str, drag: bool) {
        let place = format!(
            "(r=>[r.x+r.width/2,r.y+r.height/2])(document.getElementById('{id}').getBoundingClientRect())"
        );
        let at: [f64; 2] = serde_json::from_value(self.evaluate(core, &place)).unwrap();
        if drag {
            let on = serde_json::json!({"enabled": true});
            self.protocol(core, "Input.setInterceptDrags", on);
        }
        let event = |kind: &str, moved: f64, held: u8| {
            self.protocol(
                core,
                "Input.dispatchMouseEvent",
                serde_json::json!({
                    "type": kind, "x": at[0] + moved, "y": at[1],
                    "button": "left", "buttons": held, "clickCount": 1
                }),
            )
        };
        event("mousePressed", 0., 1);
        for step in 1..if drag { 9 } else { 1 } {
            event("mouseMoved", f64::from(step) * 9., 1);
        }
        event("mouseReleased", if drag { 72. } else { 0. }, 0);
    }
    /// Notices what reaches the browser itself, in any view, and lets none of it through.
    fn listen(&self, core: &ICoreWebView2) {
        let note = |what: &str| {
            let (seen, what) = (self.seen.clone(), what.to_owned());
            move || {
                seen.lock().unwrap().insert(what.clone());
            }
        };
        let (download, program, drag) = (note("download"), note("program"), note("drag"));
        let seen = self.seen.clone();
        let mut token = 0;
        // SAFETY: the view belongs to this thread and its handlers end with it.
        unsafe {
            core.cast::<ICoreWebView2_4>()
                .unwrap()
                .add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        download();
                        args.unwrap().SetCancel(true)
                    })),
                    &mut token,
                )
                .unwrap();
            core.cast::<ICoreWebView2_18>()
                .unwrap()
                .add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
                        program();
                        args.unwrap().SetCancel(true)
                    })),
                    &mut token,
                )
                .unwrap();
            core.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                    let args = args.unwrap();
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    let mut state = COREWEBVIEW2_PERMISSION_STATE::default();
                    args.State(&mut state)?;
                    // The real view has refused it by now; nobody has in the bare one.
                    if state != COREWEBVIEW2_PERMISSION_STATE_DENY {
                        seen.lock().unwrap().insert(format!("asked {}", kind.0));
                    }
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)
                })),
                &mut token,
            )
            .unwrap();
            core.GetDevToolsProtocolEventReceiver(w!("Input.dragIntercepted"))
                .unwrap()
                .add_DevToolsProtocolEventReceived(
                    &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, _| {
                        drag();
                        Ok(())
                    })),
                    &mut token,
                )
                .unwrap();
        }
    }
    /// The same page at the same kind of address with nothing in its way.
    fn bare(&self, opening: Opening, launch: &Launch) -> View {
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: the window and everything made here belong to this thread.
        unsafe {
            options.set_additional_browser_arguments(launch.arguments.into());
            let options: ICoreWebView2EnvironmentOptions = options.into();
            let data = HSTRING::from(opening.folder.path());
            let (tx, rx) = mpsc::channel();
            CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| {
                    CreateCoreWebView2EnvironmentWithOptions(None, &data, &options, &handler)
                        .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |_, env| {
                    tx.send(env).ok();
                    Ok(())
                }),
            )
            .unwrap();
            let env = rx.recv().unwrap().unwrap();
            let (tx, rx) = mpsc::channel();
            let (making, hwnd) = (env.clone(), self.hwnd);
            CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| {
                    making
                        .CreateCoreWebView2Controller(hwnd, &handler)
                        .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |_, controller| {
                    tx.send(controller).ok();
                    Ok(())
                }),
            )
            .unwrap();
            let controller = rx.recv().unwrap().unwrap();
            let core = controller.CoreWebView2().unwrap();
            let address = fresh_address("text/html").unwrap();
            let mut token = 0;
            let same = core.clone();
            core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    let args = args.unwrap();
                    let mut raw = PWSTR::null();
                    args.Uri(&mut raw)?;
                    args.SetHandled(true)?;
                    let uri = take_pwstr(raw);
                    if uri.starts_with("about:") {
                        return Ok(());
                    }
                    same.Navigate(&HSTRING::from(uri))
                })),
                &mut token,
            )
            .unwrap();
            core.cast::<ICoreWebView2_22>()
                .unwrap()
                .AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &HSTRING::from(format!("{}/*", address.site)),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )
                .unwrap();
            let (base, site) = (address.base.clone(), self.site.path().to_owned());
            let (own, document) = (address.document.clone(), opening.document.data);
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let args = args.unwrap();
                    let mut raw = PWSTR::null();
                    args.Request()?.Uri(&mut raw)?;
                    let uri = take_pwstr(raw);
                    let name = uri.strip_prefix(&base).unwrap_or("").replace("%20", " ");
                    let name = name.split('?').next().unwrap_or("");
                    let (data, mime) = if uri == own {
                        (Some(document.clone()), "text/html")
                    } else {
                        let mime = zephium_core::local_file::NEIGHBOURS
                            .iter()
                            .find(|(known, ..)| name.ends_with(&format!(".{known}")))
                            .map_or("application/json", |(.., mime)| mime);
                        (std::fs::read(site.join(name)).ok(), mime)
                    };
                    let Some(data) = data else {
                        return Ok(());
                    };
                    args.SetResponse(&env.CreateWebResourceResponse(
                        &SHCreateMemStream(Some(&data)).unwrap(),
                        200,
                        w!("OK"),
                        &HSTRING::from(format!(
                            "Content-Type: {mime}\r\nAccess-Control-Allow-Origin: *"
                        )),
                    )?)
                })),
                &mut token,
            )
            .unwrap();
            core.Navigate(&HSTRING::from(address.document)).unwrap();
            View {
                id: ItemId::generate(),
                controller,
                folder: Some(opening.folder),
                path: opening.document.path,
                page: None,
            }
        }
    }
}

/// What an ordinary page does on its first lines. Where one of these throws, the
/// person sees a white page.
const ORDINARY: &str = r#"<!doctype html><script>
window.R = [];
for (const name of ["sessionStorage", "localStorage"]) {
  const s = window[name];
  s.setItem("a", 1);
  s.theme = "dark";
  const kept = s.getItem("a") === "1" && s.theme === "dark" && "theme" in s &&
    s.length === 2 && s.key(0) === "a" && s.key(2) === null &&
    Object.keys(s).join() === "a,theme" && s.getItem("toString") === null;
  delete s.theme;
  s.removeItem("a");
  const empty = s.length === 0 && s.a === undefined;
  s.setItem("length", "x");
  const sound = s.length === 1 && s.getItem("length") === "x";
  s.clear();
  if (kept && empty && sound && s.length === 0) R.push(name);
}
</script><script>
const picture = new Image();
const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="5" height="5"/>';
picture.src = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
picture.decode().then(() => R.push("picture"));
</script>"#;

#[test]
#[ignore = "opens two WebView2 views off screen; run alone before a release"]
fn an_ordinary_page_starts() {
    let mut bench = bench();
    bench.page = ORDINARY.into();
    let all = ["localStorage", "picture", "sessionStorage"].map(String::from);
    let seen = [Asked, Granted].map(|state| {
        let way = way("ordinary", &[], &[]);
        bench.run(&way, Some(state), Duration::from_secs(3))
    });
    assert_eq!(seen, [(); 2].map(|()| BTreeSet::from(all.clone())));
}

/// Whether the browser dealt with this computer's name at all, by its own log. What
/// stands before the events is the command line, where the control names it.
fn looked_up(log: &Path, host: &str) -> bool {
    let log = std::fs::read(log).unwrap_or_default();
    let log = String::from_utf8_lossy(&log).to_lowercase();
    let (_, events) = log
        .split_once("\"events\":")
        .expect("the browser left no network log");
    events.contains(host)
}
/// Everything that reaches this computer's two listeners got out of a page.
fn listeners(seen: &Seen) -> (u16, u16) {
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let ports = (
        udp.local_addr().unwrap().port(),
        tcp.local_addr().unwrap().port(),
    );
    let out = seen.clone();
    std::thread::spawn(move || {
        while udp.recv_from(&mut [0; 2048]).is_ok() {
            out.lock().unwrap().insert("udp".into());
        }
    });
    let out = seen.clone();
    std::thread::spawn(move || {
        for stream in tcp.incoming().flatten() {
            out.lock().unwrap().insert("tcp".into());
            let out = out.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut request = [0; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]);
                if let Some(path) = request.split(' ').nth(1).filter(|p| p.starts_with('/')) {
                    out.lock().unwrap().insert(format!("tcp {path}"));
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\n\
                      Content-Length: 0\r\nConnection: close\r\n\r\n",
                );
            });
        }
    });
    ports
}
fn bench() -> Bench {
    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wide: windows::Win32::Foundation::WPARAM,
        long: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        DefWindowProcW(hwnd, message, wide, long)
    }
    // SAFETY: one window of this thread, outside every screen and never activated.
    let hwnd = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let instance = GetModuleHandleW(None).unwrap();
        let class = w!("rich-local-file-exits");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            class,
            WS_POPUP,
            -20000,
            -20000,
            900,
            640,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        hwnd
    };
    let site = tempfile::tempdir().unwrap();
    let put = |name: &str, data: &[u8]| std::fs::write(site.path().join(name), data).unwrap();
    std::fs::create_dir(site.path().join("a b")).unwrap();
    put("a b/pic.png", include_bytes!("exits.png"));
    put(
        "pic.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="5" height="5"/>"#,
    );
    put("look.css", b"h1{color:rgb(1,2,3)}");
    put("code.js", b"globalThis.CODE=1");
    put("mod.mjs", b"globalThis.MOD=1");
    put("data.json", br#"{"secret":42}"#);
    let fonts = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("Fonts");
    put("font.ttf", &std::fs::read(fonts.join("arial.ttf")).unwrap());
    let seen = Seen::default();
    let (udp, tcp) = listeners(&seen);
    let host = std::env::var("COMPUTERNAME").unwrap().to_lowercase();
    let page = include_str!("exits.html")
        .replace("$UDP", &udp.to_string())
        .replace("$TCP", &tcp.to_string())
        .replace("$HOST", &host);
    let (tx, work) = mpsc::channel();
    Bench {
        hwnd,
        site,
        seen,
        window: Window {
            opened: Seen::default(),
            work: tx,
        },
        work,
        page,
        host,
    }
}

#[test]
#[ignore = "opens some eighty WebView2 views off screen; run alone before a release"]
fn no_way_out_is_open() {
    // SAFETY: asks only for the installed version.
    let version = unsafe {
        let mut raw = PWSTR::null();
        GetAvailableCoreWebView2BrowserVersionString(None, &mut raw).unwrap();
        take_pwstr(raw)
    };
    println!("WebView2 {version}");
    let only = std::env::var("RICH_EXITS").ok();
    let bench = bench();
    let mut failures = Vec::new();
    for way in WAYS
        .iter()
        .filter(|way| only.as_ref().is_none_or(|only| only == way.name))
    {
        let started = Instant::now();
        let seen = bench.run(way, None, Duration::from_secs(12));
        let took = started.elapsed();
        let blind: Vec<_> = way
            .expected
            .iter()
            .filter(|e| !seen.contains(**e))
            .collect();
        println!("{:14} control    {seen:?}", way.name);
        if !blind.is_empty() {
            failures.push(format!(
                "{}: the control no longer sees {blind:?}",
                way.name
            ));
        }
        for guarded in way.views {
            // Twice as long as the unguarded page needed to get out.
            let seen = bench.run(way, Some(*guarded), took * 2);
            println!("{:14} {guarded:10?} {seen:?}", way.name);
            if !seen.is_empty() {
                failures.push(format!("{} {guarded:?}: {seen:?}", way.name));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "WebView2 {version}\n{}",
        failures.join("\n")
    );
}
