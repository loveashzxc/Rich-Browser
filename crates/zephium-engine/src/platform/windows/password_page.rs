//! The only way a saved password reaches a page, or a typed one leaves it.
//!
//! One isolated world of the main document holds a small script of ours. The
//! browser reaches it through `Page.createIsolatedWorld`, `Runtime.evaluate`
//! and `Runtime.callFunctionOn` alone. No protocol domain is enabled, no
//! binding is added and nothing is injected into frames, so a page cannot tell
//! that anything listens. This is not the user-script transport `cdp` gates:
//! it runs one fixed script and takes no source, selector or address.
//!
//! What binds a call to a document is the remote object of that world. It
//! names the isolate and the context, dies with the document, and cannot be
//! resolved in any other. Every step also proves the native navigation epoch
//! and the frame's loader, before and after.
//!
//! The page is untrusted. What it reports is bounded, names no site of its
//! own, and only ever becomes a question to the person.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use windows_core::PCWSTR;
use zeroize::Zeroizing;

use crate::navigation_epoch::{NavigationEpoch, NavigationEpochTracker};

const SCRIPT: &str = include_str!("password_page/page.js");
const WORLD: &str = "rich-passwords";
const MAX_LOGIN_BYTES: usize = 512;
const MAX_SECRET_BYTES: usize = 2048;
/// Six bytes per character at most, with room for the envelope.
const MAX_REPLY_BYTES: usize = 32 * 1024;
/// A frame tree lists every frame's address.
const MAX_TREE_BYTES: usize = 4 * 1024 * 1024;
/// A document that reports more than this is not a person signing in.
const MAX_REPORTS: u32 = 32;
/// Presses, arrows and leaves. A person at one document stays far below it.
const MAX_FIELD_REPORTS: u32 = 2048;
/// Longer than Windows Hello may take, and no longer than that needs.
const TICKET_LIFE: Duration = Duration::from_secs(150);

/// What one form of the page can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillShape {
    /// The first page of a two-step sign-in. The password stays sealed.
    Login,
    /// The second page of one.
    Password,
    Both,
    /// Registration: a password the browser made up, and nothing else.
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillOutcome {
    Filled,
    /// The tab, document or form is not the one the person chose for.
    Changed,
    /// The fields cannot hold this login.
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmittedKind {
    /// A login without its password yet.
    Step,
    Login,
    /// Registration: the page asked for a new password.
    New,
    Changed,
}

/// Something a person submitted, attributed to the document it was typed in.
/// Deliberately without `Debug`.
pub(crate) enum PageReport {
    Submitted {
        origin: String,
        kind: SubmittedKind,
        username: String,
        /// Empty only for [`SubmittedKind::Step`].
        secret: Zeroizing<String>,
    },
    /// The submitted form left the page, which stayed.
    Settled {
        origin: String,
    },
    Field(FieldReport),
}

/// What a person did at a field that takes a login or a new password.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FieldReport {
    /// They pressed it. Where it is comes from the page, in parts of its own
    /// area from 0 to 1: left, top, right, bottom.
    Pressed { at: [f64; 4], fresh: bool },
    /// They pressed an arrow there, to go into what hangs under it.
    Enter { last: bool },
    /// They typed, scrolled or went elsewhere, or the field did.
    Left,
    /// They are, or are no longer, about to use a field for a saved login.
    Near(bool),
}

/// One document's form, chosen when the person asked to fill it. Used once.
pub(crate) struct FillTicket {
    document: Document,
    object: String,
    token: u32,
    shape: FillShape,
    taken: Instant,
}

impl FillTicket {
    /// The exact HTTPS origin whose accounts may be shown.
    pub(crate) fn origin(&self) -> &str {
        &self.document.origin
    }

    pub(crate) fn shape(&self) -> FillShape {
        self.shape
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Document {
    epoch: NavigationEpoch,
    origin: String,
    frame: String,
    loader: String,
}

struct Session {
    document: Document,
    object: String,
    reports: u32,
    fields: u32,
}

/// Belongs to one physical view and is revoked with it.
pub(crate) struct PasswordPage {
    core: ICoreWebView2,
    tracker: NavigationEpochTracker,
    session: RefCell<Option<Session>>,
    alive: Cell<bool>,
    report: Box<dyn Fn(PageReport)>,
}

impl Drop for PasswordPage {
    fn drop(&mut self) {
        self.revoke();
    }
}

impl PasswordPage {
    pub(crate) fn new(
        core: ICoreWebView2,
        tracker: NavigationEpochTracker,
        report: impl Fn(PageReport) + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            core,
            tracker,
            session: RefCell::new(None),
            alive: Cell::new(true),
            report: Box::new(report),
        })
    }

    /// The view closes, sleeps or changes hands. Every ticket dies with it.
    pub(crate) fn revoke(&self) {
        self.alive.set(false);
        self.pause();
    }

    /// Stops listening until the next [`Self::attach`].
    pub(crate) fn pause(&self) {
        // The document may stay on screen without its listener.
        let session = self.session.take();
        if let Some(session) = session {
            self.ask(&session.object, "function () { this.stop(); }", |_| {});
        }
    }

    /// Whether a ticket's document is still the one on screen. This is the
    /// native half; the page's half is checked by the fill itself.
    pub(crate) fn admits(&self, ticket: &FillTicket) -> bool {
        self.alive.get()
            && ticket.taken.elapsed() <= TICKET_LIFE
            && self.on_screen(&ticket.document)
    }

    fn on_screen(&self, document: &Document) -> bool {
        self.address()
            .is_some_and(|(epoch, origin)| epoch == document.epoch && origin == document.origin)
    }

    /// The committed document's epoch and its exact HTTPS origin.
    pub(crate) fn address(&self) -> Option<(NavigationEpoch, String)> {
        let (epoch, target) = self.tracker.committed_snapshot()?;
        if self.tracker.document_replaced(epoch) {
            return None;
        }
        Some((epoch, https_origin(&target)?))
    }

    /// Starts listening in the committed document. Repeating it is harmless.
    pub(crate) fn attach(self: &Rc<Self>) {
        self.open(|_| {});
    }

    /// Runs `then` with the current document's session, opening it if needed.
    fn open(self: &Rc<Self>, then: impl FnOnce(bool) + 'static) {
        let Some((epoch, origin)) = self.address().filter(|_| self.alive.get()) else {
            return then(false);
        };
        if self
            .session
            .borrow()
            .as_ref()
            .is_some_and(|session| session.document.epoch == epoch)
        {
            return then(true);
        }
        let page = self.clone();
        self.document(epoch, origin, move |document| {
            let Some(document) = document else {
                return then(false);
            };
            let world = json!({ "frameId": document.frame, "worldName": WORLD });
            let next = page.clone();
            page.call("Page.createIsolatedWorld", &world, move |reply| {
                let context = reply
                    .and_then(|reply| parse(&reply, MAX_REPLY_BYTES))
                    .and_then(|value| value.get("executionContextId")?.as_i64())
                    .filter(|id| *id > 0);
                let Some(context) = context.filter(|_| next.on_screen(&document)) else {
                    return then(false);
                };
                let script = json!({
                    "expression": format!("{SCRIPT}({})", json!(document.origin)),
                    "contextId": context,
                });
                let last = next.clone();
                next.call("Runtime.evaluate", &script, move |reply| {
                    let object = reply
                        .and_then(|reply| parse(&reply, MAX_REPLY_BYTES))
                        .as_ref()
                        .and_then(remote_object);
                    let Some(object) = object else {
                        return then(false);
                    };
                    // A context number alone could belong to a document that
                    // replaced this one in between. The object cannot.
                    let page = last.clone();
                    let (epoch, origin) = (document.epoch, document.origin.clone());
                    last.document(epoch, origin, move |again| {
                        if again.as_ref() != Some(&document) || !page.alive.get() {
                            return then(false);
                        }
                        let fresh = page
                            .session
                            .borrow()
                            .as_ref()
                            .is_none_or(|session| session.document != document);
                        if fresh {
                            page.session.replace(Some(Session {
                                document,
                                object,
                                reports: 0,
                                fields: 0,
                            }));
                            page.listen();
                        }
                        then(true);
                    });
                });
            });
        });
    }

    /// Reads the main frame and proves it shows `epoch` at `origin`.
    fn document(
        self: &Rc<Self>,
        epoch: NavigationEpoch,
        origin: String,
        then: impl FnOnce(Option<Document>) + 'static,
    ) {
        let page = self.clone();
        self.call("Page.getFrameTree", &json!({}), move |reply| {
            let document = reply
                .and_then(|reply| parse(&reply, MAX_TREE_BYTES))
                .as_ref()
                .and_then(|tree| main_frame(tree, epoch, &origin))
                .filter(|document| page.on_screen(document));
            then(document);
        });
    }

    /// The open document and its world. Never keeps the session borrowed: any
    /// callback may revoke this page.
    fn opened(&self) -> Option<(Document, String)> {
        let session = self.session.borrow();
        let session = session.as_ref()?;
        Some((session.document.clone(), session.object.clone()))
    }

    fn ask(
        &self,
        object: &str,
        function: &str,
        done: impl FnOnce(Option<Zeroizing<String>>) + 'static,
    ) {
        let question = json!({
            "objectId": object,
            "functionDeclaration": function,
            "awaitPromise": true,
            "returnByValue": true,
        });
        self.call("Runtime.callFunctionOn", &question, done);
    }

    /// The site on screen and whether it asks for a password anywhere, once
    /// the page had a moment to draw itself. `None` when it could not be
    /// asked, which proves nothing. Another document answers for itself, so
    /// `then` is dropped when one takes over meanwhile.
    pub(crate) fn asks(self: &Rc<Self>, then: impl FnOnce(Option<String>, Option<bool>) + 'static) {
        let Some(epoch) = self.tracker.current_committed() else {
            return;
        };
        let page = self.clone();
        self.open(move |ready| {
            let tracker = page.tracker.clone();
            let origin = page.address().map(|(_, origin)| origin);
            let answer = move |asks| {
                if tracker.current_committed() == Some(epoch) {
                    then(origin, asks);
                }
            };
            let Some((_, object)) = page.opened().filter(|_| ready) else {
                return answer(None);
            };
            page.ask(
                &object,
                "function () { return this.asks(); }",
                move |reply| {
                    answer(reply.and_then(|reply| returned(&reply)?.as_bool()));
                },
            );
        });
    }

    /// Keeps one question open: what was submitted next? Its answer is bound
    /// to the document it was asked in, even when that document is leaving.
    fn listen(self: &Rc<Self>) {
        let Some((document, object)) = self.opened() else {
            return;
        };
        let page = Rc::downgrade(self);
        let world = object.clone();
        self.ask(
            &world,
            "function () { return this.next(); }",
            move |reply| {
                let Some(page) = page.upgrade().filter(|page| page.alive.get()) else {
                    return;
                };
                // A superseded or failed question ends here; another one is open,
                // or the document is gone. A report we cannot use only counts.
                let Some(answer) = reply.and_then(|reply| returned(&reply)) else {
                    return;
                };
                if answer.is_null() {
                    return;
                }
                let field = at_field(&answer);
                let report = match field {
                    // Unlike a sign-in, this means nothing once its document
                    // is gone.
                    Some(field) => page
                        .on_screen(&document)
                        .then_some(PageReport::Field(field)),
                    None => submitted(answer, &document.origin),
                };
                let more = page.session.borrow_mut().as_mut().is_some_and(|session| {
                    if field.is_some() {
                        session.fields += 1;
                    } else {
                        session.reports += 1;
                    }
                    session.object == object
                        && session.reports < MAX_REPORTS
                        && session.fields < MAX_FIELD_REPORTS
                });
                if let Some(report) = report {
                    (page.report)(report);
                }
                if more {
                    page.listen();
                }
            },
        );
    }

    /// Finds the form a person means, or with `fresh` the empty fields for a
    /// new password. Their command comes first, always.
    pub(crate) fn look(
        self: &Rc<Self>,
        fresh: bool,
        then: impl FnOnce(Option<FillTicket>) + 'static,
    ) {
        let page = self.clone();
        self.open(move |ready| {
            let Some((document, object)) = page.opened().filter(|_| ready) else {
                return then(None);
            };
            let next = page.clone();
            let world = object.clone();
            page.ask(
                &world,
                if fresh {
                    "function () { return this.lookNew(); }"
                } else {
                    "function () { return this.look(); }"
                },
                move |reply| {
                    let found = reply.and_then(|reply| looked(&reply));
                    let found = found.filter(|(shape, _)| (*shape == FillShape::New) == fresh);
                    then(found.and_then(|(shape, token)| {
                        let ticket = FillTicket {
                            document,
                            object,
                            token,
                            shape,
                            taken: Instant::now(),
                        };
                        next.admits(&ticket).then_some(ticket)
                    }));
                },
            );
        });
    }

    /// Fills what the ticket names. `current` is the caller's own proof that
    /// the tab, window and profile are still the person's choice; it is asked
    /// again right before the secret leaves.
    pub(crate) fn fill(
        self: &Rc<Self>,
        ticket: FillTicket,
        username: &str,
        secret: Option<Zeroizing<String>>,
        current: impl Fn() -> bool + 'static,
        then: impl FnOnce(FillOutcome) + 'static,
    ) {
        if username.len() > MAX_LOGIN_BYTES
            || secret
                .as_ref()
                .is_some_and(|secret| secret.is_empty() || secret.len() > MAX_SECRET_BYTES)
            || secret.is_some() == (ticket.shape == FillShape::Login)
        {
            return then(FillOutcome::Refused);
        }
        if !self.admits(&ticket) || !current() {
            return then(FillOutcome::Changed);
        }
        let username = username.to_owned();
        let page = self.clone();
        let (epoch, origin) = (ticket.document.epoch, ticket.document.origin.clone());
        self.document(epoch, origin, move |document| {
            if document.as_ref() != Some(&ticket.document) || !page.admits(&ticket) || !current() {
                return then(FillOutcome::Changed);
            }
            let Some(text) = fill_request(
                &ticket,
                &username,
                secret.as_ref().map(|text| text.as_str()),
            ) else {
                return then(FillOutcome::Refused);
            };
            page.send("Runtime.callFunctionOn", &text, move |reply| {
                let outcome = reply.and_then(|reply| filled(&reply));
                then(outcome.unwrap_or(FillOutcome::Changed));
            });
        });
    }

    fn call(
        &self,
        method: &str,
        parameters: &Value,
        done: impl FnOnce(Option<Zeroizing<String>>) + 'static,
    ) {
        self.send(method, &parameters.to_string(), done);
    }

    fn send(
        &self,
        method: &str,
        parameters: &str,
        done: impl FnOnce(Option<Zeroizing<String>>) + 'static,
    ) {
        let done = Rc::new(Cell::new(Some(done)));
        let answer = done.clone();
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, reply| {
                let reply = Zeroizing::new(reply);
                if let Some(done) = answer.take() {
                    done(status.is_ok().then_some(reply));
                }
                Ok(())
            }));
        let method: Vec<u16> = method.encode_utf16().chain([0]).collect();
        let mut wide = Zeroizing::new(Vec::with_capacity(parameters.len() + 1));
        wide.extend(parameters.encode_utf16().chain([0]));
        // SAFETY: the STA-owned core copies both terminated buffers before it
        // returns; COM keeps the handler until it has answered.
        let sent = unsafe {
            self.core.CallDevToolsProtocolMethod(
                PCWSTR(method.as_ptr()),
                PCWSTR(wide.as_ptr()),
                &handler,
            )
        };
        if sent.is_err() {
            if let Some(done) = done.take() {
                done(None);
            }
        }
    }
}

/// Written into one buffer with room for the worst escaping, so the secret is
/// never left behind by a growing one.
fn fill_request(
    ticket: &FillTicket,
    username: &str,
    secret: Option<&str>,
) -> Option<Zeroizing<String>> {
    use std::io::Write;
    let mut text = Zeroizing::new(Vec::with_capacity(MAX_REPLY_BYTES));
    let out = &mut *text;
    let function = "function (token, username, secret) \
        { return this.fill(token, username, secret); }";
    write!(
        out,
        r#"{{"objectId":{},"functionDeclaration":{},"returnByValue":true,"arguments":[{{"value":{}}},{{"value":"#,
        json!(ticket.object),
        json!(function),
        ticket.token
    )
    .ok()?;
    serde_json::to_writer(&mut *out, username).ok()?;
    out.extend_from_slice(br#"},{"value":"#);
    serde_json::to_writer(&mut *out, &secret).ok()?;
    out.extend_from_slice(b"}]}");
    // The same allocation, now known to be text.
    String::from_utf8(std::mem::take(out))
        .ok()
        .map(Zeroizing::new)
}

/// `None` for anything but a plain HTTPS address.
pub(crate) fn https_origin(address: &str) -> Option<String> {
    let address = url::Url::parse(address).ok()?;
    (address.scheme() == "https" && address.host_str().is_some())
        .then(|| address.origin().ascii_serialization())
}

fn parse(reply: &str, limit: usize) -> Option<Value> {
    if reply.len() > limit {
        return None;
    }
    let value: Value = serde_json::from_str(reply).ok()?;
    value.get("exceptionDetails").is_none().then_some(value)
}

fn identifier(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control))
}

fn main_frame(tree: &Value, epoch: NavigationEpoch, origin: &str) -> Option<Document> {
    let frame = tree.pointer("/frameTree/frame")?;
    if frame.get("parentId").is_some()
        || https_origin(frame.get("url")?.as_str()?).as_deref() != Some(origin)
    {
        return None;
    }
    Some(Document {
        epoch,
        origin: origin.to_owned(),
        frame: identifier(frame.get("id")?)?.to_owned(),
        loader: identifier(frame.get("loaderId")?)?.to_owned(),
    })
}

fn remote_object(reply: &Value) -> Option<String> {
    let result = reply.get("result")?;
    (result.get("type")?.as_str()? == "object")
        .then(|| identifier(result.get("objectId")?).map(str::to_owned))
        .flatten()
}

fn returned(reply: &str) -> Option<Value> {
    let mut reply = parse(reply, MAX_REPLY_BYTES)?;
    Some(reply.pointer_mut("/result/value")?.take())
}

fn filled(reply: &str) -> Option<FillOutcome> {
    match returned(reply)?.as_str()? {
        "filled" => Some(FillOutcome::Filled),
        "refused" => Some(FillOutcome::Refused),
        _ => None,
    }
}

fn looked(reply: &str) -> Option<(FillShape, u32)> {
    let look = returned(reply)?;
    let shape = match look.get("kind")?.as_str()? {
        "login" => FillShape::Login,
        "password" => FillShape::Password,
        "both" => FillShape::Both,
        "new" => FillShape::New,
        _ => return None,
    };
    Some((shape, u32::try_from(look.get("token")?.as_u64()?).ok()?))
}

fn at_field(report: &Value) -> Option<FieldReport> {
    match report.get("kind")?.as_str()? {
        "field" => {
            let sides = report.get("box")?.as_array()?;
            let mut at = [0.0; 4];
            if sides.len() != at.len() {
                return None;
            }
            for (side, value) in at.iter_mut().zip(sides) {
                *side = value
                    .as_f64()
                    .filter(|side| side.is_finite())?
                    .clamp(0.0, 1.0);
            }
            // Nothing of it is on the page's own area.
            (at[0] < at[2] && at[1] < at[3]).then_some(FieldReport::Pressed {
                at,
                fresh: report.get("fresh")?.as_bool()?,
            })
        }
        "enter" => Some(FieldReport::Enter {
            last: report.get("last")?.as_bool()?,
        }),
        "left" => Some(FieldReport::Left),
        "near" => Some(FieldReport::Near(report.get("near")?.as_bool()?)),
        _ => None,
    }
}

fn submitted(mut report: Value, origin: &str) -> Option<PageReport> {
    let mut field = |name: &str| match report.get_mut(name)?.take() {
        Value::String(text) => Some(Zeroizing::new(text)),
        _ => None,
    };
    let (kind, username, secret) = (field("kind")?, field("username")?, field("secret")?);
    let origin = origin.to_owned();
    let kind = match kind.as_str() {
        "settled" => return Some(PageReport::Settled { origin }),
        "step" => SubmittedKind::Step,
        "login" => SubmittedKind::Login,
        "new" => SubmittedKind::New,
        "changed" => SubmittedKind::Changed,
        _ => return None,
    };
    let sound = |text: &str, limit| text.len() <= limit && !text.chars().any(char::is_control);
    if !sound(&username, MAX_LOGIN_BYTES)
        || !sound(&secret, MAX_SECRET_BYTES)
        || secret.is_empty() != (kind == SubmittedKind::Step)
    {
        return None;
    }
    Some(PageReport::Submitted {
        origin,
        kind,
        username: username.to_string(),
        secret,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_https_address_has_an_origin() {
        assert_eq!(
            https_origin("https://Example.test:443/a?b#c").as_deref(),
            Some("https://example.test")
        );
        assert_eq!(
            https_origin("https://example.test:8443/").as_deref(),
            Some("https://example.test:8443")
        );
        for refused in [
            "http://example.test/",
            "about:blank",
            "file:///C:/login.html",
            "blob:https://example.test/1",
            "view-source:https://example.test/",
            "not an address",
        ] {
            assert_eq!(https_origin(refused), None, "{refused}");
        }
    }

    #[test]
    fn only_the_exact_main_frame_names_a_document() {
        let tracker = NavigationEpochTracker::new();
        let epoch = tracker.begin("https://a.test/").unwrap();
        let tree = |frame: Value| json!({ "frameTree": { "frame": frame } });
        let good = json!({ "id": "F", "loaderId": "L", "url": "https://a.test/login" });
        assert!(main_frame(&tree(good.clone()), epoch, "https://a.test").is_some());
        assert!(main_frame(&tree(good.clone()), epoch, "https://b.test").is_none());
        for (field, value) in [
            ("parentId", json!("P")),
            ("id", json!("")),
            ("loaderId", json!(7)),
            ("url", json!("http://a.test/login")),
        ] {
            let mut frame = good.clone();
            frame[field] = value;
            assert!(main_frame(&tree(frame), epoch, "https://a.test").is_none());
        }
    }

    #[test]
    fn a_report_is_bounded_and_keeps_the_native_origin() {
        let one = |kind: &str, username: &str, secret: &str| {
            submitted(
                json!({ "kind": kind, "username": username, "secret": secret }),
                "https://a.test",
            )
        };
        assert!(matches!(
            one("login", "ann", "invented"),
            Some(PageReport::Submitted { origin, kind: SubmittedKind::Login, username, secret })
                if origin == "https://a.test" && username == "ann" && *secret == "invented"
        ));
        assert!(matches!(
            one("settled", "", ""),
            Some(PageReport::Settled { .. })
        ));
        assert!(one("step", "ann", "").is_some());
        for (kind, username, secret) in [
            ("step", "ann", "invented"),
            ("login", "ann", ""),
            ("other", "ann", "invented"),
            ("login", "an\nn", "invented"),
            ("login", "ann", "in\u{0}vented"),
        ] {
            assert!(one(kind, username, secret).is_none());
        }
        assert!(one("login", &"a".repeat(513), "invented").is_none());
        assert!(one("login", "ann", &"é".repeat(1025)).is_none());
        for value in [
            json!(null),
            json!("login"),
            json!({ "kind": "login", "username": 1, "secret": "x" }),
        ] {
            assert!(submitted(value, "https://a.test").is_none());
        }
        let thrown = json!({
            "result": { "value": { "kind": "login", "username": "ann", "secret": "x" } },
            "exceptionDetails": { "text": "Uncaught" },
        });
        assert!(returned(&thrown.to_string()).is_none());
        assert!(returned(&" ".repeat(MAX_REPLY_BYTES + 1)).is_none());
    }

    #[test]
    fn a_field_never_reaches_past_the_page_it_is_on() {
        let field = |at: Value| at_field(&json!({ "kind": "field", "box": at, "fresh": false }));
        assert_eq!(
            field(json!([0.25, 0.5, 0.75, 0.625])),
            Some(FieldReport::Pressed {
                at: [0.25, 0.5, 0.75, 0.625],
                fresh: false
            })
        );
        assert_eq!(
            field(json!([-9e99, -4, 7, 9e99])),
            Some(FieldReport::Pressed {
                at: [0.0, 0.0, 1.0, 1.0],
                fresh: false
            })
        );
        for refused in [
            json!([1.5, 0.1, 2, 0.2]),
            json!([0.1, -2, 0.2, -1]),
            json!([0.2, 0.1, 0.1, 0.2]),
            json!([0.1, 0.1, 0.1, 0.2]),
            json!([0.1, 0.1, 0.2]),
            json!([0.1, 0.1, 0.2, 0.2, 0.3]),
            json!([0.1, null, 0.2, 0.2]),
            json!(["0", 0, 1, 1]),
            json!({}),
        ] {
            assert_eq!(field(refused.clone()), None, "{refused}");
        }
        for refused in [
            json!({ "kind": "field", "box": [0, 0, 1, 1] }),
            json!({ "kind": "enter" }),
            json!({ "kind": "enter", "last": 1 }),
            json!({ "kind": "other" }),
        ] {
            assert_eq!(at_field(&refused), None, "{refused}");
        }
    }

    #[test]
    fn a_fill_passes_text_as_arguments_and_never_outgrows_its_buffer() {
        let tracker = NavigationEpochTracker::new();
        let ticket = FillTicket {
            document: Document {
                epoch: tracker.begin("https://a.test/").unwrap(),
                origin: "https://a.test".into(),
                frame: "F".into(),
                loader: "L".into(),
            },
            object: "o".repeat(256),
            token: u32::MAX,
            shape: FillShape::Both,
            taken: Instant::now(),
        };
        let hostile = "\"}]});alert(1)//\u{2028}é";
        let text = fill_request(&ticket, hostile, None).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["arguments"][1]["value"], hostile);
        assert_eq!(value["arguments"][2]["value"], Value::Null);
        assert!(!value["functionDeclaration"]
            .as_str()
            .unwrap()
            .contains("alert"));

        let worst = "\u{1}".repeat(MAX_SECRET_BYTES);
        let login = "\u{1}".repeat(MAX_LOGIN_BYTES);
        let text = fill_request(&ticket, &login, Some(&worst)).unwrap();
        assert!(text.len() < MAX_REPLY_BYTES && text.capacity() == MAX_REPLY_BYTES);
    }
}
