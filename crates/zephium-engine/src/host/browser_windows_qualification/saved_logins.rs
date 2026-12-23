//! The whole path of a saved password in an ordinary tab: the real engine
//! host and page, the desk, and a temporary vault. Only Windows Hello is
//! stood in for. Offline, on disposable profiles.
use super::{until, Host};
use crate::host::dispatch;
use crate::host::passwords::{
    FillOutcome, PasswordEvent, PasswordHost, PasswordTicket, SubmittedKind,
};
use crate::host::EngineHost;
use raw_window_handle::HasWindowHandle;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, WebResourceRequestedEventHandler};
use windows::core::{Interface, BOOL, HSTRING};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
use wry::WebViewExtWindows;
use zephium_core::blocker::{ContentPolicyGeneration, ContentRuleDigest, ContentRules};
use zephium_core::geometry::Rect;
use zephium_core::ids::{ItemId, ProfileId};
use zephium_core::ports::engine::{
    EngineEvent, NavigationRequestId, Partition, UserContent, UserContentGeneration,
};
use zephium_core::split::Pane;
use zephium_credentials::passwords::{
    PasswordDesk, PasswordStore, Place, SaveMode, SiteOrigin, StoreIdentity, VerifiedReveal,
};

const SITE: &str = "https://richfixture.localhost";
const NAME: &str = "invented@name.test";
const SECRET: &str = "invented secret one";
const LOGIN: &str = r#"<!doctype html><meta charset=utf-8><form method="get" action="/home"><input id="name"><input id="code" type="password"><button id="go">Sign in</button></form>"#;

/// What the desktop does with the same parts, on this one thread.
struct Vaults {
    desk: Mutex<PasswordDesk<ItemId, PasswordTicket>>,
    store: Mutex<PasswordStore>,
    heard: Mutex<Vec<(ItemId, &'static str)>>,
}

fn place(tab: ItemId) -> Place<ItemId> {
    Place {
        tab,
        scope: StoreIdentity::new("synthetic").unwrap(),
    }
}

impl PasswordHost for Vaults {
    fn event(&self, tab: ItemId, _: ProfileId, event: PasswordEvent) {
        let now = Instant::now();
        let mut desk = self.desk.lock().unwrap();
        let name = match event {
            PasswordEvent::Submitted {
                origin,
                kind,
                username,
                secret,
            } => {
                let origin = SiteOrigin::parse(&origin).unwrap();
                let change = kind == SubmittedKind::Changed;
                let sent = desk.submitted(place(tab), origin, username, secret, change, now);
                // As on the desktop, the vault answers without the desk held.
                drop(desk);
                if let Some(sent) = sent {
                    let id = sent.id;
                    let reviews = self.store.lock().unwrap().review_submission(sent).unwrap();
                    self.desk.lock().unwrap().reviewed(id, reviews);
                }
                "submitted"
            }
            PasswordEvent::Settled { origin } => {
                desk.settled(&place(tab), &SiteOrigin::parse(&origin).unwrap(), now);
                "settled"
            }
            PasswordEvent::Field(_) => "field",
            PasswordEvent::Asked { .. } => "asked",
            PasswordEvent::Left => {
                desk.left(&tab);
                "left"
            }
            PasswordEvent::Loaded { origin, asks } => {
                let origin = origin.as_deref().and_then(SiteOrigin::parse);
                desk.loaded(&place(tab), origin.as_ref(), asks, now);
                "loaded"
            }
            PasswordEvent::Closed => {
                desk.forget(&tab);
                "closed"
            }
        };
        self.heard.lock().unwrap().push((tab, name));
    }
}

fn on_host<R: 'static>(work: impl FnOnce(&mut EngineHost) -> R + 'static) -> R {
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    assert!(dispatch::try_with(move |host| {
        *out.borrow_mut() = Some(work(host));
    }));
    let value = result.borrow_mut().take().expect("a free host");
    value
}

type Task = Box<dyn FnOnce() + Send>;

struct Browser {
    tasks: mpsc::Receiver<Task>,
    events: Arc<Mutex<Vec<EngineEvent>>>,
    tokens: RefCell<Vec<Arc<AtomicBool>>>,
    vaults: Arc<Vaults>,
    _window: Host,
    _root: tempfile::TempDir,
}

impl Browser {
    fn new(vaults: Vaults) -> Self {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        let window = Host::new();
        unsafe {
            let _ = ShowWindow(window.0, SW_SHOWNOACTIVATE);
        }
        let root = tempfile::tempdir().unwrap();
        let (tx, tasks) = mpsc::channel::<Task>();
        let run: crate::MainThreadDispatch = Arc::new(move |task| tx.send(task).is_ok());
        let events = Arc::new(Mutex::new(Vec::new()));
        let recorded = events.clone();
        dispatch::install(
            window.window_handle().unwrap().as_raw(),
            root.path().join("engine"),
            run.clone(),
            UserContentGeneration::new(1).unwrap(),
            UserContent::default(),
            Arc::new(crate::NativeOpenAuthority {
                retirement: Default::default(),
                dispatch: run,
                fatal: Arc::new(|reason| panic!("{reason}")),
            }),
            Arc::new(move |event| recorded.lock().unwrap().push(event.event)),
            Arc::new(|reason| panic!("{reason}")),
        )
        .unwrap();
        let vaults = Arc::new(vaults);
        let owner = vaults.clone();
        on_host(move |host| host.set_password_host(owner));
        Self {
            tasks,
            events,
            tokens: RefCell::default(),
            vaults,
            _window: window,
            _root: root,
        }
    }

    /// Runs what the engine queued and answers what the shell would.
    fn turn(&self) {
        while let Ok(task) = self.tasks.try_recv() {
            task();
        }
        // Presenting reports events of its own, so the list must be free.
        let events = std::mem::take(&mut *self.events.lock().unwrap());
        for event in events {
            if let EngineEvent::PresentationPending { id, navigation, .. } = event {
                on_host(move |host| host.present_navigation(id, navigation));
            }
        }
    }

    #[track_caller]
    fn wait(&self, mut ready: impl FnMut() -> bool) {
        until(|| {
            self.turn();
            ready()
        });
    }

    fn pause(&self, millis: u64) {
        let end = Instant::now() + Duration::from_millis(millis);
        self.wait(|| Instant::now() >= end);
    }

    fn token(&self) -> Arc<AtomicBool> {
        let token = Arc::new(AtomicBool::new(true));
        self.tokens.borrow_mut().push(token.clone());
        token
    }

    fn tab(&self, partition: Partition) -> ItemId {
        let tab = ItemId::generate();
        let token = self.token();
        let profile = partition.profile();
        let area = Rect::new(0.0, 0.0, 700.0, 500.0);
        on_host(move |host| {
            if !host.has_applied_content_policy(profile) {
                host.install_content_rules(
                    profile,
                    ContentPolicyGeneration::new(1).unwrap(),
                    ContentRules::allow_all(ContentRuleDigest::from_bytes([0; 32])),
                );
            }
            host.create_view(tab, partition, "about:blank", area, token);
            assert!(host.views.contains_key(&tab));
        });
        self.pause(200);
        tab
    }

    fn show(&self, tab: ItemId) {
        let area = Rect::new(0.0, 0.0, 700.0, 500.0);
        on_host(move |host| {
            host.set_content(1, Some(Pane::leaf(tab)), Some(area), Some(tab), None);
        });
        self.pause(200);
    }

    fn core(&self, tab: ItemId) -> ICoreWebView2 {
        on_host(move |host| host.views[&tab].webview())
    }

    /// Answers the invented site inside this tab; nothing reaches a network.
    fn serve(&self, tab: ItemId) {
        let core = self.core(tab);
        let environment = on_host(move |host| host.views[&tab].environment());
        let mut registration = 0;
        unsafe {
            core.AddWebResourceRequestedFilter(
                &HSTRING::from(format!("{SITE}/*")),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )
            .unwrap();
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let args = args.unwrap();
                    let mut uri = windows::core::PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    let uri = webview2_com::take_pwstr(uri);
                    let body = if uri.starts_with(&format!("{SITE}/login")) {
                        LOGIN
                    } else {
                        "<!doctype html><h1>Signed in</h1>"
                    };
                    let response = environment.CreateWebResourceResponse(
                        &SHCreateMemStream(Some(body.as_bytes())).unwrap(),
                        200,
                        &HSTRING::from("OK"),
                        &HSTRING::from("Content-Type: text/html; charset=utf-8"),
                    )?;
                    args.SetResponse(&response)
                })),
                &mut registration,
            )
            .unwrap();
        }
    }

    fn heard(&self, tab: ItemId, what: &str) -> usize {
        let heard = self.vaults.heard.lock().unwrap();
        heard
            .iter()
            .filter(|(from, name)| *from == tab && *name == what)
            .count()
    }

    fn open(&self, tab: ItemId, path: &str) {
        let before = self.heard(tab, "loaded");
        let address = format!("{SITE}{path}");
        let token = self.tokens.borrow()[0].clone();
        on_host(move |host| host.navigate(tab, &address, NavigationRequestId(1), token));
        self.wait(|| self.heard(tab, "loaded") > before);
        // Chromium drops a press that comes before the page's first frame, and
        // the view's first empty page may finish late.
        self.wait(|| {
            self.eval(tab, "location.href + document.readyState") == format!("{SITE}{path}complete")
        });
        self.eval(tab, "requestAnimationFrame(() => requestAnimationFrame(() => document.documentElement.dataset.drawn = 1)), 1");
        self.wait(|| self.eval(tab, "document.documentElement.dataset.drawn ?? ''") == "1");
        self.pause(300);
    }

    fn cdp(&self, tab: ItemId, method: &str, parameters: Value) -> Value {
        let answer = Rc::new(RefCell::new(None));
        let told = answer.clone();
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, reply| {
                *told.borrow_mut() = Some(status.map(|()| reply));
                Ok(())
            }));
        unsafe {
            self.core(tab)
                .CallDevToolsProtocolMethod(
                    &HSTRING::from(method),
                    &HSTRING::from(parameters.to_string()),
                    &handler,
                )
                .unwrap();
        }
        self.wait(|| answer.borrow().is_some());
        let reply = answer.borrow_mut().take().unwrap().unwrap();
        serde_json::from_str(&reply).unwrap()
    }

    fn eval(&self, tab: ItemId, expression: &str) -> Value {
        let parameters = json!({ "expression": expression, "returnByValue": true });
        let reply = self.cdp(tab, "Runtime.evaluate", parameters);
        assert!(reply.get("exceptionDetails").is_none(), "{reply}");
        reply["result"]["value"].clone()
    }

    fn values(&self, tab: ItemId) -> Value {
        self.eval(tab, "[name.value ?? document.getElementById('name').value, document.getElementById('code').value]")
    }

    fn click(&self, tab: ItemId, id: &str) {
        let at = self.eval(
            tab,
            &format!("(() => {{ const b = document.getElementById('{id}').getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; }})()"),
        );
        for kind in ["mousePressed", "mouseReleased"] {
            self.cdp(
                tab,
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": at[0], "y": at[1], "button": "left", "clickCount": 1 }),
            );
        }
    }

    fn sign_in(&self, tab: ItemId, secret: &str) {
        for (id, text) in [("name", NAME), ("code", secret)] {
            self.click(tab, id);
            self.cdp(tab, "Input.insertText", json!({ "text": text }));
        }
        self.click(tab, "go");
    }

    fn find(&self, tab: ItemId) -> Option<PasswordTicket> {
        let found = Rc::new(RefCell::new(None));
        let told = found.clone();
        on_host(move |host| {
            host.find_password_form(tab, false, move |ticket| *told.borrow_mut() = Some(ticket));
        });
        self.wait(|| found.borrow().is_some());
        let ticket = found.borrow_mut().take().unwrap();
        ticket
    }

    /// The person's command, choice and approval, then `current`.
    fn fill(&self, tab: ItemId, current: bool) -> FillOutcome {
        let ticket = self.find(tab).expect("a form to fill");
        let now = Instant::now();
        let origin = SiteOrigin::parse(ticket.origin()).unwrap();
        let store = self.vaults.store.lock().unwrap();
        let accounts = store.fill_candidates(&origin).unwrap();
        let mut desk = self.vaults.desk.lock().unwrap();
        let id = desk
            .ask(place(tab), &origin, ticket, accounts, now)
            .unwrap();
        let revision = desk.choose(id, 0, now).unwrap();
        let permit = VerifiedReveal::approved_for_tests(revision);
        let approved = desk.approve(id, &place(tab), now).unwrap();
        let secret = store.reveal(&approved.key, permit).unwrap();
        drop((desk, store));
        let outcome = Rc::new(Cell::new(None));
        let told = outcome.clone();
        on_host(move |host| {
            host.fill_password(
                tab,
                approved.document,
                approved.key.username(),
                Some(secret),
                move || current,
                move |done| told.set(Some(done)),
            );
        });
        self.wait(|| outcome.get().is_some());
        outcome.get().unwrap()
    }

    /// (someone listens, WebView2 saves passwords, WebView2 fills forms)
    fn keeps(&self, tab: ItemId) -> (bool, bool, bool) {
        let listens = on_host(move |host| host.views[&tab].passwords.is_some());
        let settings = unsafe { self.core(tab).Settings() }
            .unwrap()
            .cast::<ICoreWebView2Settings4>()
            .unwrap();
        let (mut saves, mut fills) = (BOOL::default(), BOOL::default());
        unsafe {
            settings.IsPasswordAutosaveEnabled(&mut saves).unwrap();
            settings.IsGeneralAutofillEnabled(&mut fills).unwrap();
        }
        (listens, saves.as_bool(), fills.as_bool())
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        on_host(|host| host.begin_content_policy_shutdown());
        let (tx, rx) = mpsc::channel();
        dispatch::shutdown(Box::new(move |clean| {
            let _ = tx.send(clean);
        }));
        let end = Instant::now() + Duration::from_secs(8);
        while rx.try_recv().is_err() && Instant::now() < end {
            let turn = Instant::now() + Duration::from_millis(20);
            until(|| {
                while let Ok(task) = self.tasks.try_recv() {
                    task();
                }
                Instant::now() >= turn
            });
        }
        dispatch::make_unavailable_for_test();
    }
}

fn browser(folder: &tempfile::TempDir) -> Browser {
    let path = folder.path().join("vault.sqlite");
    let scope = StoreIdentity::new("synthetic").unwrap();
    Browser::new(Vaults {
        desk: Mutex::default(),
        store: Mutex::new(PasswordStore::open(&path, scope).unwrap()),
        heard: Mutex::default(),
    })
}

#[test]
#[ignore = "requires installed WebView2; offline pages on disposable profiles"]
fn native_saved_login_goes_from_page_to_vault_and_back() {
    let folder = tempfile::tempdir().unwrap();
    let profile = ProfileId::generate();
    let browser = browser(&folder);
    let tab = browser.tab(Partition::Persistent(profile));
    browser.serve(tab);
    browser.show(tab);

    browser.open(tab, "/login");
    let before = browser.heard(tab, "loaded");
    browser.sign_in(tab, SECRET);
    browser.wait(|| browser.heard(tab, "loaded") > before);
    let review = {
        let mut desk = browser.vaults.desk.lock().unwrap();
        let (id, reviews) = desk.offer(&place(tab), Instant::now()).expect("an offer");
        assert_eq!(reviews[0].key().username(), NAME);
        assert_eq!(reviews[0].mode(), SaveMode::Add);
        desk.confirm(id, 0, &place(tab), Instant::now()).unwrap()
    };
    let mut store = browser.vaults.store.lock().unwrap();
    assert!(
        store.list("").unwrap().is_empty(),
        "only on the person's yes"
    );
    store.confirm_save(review).unwrap();
    drop(store);

    browser.open(tab, "/login");
    assert_eq!(browser.values(tab), json!(["", ""]), "nothing by itself");
    assert_eq!(browser.fill(tab, false), FillOutcome::Changed);
    assert_eq!(browser.values(tab), json!(["", ""]), "the place changed");
    assert_eq!(browser.fill(tab, true), FillOutcome::Filled);
    assert_eq!(browser.values(tab), json!([NAME, SECRET]));
    assert_eq!(browser.heard(tab, "submitted"), 1, "filling sends nothing");

    // The same password again is no question.
    browser.click(tab, "go");
    browser.wait(|| browser.heard(tab, "submitted") == 2);
    browser.pause(1500);
    let nothing = |browser: &Browser| {
        let mut desk = browser.vaults.desk.lock().unwrap();
        desk.offer(&place(tab), Instant::now()).is_none()
    };
    assert!(nothing(&browser));

    // Asleep, the document keeps nothing and says nothing; awake, it does.
    browser.open(tab, "/login");
    on_host(move |host| host.views[&tab].passwords.as_ref().unwrap().sleep());
    browser.pause(300);
    browser.sign_in(tab, "typed while asleep");
    browser.pause(1500);
    assert_eq!(browser.heard(tab, "submitted"), 2);
    assert!(nothing(&browser));
    browser.open(tab, "/login");
    on_host(move |host| {
        let passwords = host.views[&tab].passwords.as_ref().unwrap();
        passwords.sleep();
        passwords.wake();
    });
    browser.pause(300);
    browser.sign_in(tab, "typed once awake");
    browser.wait(|| browser.heard(tab, "submitted") == 3);

    // A closed tab takes its form along.
    browser.open(tab, "/login");
    let ticket = browser.find(tab).unwrap();
    on_host(move |host| host.close(tab));
    browser.pause(300);
    assert_eq!(browser.heard(tab, "closed"), 3);
    let outcome = Rc::new(Cell::new(None));
    let told = outcome.clone();
    on_host(move |host| {
        let secret = Some(zeroize::Zeroizing::new("unused".to_owned()));
        host.fill_password(
            tab,
            ticket,
            "",
            secret,
            || true,
            move |done| told.set(Some(done)),
        );
    });
    assert_eq!(outcome.get(), Some(FillOutcome::Changed));
}

#[test]
#[ignore = "requires installed WebView2; blank pages on disposable profiles"]
fn native_only_ordinary_tabs_have_saved_logins_and_webview2_saves_none() {
    let folder = tempfile::tempdir().unwrap();
    let [rich, private, other] = std::array::from_fn(|_| ProfileId::generate());
    let browser = browser(&folder);
    let ordinary = browser.tab(Partition::Persistent(rich));
    let another = browser.tab(Partition::Persistent(other));
    let secret = browser.tab(Partition::Ephemeral(private));
    assert_eq!(browser.keeps(ordinary), (true, false, true));
    assert_eq!(browser.keeps(another), (true, false, true));
    assert_eq!(browser.keeps(secret), (false, false, false));
    assert!(browser.find(secret).is_none());

    // WebView2 answers from each page's own copy of the switch, so every
    // page of a profile has to be built with it off, a second one too.
    let second = browser.tab(Partition::Persistent(rich));
    assert_eq!(browser.keeps(second), (true, false, true));
    for tab in [ordinary, second] {
        let core = browser.core(tab).cast::<ICoreWebView2_13>().unwrap();
        let profile = unsafe { core.Profile() }.unwrap();
        let profile = profile.cast::<ICoreWebView2Profile6>().unwrap();
        let mut saves = BOOL::default();
        unsafe { profile.IsPasswordAutosaveEnabled(&mut saves) }.unwrap();
        assert!(!saves.as_bool(), "the profile's own switch");
    }
}

/// Hovers the way a mouse does before it presses.
fn hover(browser: &Browser, tab: ItemId, id: &str) {
    let at = browser.eval(
        tab,
        &format!("(() => {{ const b = document.getElementById('{id}').getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; }})()"),
    );
    browser.cdp(
        tab,
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseMoved", "x": at[0], "y": at[1] }),
    );
    browser.pause(300);
}

#[test]
#[ignore = "requires installed WebView2; offline pages on disposable profiles"]
fn native_earlier_entries_stay_away_only_from_a_saved_sites_login_fields() {
    let folder = tempfile::tempdir().unwrap();
    let profile = ProfileId::generate();
    let browser = browser(&folder);
    let tab = browser.tab(Partition::Persistent(profile));
    browser.serve(tab);
    browser.show(tab);
    browser.open(tab, "/login");
    browser.eval(
        tab,
        "document.body.insertAdjacentHTML('beforeend', '<form><input id=\"street\" name=\"street\"><input id=\"town\" name=\"town\"></form>')",
    );
    let fills = || browser.keeps(tab).2;
    let says = |origin: &str, saved: bool| {
        let origin = origin.to_owned();
        on_host(move |host| host.password_site_saved(tab, &origin, saved));
    };

    // Nothing is known of the site yet, so it is asked about and left alone.
    hover(&browser, tab, "name");
    assert_eq!(browser.heard(tab, "asked"), 1);
    assert!(fills());
    says(SITE, false);
    assert!(fills(), "no login saved here");
    says("https://elsewhere.test", true);
    assert!(fills(), "another site's answer");
    says(SITE, true);
    assert!(!fills());
    hover(&browser, tab, "street");
    assert!(fills(), "an ordinary field keeps its earlier entries");
    hover(&browser, tab, "code");
    assert!(!fills());
    assert_eq!(browser.heard(tab, "asked"), 1);
    // By keyboard, with the mouse left where it was.
    browser.eval(tab, "document.getElementById('street').focus()");
    browser.pause(300);
    assert!(fills());
    browser.eval(tab, "document.getElementById('name').focus()");
    browser.pause(300);
    assert!(!fills());

    browser.open(tab, "/home");
    assert!(fills(), "another document starts as always");
    says(SITE, true);
    assert!(fills());

    browser.open(tab, "/login");
    hover(&browser, tab, "name");
    says(SITE, true);
    assert!(!fills());
    on_host(move |host| host.views[&tab].passwords.as_ref().unwrap().sleep());
    assert!(fills());
}

#[test]
#[ignore = "requires installed WebView2; offline pages on disposable profiles"]
fn native_earlier_entries_come_back_for_the_other_tabs() {
    let folder = tempfile::tempdir().unwrap();
    let profile = ProfileId::generate();
    let browser = browser(&folder);
    let tab = browser.tab(Partition::Persistent(profile));
    let other = browser.tab(Partition::Persistent(profile));
    browser.serve(tab);
    browser.show(tab);
    browser.open(tab, "/login");
    // One switch for both: what the other tab says is what it does.
    let fills = || {
        browser.pause(300);
        browser.keeps(other).2
    };
    let off = |when: &str| {
        hover(&browser, tab, "go");
        hover(&browser, tab, "name");
        on_host(move |host| host.password_site_saved(tab, SITE, true));
        assert!(!fills(), "{when}");
    };

    off("at first");
    browser.show(other);
    assert!(fills(), "the person went to the other tab");

    browser.show(tab);
    off("back in the tab");
    browser.cdp(
        tab,
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseMoved", "x": -20, "y": -20 }),
    );
    browser.pause(300);
    assert!(fills(), "the mouse went to the page beside this one");

    off("back from there");
    on_host(move |host| {
        let _ = host.views[&tab].focus();
    });
    browser.pause(500);
    browser.eval(tab, "document.getElementById('name').focus()");
    assert!(!fills(), "the keyboard is in the login field");
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(browser._window.0)) }
        .unwrap();
    assert!(fills(), "the keyboard left the page");
    off("and again");
    on_host(move |host| host.close(tab));
    assert!(fills(), "the tab closed at a login field");
}
