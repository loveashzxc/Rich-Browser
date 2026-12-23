//! The product's password path against real pages, on a disposable profile.
//! Offline: every page comes from this file. Input is the page's own trusted
//! input through its protocol; nothing is sent to the desktop.
use super::{protocol, until, Host};
use crate::navigation_epoch::NavigationEpochTracker;
use crate::platform::windows::attest_environment;
use crate::platform::windows::password_page::{
    FillOutcome, FillShape, FillTicket, PageReport, PasswordPage, SubmittedKind,
};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
use wry::{WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};
use zeroize::Zeroizing;

const SITE: &str = "https://richfixture.localhost";
const NAME: &str = "invented@name.test";
const SECRET: &str = "invented \"secret\" \\ é\u{2028}";

/// Everything a hostile page can do to notice or catch the browser: replace
/// the prototypes it would use, shadow document and form members with named
/// elements, and look for an attached debugger the way sites do.
const TRAPS: &str = r#"<script>
globalThis.seen = [];
const own = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
globalThis.read = (id) => own.get.call(document.getElementById(id));
Object.defineProperty(HTMLInputElement.prototype, 'value', {
  configurable: true,
  get() { seen.push('get'); return own.get.call(this); },
  set(text) { seen.push('set'); own.set.call(this, text); },
});
for (const name of ['querySelectorAll', 'getElementById'])
  Document.prototype['_' + name] = Document.prototype[name];
Document.prototype.querySelectorAll = function (...all) { seen.push('query'); return this._querySelectorAll(...all); };
Element.prototype.checkVisibility = () => { seen.push('visible'); return true; };
globalThis.events = [];
for (const name of ['input', 'change', 'submit'])
  addEventListener(name, (event) => events.push(name + ':' + (event.target.id || event.target.name)), true);
globalThis.watched = () => {
  const caught = [];
  const bait = new Error('bait');
  Object.defineProperty(bait, 'stack', { get() { caught.push('stack'); return ''; } });
  console.debug(bait);
  console.debug(Object.create(new Proxy({}, { ownKeys() { caught.push('keys'); return []; } })));
  const prepare = Error.prepareStackTrace;
  Error.prepareStackTrace = () => { caught.push('prepare'); return ''; };
  console.debug(new Error('bait'));
  Error.prepareStackTrace = prepare;
  return caught;
};
</script>"#;

fn page(path: &str) -> Option<String> {
    let body = match path {
        "/login" => {
            r#"<form id="sign" method="post" action="/home">
<input name="elements"><img name="querySelectorAll"><img name="activeElement">
<input id="name" type="email" autocomplete="username"><input id="code" type="password" autocomplete="current-password">
<button id="go">Sign in</button></form>
<iframe id="inner" src="/framed"></iframe><iframe sandbox srcdoc="<input type=password>"></iframe>"#
        }
        "/framed" => {
            r#"<form method="post" action="/home"><input id="name"><input id="code" type="password"><button id="go">Go</button></form>"#
        }
        "/home" => "<h1>Signed in</h1>",
        "/two" => {
            r#"<form><input id="a"><input id="b" type="password"></form><form><input id="c"><input id="d" type="password"></form>"#
        }
        "/new" => {
            r#"<form method="post" action="/home"><input id="name"><input id="code" type="password"><input id="again" type="password"><button id="go">Join</button></form>"#
        }
        "/step" => {
            r#"<form method="post" action="/second"><input id="name" type="email" autocomplete="username webauthn"><button id="go">Next</button></form>"#
        }
        "/second" => {
            r#"<form method="post" action="/home"><input id="code" type="password"><button id="go">Sign in</button></form>"#
        }
        "/loose" => {
            r#"<div id="box"><input id="name"><input id="code" type="password"><button id="eye" aria-pressed="false" onclick="code.type='text'">Show</button><button id="go" onclick="setTimeout(() => box.remove(), 300)">Sign in</button></div>"#
        }
        "/swap" => {
            r#"<form><input id="name"><input id="code" type="password"></form><script>
document.getElementById('name').addEventListener('input', () => { document.getElementById('code').type = 'text'; });</script>"#
        }
        "/sealed" => r#"<form><input id="name"><input id="code" type="password"></form>"#,
        "/auto" => {
            r#"<form id="sign" method="post" action="/auto2" target="_self"><input id="name" value="page"><input id="code" type="password" value="page"><button id="go">Go</button></form><script>
sign.addEventListener('submit', (event) => event.preventDefault());
addEventListener('load', () => setTimeout(() => { sign.requestSubmit(); go.click(); }, 200));</script>"#
        }
        _ => return None,
    };
    Some(format!(
        "<!doctype html><meta charset=utf-8>{}{body}",
        if path == "/framed" { "" } else { TRAPS }
    ))
}

struct Stand {
    view: wry::WebView,
    tracker: NavigationEpochTracker,
    page: Rc<PasswordPage>,
    reports: Rc<RefCell<Vec<PageReport>>>,
    finished: Rc<Cell<u32>>,
    _context: wry::WebContext,
    _host: Host,
    _profile: tempfile::TempDir,
}

impl Stand {
    fn new() -> Self {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        let profile = tempfile::tempdir().unwrap();
        let host = Host::new();
        unsafe {
            let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
        }
        let mut context = wry::WebContext::new(Some(profile.path().to_owned()));
        let tracker = NavigationEpochTracker::new();
        let navigation = tracker.clone();
        let finished = Rc::new(Cell::new(0));
        let loaded = finished.clone();
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_visible(true)
            .with_focused(false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_browser_extensions_enabled(false)
            .with_https_scheme(true)
            .with_custom_protocol("richfixture".into(), |_, request| {
                let path = request.uri().path().to_owned();
                let body = page(&path);
                let policy = if path == "/sealed" {
                    "default-src 'none'; script-src 'unsafe-inline'; sandbox allow-scripts"
                } else {
                    "default-src 'none'; script-src 'unsafe-inline'; frame-src 'self'"
                };
                wry::http::Response::builder()
                    .status(if body.is_some() { 200 } else { 404 })
                    .header("Content-Type", "text/html; charset=utf-8")
                    .header("Content-Security-Policy", policy)
                    .body(Cow::Owned(body.unwrap_or_default().into_bytes()))
                    .unwrap()
            })
            .with_navigation_event_handler(move |event| {
                navigation.observe_navigation(&event);
            })
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, wry::PageLoadEvent::Finished) {
                    loaded.set(loaded.get() + 1);
                }
            })
            .build_as_child(&host)
            .unwrap();
        attest_environment(&view.environment(), profile.path()).unwrap();
        let reports = Rc::new(RefCell::new(Vec::new()));
        let reported = reports.clone();
        let page = PasswordPage::new(view.webview(), tracker.clone(), move |report| {
            reported.borrow_mut().push(report);
        });
        Self {
            view,
            tracker,
            page,
            reports,
            finished,
            _context: context,
            _host: host,
            _profile: profile,
        }
    }

    fn open(&self, path: &str) {
        let before = self.finished.get();
        let address = format!("{SITE}{path}");
        self.tracker.begin(&address).unwrap();
        self.view.load_url(&address).unwrap();
        // The view's first empty page may finish this late too.
        until(|| {
            self.finished.get() > before
                && self
                    .tracker
                    .committed_snapshot()
                    .is_some_and(|(_, at)| at == address)
        });
        self.page.attach();
        self.pause(300);
        self.reports.borrow_mut().clear();
    }

    fn pause(&self, millis: u64) {
        let end = Instant::now() + Duration::from_millis(millis);
        until(|| Instant::now() >= end);
    }

    fn eval(&self, expression: &str) -> Value {
        let reply = protocol(
            &self.view,
            "Runtime.evaluate",
            json!({ "expression": expression, "returnByValue": true }),
        );
        assert!(
            reply.get("exceptionDetails").is_none(),
            "{expression}: {reply}"
        );
        reply["result"]["value"].clone()
    }

    fn look(&self) -> Option<FillTicket> {
        let found = Rc::new(RefCell::new(None));
        let answer = found.clone();
        self.page
            .look(move |ticket| *answer.borrow_mut() = Some(ticket));
        until(|| found.borrow().is_some());
        let ticket = found.borrow_mut().take().unwrap();
        ticket
    }

    fn asks(&self) -> Option<bool> {
        let answer = Rc::new(Cell::new(None));
        let told = answer.clone();
        self.page.asks(move |_, asks| told.set(Some(asks)));
        until(|| answer.get().is_some());
        answer.get().unwrap()
    }

    fn start_fill(
        &self,
        ticket: FillTicket,
        secret: Option<&str>,
    ) -> Rc<Cell<Option<FillOutcome>>> {
        let outcome = Rc::new(Cell::new(None));
        let answer = outcome.clone();
        self.page.fill(
            ticket,
            NAME,
            secret.map(|text| Zeroizing::new(text.to_owned())),
            || true,
            move |done| answer.set(Some(done)),
        );
        outcome
    }

    fn fill(&self, ticket: FillTicket, secret: Option<&str>) -> FillOutcome {
        let outcome = self.start_fill(ticket, secret);
        until(|| outcome.get().is_some());
        outcome.get().unwrap()
    }

    fn values(&self) -> Value {
        self.eval("[read('name'), read('code')]")
    }

    /// Trusted typing and clicking, as the page itself would receive them.
    fn type_into(&self, id: &str, text: &str) {
        self.click(id);
        protocol(&self.view, "Input.insertText", json!({ "text": text }));
    }

    fn click(&self, id: &str) {
        let at = self.eval(&format!(
            "(() => {{ const b = document.getElementById('{id}').getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; }})()"
        ));
        for kind in ["mousePressed", "mouseReleased"] {
            protocol(
                &self.view,
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": at[0], "y": at[1], "button": "left", "clickCount": 1 }),
            );
        }
    }

    fn wait_reports(&self, count: usize) {
        until(|| self.reports.borrow().len() >= count);
    }
}

fn is_login(report: &PageReport, expected: SubmittedKind, name: &str, code: &str) -> bool {
    matches!(report, PageReport::Submitted { origin, kind, username, secret }
        if origin == SITE && *kind == expected && username == name && secret.as_str() == code)
}

#[test]
#[ignore = "requires installed WebView2; offline pages on a disposable profile"]
fn native_fill_reaches_only_the_form_the_person_chose() {
    let stand = Stand::new();

    stand.open("/login");
    // Frameworks watch a field through a property of the element itself and
    // ignore an event that comes without a new value.
    stand.eval(
        "(() => { const field = document.getElementById('code'); let known = '';
        globalThis.heard = [];
        Object.defineProperty(field, 'value', { configurable: true,
          get() { return own.get.call(field); },
          set(text) { known = text; own.set.call(field, text); } });
        field.addEventListener('input', () => { if (read('code') !== known) heard.push(read('code')); }); })()",
    );
    let ticket = stand.look().expect("a plain sign-in form");
    assert_eq!(ticket.origin(), SITE);
    assert_eq!(ticket.shape(), FillShape::Both);
    assert_eq!(stand.values(), json!(["", ""]), "looking changes nothing");
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Filled);
    assert_eq!(stand.values(), json!([NAME, SECRET]));
    assert_eq!(
        stand.eval("events"),
        json!(["input:name", "change:name", "input:code", "change:code"]),
        "the page hears both fields and no submit"
    );
    assert_eq!(stand.eval("heard"), json!([SECRET]));
    assert_eq!(stand.eval("seen"), json!([]), "no page function was called");
    assert_eq!(
        stand.eval("inner.contentDocument.getElementById('code').value"),
        "",
        "a frame of the same site stays empty"
    );
    assert_eq!(
        stand
            .eval("Object.getOwnPropertySymbols(globalThis).some(s => String(s).includes('rich'))"),
        false
    );
    assert!(stand.reports.borrow().is_empty(), "filling submits nothing");
    assert_eq!(stand.eval("watched()"), json!([]), "no debugger to notice");

    // Someone in a frame did not ask for the form around it.
    stand.eval("inner.contentDocument.getElementById('code').focus()");
    assert!(stand.look().is_none());

    // A document that was replaced, even by itself.
    stand.open("/login");
    let ticket = stand.look().unwrap();
    stand.open("/login");
    assert!(!stand.page.admits(&ticket));
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Changed);
    assert_eq!(stand.values(), json!(["", ""]));

    // A document that is replaced while the secret is on its way.
    let ticket = stand.look().unwrap();
    let before = stand.finished.get();
    let address = format!("{SITE}/login?again");
    let outcome = stand.start_fill(ticket, Some(SECRET));
    stand.tracker.begin(&address).unwrap();
    stand.view.load_url(&address).unwrap();
    until(|| stand.finished.get() > before && outcome.get().is_some());
    assert_eq!(outcome.get(), Some(FillOutcome::Changed));
    assert_eq!(stand.values(), json!(["", ""]));

    // The form changed between the choice and the approval.
    for change in [
        "code.hidden = true",
        "code.disabled = true",
        "name.readOnly = true; document.getElementById('name').readOnly = true",
        "code.style.opacity = 0",
        "code.replaceWith(code.cloneNode())",
        "code.after(code.cloneNode())",
        "sign.style.position = 'fixed'; sign.style.left = '-5000px'",
        "code.maxLength = 4",
    ] {
        stand.open("/login");
        let ticket = stand.look().unwrap();
        stand.eval(change);
        assert_ne!(
            stand.fill(ticket, Some(SECRET)),
            FillOutcome::Filled,
            "{change}"
        );
        assert_eq!(stand.values(), json!(["", ""]), "{change}");
    }

    // Only the newest question counts, and the caller may still refuse.
    stand.open("/login");
    let first = stand.look().unwrap();
    let second = stand.look().unwrap();
    assert_eq!(stand.fill(first, Some(SECRET)), FillOutcome::Changed);
    drop(second);
    let ticket = stand.look().unwrap();
    let outcome = Rc::new(Cell::new(None));
    let answer = outcome.clone();
    let secret = Some(Zeroizing::new(SECRET.to_owned()));
    stand.page.fill(
        ticket,
        NAME,
        secret,
        || false,
        move |done| answer.set(Some(done)),
    );
    assert_eq!(outcome.get(), Some(FillOutcome::Changed));
    assert_eq!(stand.values(), json!(["", ""]));

    // The page turns its password field into a readable one once the name is
    // in: the name stays, the password never arrives.
    stand.open("/swap");
    let ticket = stand.look().unwrap();
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Changed);
    assert_eq!(stand.values(), json!([NAME, ""]));

    // The answer itself may end the page it came from.
    for path in ["/home", "/login"] {
        stand.open(path);
        let page = PasswordPage::new(stand.view.webview(), stand.tracker.clone(), |_| {});
        let done = Rc::new(Cell::new(false));
        let (ended, answered) = (page.clone(), done.clone());
        page.look(move |_| {
            ended.revoke();
            answered.set(true);
        });
        until(|| done.get());
    }

    // Two sign-in forms: only the one the person is in.
    stand.open("/two");
    assert!(stand.look().is_none());
    stand.eval("d.focus()");
    let ticket = stand.look().unwrap();
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Filled);
    assert_eq!(
        stand.eval("['a','b','c','d'].map(read)"),
        json!(["", "", NAME, SECRET])
    );

    // Registration takes no saved password.
    stand.open("/new");
    assert!(stand.look().is_none());

    // Two steps: the first never sees the password.
    stand.open("/step");
    let ticket = stand.look().unwrap();
    assert_eq!(ticket.shape(), FillShape::Login);
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Refused);
    let ticket = stand.look().unwrap();
    assert_eq!(stand.fill(ticket, None), FillOutcome::Filled);
    assert_eq!(stand.eval("read('name')"), NAME);
    stand.open("/second");
    let ticket = stand.look().unwrap();
    assert_eq!(ticket.shape(), FillShape::Password);
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Filled);
    assert_eq!(stand.eval("read('code')"), SECRET);

    // Fields outside any form.
    stand.open("/loose");
    let ticket = stand.look().unwrap();
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Filled);

    // An address is not enough: a sandboxed document has no site.
    stand.open("/sealed");
    assert!(stand.look().is_none());

    // A closed or sleeping tab.
    stand.open("/login");
    let ticket = stand.look().unwrap();
    stand.page.revoke();
    assert_eq!(stand.fill(ticket, Some(SECRET)), FillOutcome::Changed);
    assert!(stand.look().is_none());
    assert_eq!(stand.values(), json!(["", ""]));

    // The page's own check does notice the domain this path never enables.
    protocol(&stand.view, "Runtime.enable", json!({}));
    println!("PASSWORD_PAGE_DEBUGGER_CONTROL {}", stand.eval("watched()"));
}

#[test]
#[ignore = "requires installed WebView2; offline pages on a disposable profile"]
fn native_submission_is_reported_once_for_what_a_person_did() {
    let stand = Stand::new();

    // The report outlives the document it came from.
    stand.open("/login");
    stand.type_into("name", NAME);
    stand.type_into("code", SECRET);
    assert!(
        stand.reports.borrow().is_empty(),
        "typing is not submitting"
    );
    // The browser refuses to send an invalid form, so nobody signed in.
    stand.eval("document.getElementById('name').setCustomValidity('no')");
    stand.click("go");
    stand.pause(300);
    assert!(stand.reports.borrow().is_empty());
    stand.eval("document.getElementById('name').setCustomValidity('')");
    let before = stand.finished.get();
    stand.click("go");
    until(|| stand.finished.get() > before);
    stand.wait_reports(1);
    assert_eq!(stand.eval("location.pathname"), "/home");
    stand.pause(500);
    {
        let reports = stand.reports.borrow();
        assert_eq!(reports.len(), 1, "a click and its submit are one");
        assert!(is_login(&reports[0], SubmittedKind::Login, NAME, SECRET));
    }

    // The Enter key, and a password shown as text. A report the browser
    // refuses does not end the listening.
    stand.open("/loose");
    stand.eval("document.getElementById('go').onclick = null");
    stand.type_into("name", &"é".repeat(400));
    stand.type_into("code", SECRET);
    stand.click("code");
    stand.click("go");
    stand.pause(200);
    assert!(stand.reports.borrow().is_empty());
    stand.eval("for (const id of ['name', 'code']) document.getElementById(id).value = ''");
    stand.type_into("name", NAME);
    stand.type_into("code", SECRET);
    stand.click("eye");
    stand.pause(200);
    assert!(
        stand.reports.borrow().is_empty(),
        "showing is not submitting"
    );
    stand.click("code");
    for kind in ["keyDown", "keyUp"] {
        protocol(
            &stand.view,
            "Input.dispatchKeyEvent",
            json!({ "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": if kind == "keyDown" { "\r" } else { "" } }),
        );
    }
    stand.wait_reports(1);
    assert!(is_login(
        &stand.reports.borrow()[0],
        SubmittedKind::Login,
        NAME,
        SECRET
    ));

    // A page that signs in without leaving says so by dropping the form.
    stand.open("/loose");
    stand.type_into("name", NAME);
    stand.type_into("code", SECRET);
    stand.click("go");
    stand.wait_reports(2);
    {
        let reports = stand.reports.borrow();
        assert!(is_login(&reports[0], SubmittedKind::Login, NAME, SECRET));
        assert!(matches!(&reports[1], PageReport::Settled { origin } if origin == SITE));
    }

    // A form hidden or rebuilt while the site thinks is not a sign-in.
    for answer in [
        "box.hidden = true; setTimeout(() => { box.hidden = false; }, 500)",
        "setTimeout(() => code.replaceWith(code.cloneNode()), 200)",
    ] {
        stand.open("/loose");
        stand.eval(&format!(
            "document.getElementById('go').onclick = () => {{ {answer} }}"
        ));
        stand.type_into("name", NAME);
        stand.type_into("code", SECRET);
        stand.click("go");
        stand.pause(2200);
        assert_eq!(stand.reports.borrow().len(), 1, "{answer}");
    }

    // Two steps arrive as two reports; the second has no name of its own.
    stand.open("/step");
    stand.type_into("name", NAME);
    let before = stand.finished.get();
    stand.click("go");
    until(|| stand.finished.get() > before);
    stand.page.attach();
    stand.pause(300);
    stand.type_into("code", SECRET);
    let before = stand.finished.get();
    stand.click("go");
    stand.wait_reports(2);
    until(|| stand.finished.get() > before);
    {
        let reports = stand.reports.borrow();
        assert!(is_login(&reports[0], SubmittedKind::Step, NAME, ""));
        assert!(is_login(&reports[1], SubmittedKind::Login, "", SECRET));
    }
}

#[test]
#[ignore = "requires installed WebView2; offline pages on a disposable profile"]
fn native_silence_unless_a_person_submitted_this_document() {
    let stand = Stand::new();

    // A page with several forms has no single one to fill, and still asks.
    for (path, asks) in [
        ("/two", true),
        ("/new", true),
        ("/home", false),
        ("/step", false),
    ] {
        stand.open(path);
        assert_eq!(stand.asks(), Some(asks), "{path}");
    }
    stand.open("/sealed");
    assert_eq!(stand.asks(), None);

    // Nothing typed stays behind once nobody listens.
    stand.open("/loose");
    stand.type_into("name", NAME);
    stand.type_into("code", SECRET);
    let other = PasswordPage::new(stand.view.webview(), stand.tracker.clone(), |_| {
        panic!("a stopped page reported")
    });
    other.attach();
    stand.pause(200);
    other.revoke();
    stand.click("go");
    stand.pause(500);
    assert!(stand.reports.borrow().is_empty());

    // Registration needs both fields to agree.
    stand.open("/new");
    stand.type_into("name", NAME);
    stand.type_into("code", SECRET);
    stand.type_into("again", "other");
    stand.eval("document.forms[0].addEventListener('submit', event => event.preventDefault())");
    stand.click("go");
    stand.pause(500);
    assert!(stand.reports.borrow().is_empty());
    stand.eval("again.value = ''");
    stand.type_into("again", SECRET);
    stand.click("go");
    stand.wait_reports(1);
    assert!(is_login(
        &stand.reports.borrow()[0],
        SubmittedKind::New,
        NAME,
        SECRET
    ));

    // A page submitting by itself, with nobody there.
    stand.open("/auto");
    stand.pause(1000);
    assert_eq!(stand.eval("events.includes('submit:sign')"), true);
    assert!(stand.reports.borrow().is_empty());

    // A frame of the same site.
    stand.open("/login");
    stand.eval("(() => { const d = inner.contentDocument; d.getElementById('name').value = 'x'; d.getElementById('code').value = 'y'; d.getElementById('go').scrollIntoView(); })()");
    let at = stand.eval("(() => { const f = inner.getBoundingClientRect(), b = inner.contentDocument.getElementById('go').getBoundingClientRect(); return [f.x + inner.clientLeft + b.x + b.width / 2, f.y + inner.clientTop + b.y + b.height / 2]; })()");
    for kind in ["mousePressed", "mouseReleased"] {
        protocol(
            &stand.view,
            "Input.dispatchMouseEvent",
            json!({ "type": kind, "x": at[0], "y": at[1], "button": "left", "clickCount": 1 }),
        );
    }
    until(|| stand.eval("inner.contentDocument.location.pathname") == "/home");
    stand.pause(300);
    assert!(stand.reports.borrow().is_empty());

    // Nothing is reported after the tab is gone.
    stand.open("/loose");
    stand.type_into("name", NAME);
    stand.type_into("code", SECRET);
    stand.page.revoke();
    stand.click("go");
    stand.pause(800);
    assert!(stand.reports.borrow().is_empty());
}
