//! Offline, opt-in qualification only. No account data, site IPC or product views.
use super::{protocol, until, Host};
use crate::navigation_epoch::{NavigationActivity, NavigationEpoch, NavigationEpochTracker};
use crate::platform::windows::{attest_environment, take_pwstr_bounded};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webview2_com::DevToolsProtocolEventReceivedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2DevToolsProtocolEventReceivedEventArgs2, ICoreWebView2Settings4,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_core::{Interface, HSTRING, PWSTR};
use wry::{WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const URL: &str = "https://richfixture.localhost/login";
const WORLD: &str = "rich-qualification-main-only";

struct Choice {
    view: NavigationEpochTracker,
    epoch: NavigationEpoch,
    activity: NavigationActivity,
    frame: String,
    loader: String,
}

fn document(tree: &Value) -> Option<(&str, &str)> {
    let frame = tree.get("frameTree")?.get("frame")?;
    if frame.get("parentId").is_some() || frame.get("url")?.as_str()? != URL {
        return None;
    }
    Some((identifier(&frame["id"])?, identifier(&frame["loaderId"])?))
}

fn identifier(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    (!text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control)).then_some(text)
}

impl Choice {
    fn capture(view: &NavigationEpochTracker, tree: &Value) -> Option<Self> {
        let (frame, loader) = document(tree)?;
        let (epoch, target) = view.committed_snapshot()?;
        if target != URL {
            return None;
        }
        Some(Self {
            view: view.clone(),
            epoch,
            activity: view.activity_snapshot()?,
            frame: frame.to_owned(),
            loader: loader.to_owned(),
        })
    }

    fn current(&self, view: &NavigationEpochTracker, tree: &Value) -> bool {
        self.view.same_generation(view)
            && view.matches_activity(self.activity)
            && view.matches_committed_snapshot(self.epoch, URL)
            && document(tree) == Some((self.frame.as_str(), self.loader.as_str()))
    }

    // A named world can already exist when a same-URL reload finishes.
    // Request a fresh name tied to this native navigation, so only a new
    // context-created event can establish its unique identity.
    fn world(&self) -> String {
        format!("{WORLD}-{}", self.epoch.presentation_id().into_raw())
    }

    fn context(&self, event: &Value, id: i64) -> Option<String> {
        let context = event.get("context")?;
        let aux = context.get("auxData")?;
        if id <= 0
            || context["id"].as_i64()? != id
            || context["name"] != self.world()
            || aux["type"] != "isolated"
            || aux["isDefault"] != false
            || aux["frameId"].as_str()? != self.frame
        {
            return None;
        }
        Some(identifier(&context["uniqueId"])?.to_owned())
    }
}

#[test]
fn password_fixture_rejects_replaced_documents_and_subframes() {
    use wry::{NavigationEvent, NavigationEventPhase as Phase, NavigationId};
    let view = NavigationEpochTracker::new();
    let navigate = |id, phase| {
        view.observe_navigation(&NavigationEvent {
            id: NavigationId::from_raw(id),
            phase,
            url: URL.into(),
        })
        .unwrap();
    };
    view.begin(URL).unwrap();
    navigate(1, Phase::Started);
    navigate(1, Phase::Committed);
    let tree = json!({"frameTree":{"frame":{"id":"root","loaderId":"first","url":URL}}});
    let choice = Choice::capture(&view, &tree).unwrap();
    assert!(choice.current(&view, &tree));
    assert!(!choice.current(&NavigationEpochTracker::new(), &tree));
    for (field, value) in [
        ("id", "other"),
        ("loaderId", "next"),
        ("parentId", "root"),
        ("url", "http://richfixture.localhost/login"),
    ] {
        let mut changed = tree.clone();
        changed["frameTree"]["frame"][field] = json!(value);
        assert!(!choice.current(&view, &changed));
    }
    let mut event = json!({"context":{"id":8,"uniqueId":"isolated-8","name":choice.world(),
        "auxData":{"frameId":"root","type":"isolated","isDefault":false}}});
    assert_eq!(choice.context(&event, 8).as_deref(), Some("isolated-8"));
    assert!(choice.context(&event, 9).is_none());
    event["context"]["auxData"]["isDefault"] = json!(true);
    assert!(choice.context(&event, 8).is_none());
    event["context"]["auxData"]["isDefault"] = json!(false);
    event["context"]["auxData"]["frameId"] = json!("child");
    assert!(choice.context(&event, 8).is_none());
    view.begin(URL).unwrap();
    assert!(!choice.current(&view, &tree));
    navigate(2, Phase::Started);
    navigate(2, Phase::Failed);
    assert!(view.matches_committed_snapshot(choice.epoch, URL));
    assert!(!choice.current(&view, &tree));
    view.revoke();
    assert!(Choice::capture(&view, &tree).is_none());
}

fn tree(view: &wry::WebView) -> Value {
    protocol(view, "Page.getFrameTree", json!({}))
}

// Never install a persistent script, binding or child-target listener. Record
// only the named world's context for this single createIsolatedWorld call.
fn isolated_id(view: &wry::WebView, choice: &Choice) -> String {
    let core = view.webview();
    let receiver = unsafe {
        core.GetDevToolsProtocolEventReceiver(&HSTRING::from("Runtime.executionContextCreated"))
    }
    .unwrap();
    let observed = Rc::new(RefCell::new(None));
    let events = observed.clone();
    let expected = choice.world();
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let args = args.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>()?;
        let mut session = PWSTR::null();
        unsafe { args.SessionId(&mut session)? };
        if take_pwstr_bounded(session, 256, 256).as_deref() != Some("") {
            return Ok(());
        }
        let mut raw = PWSTR::null();
        unsafe { args.ParameterObjectAsJson(&mut raw)? };
        if let Some(event) = take_pwstr_bounded(raw, 8192, 8192)
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .filter(|value| value["context"]["name"] == expected)
        {
            *events.borrow_mut() = Some(event);
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe { receiver.add_DevToolsProtocolEventReceived(&handler, &mut token) }.unwrap();
    let response = protocol(
        view,
        "Page.createIsolatedWorld",
        json!({"frameId":choice.frame,"worldName":choice.world()}),
    );
    until(|| observed.borrow().is_some());
    unsafe { receiver.remove_DevToolsProtocolEventReceived(token) }.unwrap();
    let event = observed.borrow_mut().take().unwrap();
    choice
        .context(&event, response["executionContextId"].as_i64().unwrap())
        .unwrap()
}

const FORM: &[u8] = br#"<!doctype html><meta charset=utf-8>
<form id="sample"><input id="login" autocomplete="username">
<input id="code" type="password" autocomplete="current-password">
<button>Sign in</button></form>
<iframe sandbox srcdoc="<input type=password>"></iframe>
<iframe id="control" sandbox="allow-same-origin" srcdoc="<input type=password>"></iframe>"#;

// Fixed synthetic markers only. There is deliberately no API accepting a
// credential, arbitrary selector, page URL or page-supplied script.
fn fill_fixture(
    view: &wry::WebView,
    tracker: &NavigationEpochTracker,
    choice: Choice,
    unique: &str,
) -> bool {
    if !choice.current(tracker, &tree(view)) {
        return false;
    }
    let response = protocol(
        view,
        "Runtime.evaluate",
        json!({
            "uniqueContextId":unique, "returnByValue":true, "userGesture":false,
            "expression":r#"(() => {
            if (self !== top || location.href !== 'https://richfixture.localhost/login' ||
                globalThis.fixturePage || document.forms.length !== 1) return false;
            const form = document.forms[0];
            const login = form.elements.namedItem('login');
            const code = form.elements.namedItem('code');
            if (form.id !== 'sample' || !(login instanceof HTMLInputElement) ||
                !(code instanceof HTMLInputElement) || code.type !== 'password' ||
                [login,code].some(e => e.disabled || e.readOnly || e.value ||
                    !e.getClientRects().length || getComputedStyle(e).visibility !== 'visible')) return false;
            globalThis.fixtureIsolated = true;
            login.value = 'fixture-user';
            code.value = 'fixture-marker';
            return true;
        })()"#
        }),
    );
    assert!(response.get("exceptionDetails").is_none());
    assert!(choice.current(tracker, &tree(view)));
    response["result"]["value"]
        .as_bool()
        .expect("expected an explicit fixture decision")
}

#[test]
#[ignore = "isolated Windows NTFS stand only, disposable WebView2 fixture"]
fn native_password_fixture_main_document_only() {
    assert_eq!(
        std::env::var("RICH_PASSWORD_FIXTURE").as_deref(),
        Ok("isolated-ntfs")
    );
    assert!(!std::env::vars_os().any(|(key, _)| key
        .to_string_lossy()
        .to_ascii_uppercase()
        .starts_with("WEBVIEW2_")));
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let profile = tempfile::tempdir().unwrap();
    let host = Host::new();
    let mut context = wry::WebContext::new(Some(profile.path().to_owned()));
    let tracker = NavigationEpochTracker::new();
    let navigation = tracker.clone();
    let finished = Rc::new(Cell::new(false));
    let loaded = finished.clone();
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_focused(false)
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_browser_extensions_enabled(false)
        .with_https_scheme(true)
        .with_custom_protocol("richfixture".into(), |_, request| {
            let allowed = request.uri().path() == "/login" && request.method() == "GET";
            wry::http::Response::builder()
                .status(if allowed { 200 } else { 404 })
                .header("Content-Type", "text/html; charset=utf-8")
                .header(
                    "Content-Security-Policy",
                    "default-src 'none'; frame-src 'self'; form-action 'none'; base-uri 'none'",
                )
                .body(Cow::Borrowed(if allowed { FORM } else { &[] }))
                .unwrap()
        })
        .with_navigation_handler(|url| url == URL || url == "about:blank")
        .with_navigation_event_handler(move |event| {
            navigation.observe_navigation(&event);
        })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, wry::PageLoadEvent::Finished) && url == URL {
                loaded.set(true);
            }
        })
        .build_as_child(&host)
        .unwrap();
    attest_environment(&view.environment(), profile.path()).unwrap();
    let settings = unsafe { view.webview().Settings() }.unwrap();
    let form_settings = settings.cast::<ICoreWebView2Settings4>().unwrap();
    unsafe {
        settings.SetAreHostObjectsAllowed(false).unwrap();
        settings.SetIsWebMessageEnabled(false).unwrap();
        form_settings.SetIsPasswordAutosaveEnabled(false).unwrap();
        form_settings.SetIsGeneralAutofillEnabled(false).unwrap();
        let mut saving = windows_core::BOOL::default();
        let mut filling = windows_core::BOOL::default();
        form_settings
            .IsPasswordAutosaveEnabled(&mut saving)
            .unwrap();
        form_settings
            .IsGeneralAutofillEnabled(&mut filling)
            .unwrap();
        assert!(!saving.as_bool() && !filling.as_bool());
    }
    let load = || {
        finished.set(false);
        tracker.begin(URL).unwrap();
        view.load_url(URL).unwrap();
        until(|| finished.get());
    };
    load();
    protocol(&view, "Runtime.enable", json!({}));
    let root = tree(&view);
    assert!(document(&root).is_some(), "unexpected main document");
    // Opaque sandbox frames may be separate renderer targets. Keep one
    // same-origin, script-disabled control in the root frame tree too.
    let controls = protocol(
        &view,
        "Runtime.evaluate",
        json!({
            "expression":"document.forms.length === 1 && window.frames.length === 2 && document.getElementById('control').contentDocument.querySelector('input').value === ''",
            "returnByValue":true
        }),
    );
    assert_eq!(controls["result"]["value"], true);
    assert!(root["frameTree"]["childFrames"]
        .as_array()
        .is_some_and(|frames| !frames.is_empty()));
    let choice = Choice::capture(&tracker, &root).unwrap();
    let old = Choice::capture(&tracker, &root).unwrap();
    let unique = isolated_id(&view, &choice);
    let mark = protocol(
        &view,
        "Runtime.evaluate",
        json!({"expression":"document.forms[0].addEventListener('submit', event => { event.preventDefault(); globalThis.submitted = true; }); globalThis.fixturePage = true","returnByValue":true}),
    );
    assert_eq!(mark["result"]["value"], true);
    assert!(fill_fixture(&view, &tracker, choice, &unique));
    let check = protocol(
        &view,
        "Runtime.evaluate",
        json!({
            "expression":"!globalThis.submitted && !globalThis.fixtureIsolated && document.getElementById('control').contentDocument.querySelector('input').value === '' && document.querySelector('#login').value === 'fixture-user' && document.querySelector('#code').value === 'fixture-marker'",
            "returnByValue":true
        }),
    );
    assert_eq!(check["result"]["value"], true);
    load();
    assert!(!fill_fixture(&view, &tracker, old, &unique));
    let fresh = Choice::capture(&tracker, &tree(&view)).unwrap();
    let next = isolated_id(&view, &fresh);
    assert_ne!(next, unique);
    let hidden = protocol(
        &view,
        "Runtime.evaluate",
        json!({"expression":"document.querySelector('#code').hidden = true","returnByValue":true}),
    );
    assert_eq!(hidden["result"]["value"], true);
    assert!(!fill_fixture(&view, &tracker, fresh, &next));
    let untouched = protocol(
        &view,
        "Runtime.evaluate",
        json!({
            "expression":"document.querySelector('#login').value === '' && document.querySelector('#code').value === ''",
            "returnByValue":true
        }),
    );
    assert_eq!(untouched["result"]["value"], true);
}
