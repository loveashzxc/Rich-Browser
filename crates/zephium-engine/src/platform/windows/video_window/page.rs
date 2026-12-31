//! The page side of the video window: finds the video in any frame of the
//! page, moves it out and back, and acts on it. Everything runs as the
//! browser's own gesture in an isolated world the page cannot reach.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use serde_json::{json, Value};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2DevToolsProtocolEventReceiver, ICoreWebView2_11,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
};
use windows::core::{Interface, HSTRING, PWSTR};
use wry::WebViewExtWindows;

use crate::navigation_epoch::NavigationEpoch;

const SCRIPT: &str = include_str!("page.js");
/// Frames looked at in one page, and processes holding frames of other sites.
const MOST_FRAMES: usize = 48;
const MOST_SESSIONS: usize = 16;
const MOST_KEY: usize = 4096;
const WORLD: &str = "rich-video-window";

/// What the window shows of its video, as the page reports it: untrusted.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Report {
    pub time: f64,
    pub end: Option<f64>,
    pub rate: f64,
    pub playing: bool,
    pub waiting: bool,
    pub muted: bool,
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub key: String,
}

impl Report {
    fn read(value: Value) -> Option<Self> {
        let sound = |number: &f64| number.is_finite() && (0.0..1e9).contains(number);
        let key = value["key"].as_str().unwrap_or_default();
        if key.len() > MOST_KEY {
            return None;
        }
        Some(Self {
            time: value["time"].as_f64().filter(sound)?,
            end: value["end"].as_f64().filter(|end| sound(end) && *end > 0.0),
            rate: value["rate"].as_f64()?.clamp(0.0, 16.0),
            playing: value["playing"].as_bool()?,
            waiting: value["waiting"].as_bool()?,
            muted: value["muted"].as_bool()?,
            title: value["title"]
                .as_str()?
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect(),
            width: value["width"].as_f64().unwrap_or_default(),
            height: value["height"].as_f64().unwrap_or_default(),
            key: key.to_owned(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Found {
    playing: bool,
    heard: bool,
    seen: f64,
    area: f64,
}

impl Found {
    fn read(value: Value) -> Option<Self> {
        Some(Self {
            playing: value["playing"].as_bool()?,
            heard: value["heard"].as_bool()?,
            seen: value["seen"].as_f64()?,
            area: value["area"].as_f64()?,
        })
    }

    /// The one playing aloud, else playing, else the largest in view.
    fn rank(&self) -> (bool, bool, f64, f64) {
        (
            self.playing,
            self.playing && self.heard,
            self.seen,
            self.area,
        )
    }
}

fn best<T: Clone>(spots: &[(T, Found)]) -> Option<T> {
    spots
        .iter()
        .max_by(|(_, a), (_, b)| {
            let (a, b) = (a.rank(), b.rank());
            (a.0, a.1)
                .cmp(&(b.0, b.1))
                .then(a.2.total_cmp(&b.2))
                .then(a.3.total_cmp(&b.3))
        })
        .map(|(spot, _)| spot.clone())
}

/// The script in one frame: its process's session and its handle there. The
/// handle ends with the frame's document and never names another.
type Spot = (Option<String>, String);

type Watches = Vec<(ICoreWebView2DevToolsProtocolEventReceiver, i64)>;

pub(crate) struct PageVideo {
    core: ICoreWebView2,
    watches: RefCell<Watches>,
    /// Frames of other sites in processes of their own, and whether theirs
    /// have been asked for. `None` until such frames are first wanted.
    sessions: RefCell<Option<Vec<(String, bool)>>>,
    spot: RefCell<Option<Spot>>,
    looked: RefCell<Vec<Spot>>,
    looks: Cell<u64>,
    document: Rc<dyn Fn() -> Option<NavigationEpoch>>,
    changed: Box<dyn Fn()>,
}

type Answered = Box<dyn FnOnce(Vec<(Spot, Option<Found>)>)>;

struct Survey {
    document: Option<NavigationEpoch>,
    left: Cell<usize>,
    frames: Cell<usize>,
    spots: RefCell<Vec<(Spot, Option<Found>)>>,
    seen: RefCell<Vec<String>>,
    outside: Cell<bool>,
    done: RefCell<Option<Answered>>,
}

impl PageVideo {
    /// `document` names the page's present document. `changed` is told when
    /// what [`Self::look`] found may no longer be so.
    pub(crate) fn new(
        view: &wry::WebView,
        document: Rc<dyn Fn() -> Option<NavigationEpoch>>,
        changed: impl Fn() + 'static,
    ) -> Rc<Self> {
        let this = Rc::new(Self {
            core: view.webview(),
            watches: RefCell::default(),
            sessions: RefCell::default(),
            spot: RefCell::default(),
            looked: RefCell::default(),
            looks: Cell::new(0),
            document,
            changed: Box::new(changed),
        });
        this.listen("Target.attachedToTarget", |this, event| {
            let Some(session) = event["sessionId"].as_str() else {
                return;
            };
            if event["targetInfo"]["type"] != "iframe" {
                return;
            }
            if let Some(sessions) = this.sessions.borrow_mut().as_mut() {
                if sessions.len() < MOST_SESSIONS {
                    sessions.push((session.to_owned(), false));
                }
            }
            (this.changed)();
        });
        this.listen("Target.detachedFromTarget", |this, event| {
            if let Some(sessions) = this.sessions.borrow_mut().as_mut() {
                sessions.retain(|(session, _)| event["sessionId"] != session.as_str());
            }
        });
        this
    }

    fn listen(self: &Rc<Self>, event: &str, heard: impl Fn(&Self, &Value) + 'static) {
        let this: Weak<Self> = Rc::downgrade(self);
        let handler =
            DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                if let (Some(this), Some(args)) = (this.upgrade(), args) {
                    let mut text = PWSTR::null();
                    // SAFETY: the event's own arguments, read inside it.
                    unsafe { args.ParameterObjectAsJson(&mut text)? };
                    let event = webview2_com::take_pwstr(text);
                    heard(&this, &serde_json::from_str(&event).unwrap_or_default());
                }
                Ok(())
            }));
        let mut token = 0_i64;
        // SAFETY: a receiver of this view's own core, on its thread and
        // removed with this value.
        let added = unsafe {
            self.core
                .GetDevToolsProtocolEventReceiver(&HSTRING::from(event))
                .and_then(|receiver| {
                    receiver
                        .add_DevToolsProtocolEventReceived(&handler, &mut token)
                        .map(|()| receiver)
                })
        };
        if let Ok(receiver) = added {
            self.watches.borrow_mut().push((receiver, token));
        }
    }

    fn call(
        self: &Rc<Self>,
        session: Option<&str>,
        method: &str,
        parameters: Value,
        done: impl FnOnce(&Rc<Self>, Option<Value>) + 'static,
    ) {
        let this = Rc::downgrade(self);
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, answer| {
                if let Some(this) = this.upgrade() {
                    let answer = status
                        .is_ok()
                        .then(|| serde_json::from_str(&answer).ok())
                        .flatten();
                    done(&this, answer);
                }
                Ok(())
            }));
        let (method, parameters) = (HSTRING::from(method), HSTRING::from(parameters.to_string()));
        // SAFETY: a call on this view's own core and thread. One that is not
        // taken is never answered: nothing happens.
        unsafe {
            let _ = match session {
                None => self
                    .core
                    .CallDevToolsProtocolMethod(&method, &parameters, &handler),
                Some(session) => self.core.cast::<ICoreWebView2_11>().and_then(|core| {
                    core.CallDevToolsProtocolMethodForSession(
                        &HSTRING::from(session),
                        &method,
                        &parameters,
                        &handler,
                    )
                }),
            };
        }
    }

    fn run(
        self: &Rc<Self>,
        (session, handle): &Spot,
        op: &str,
        value: Value,
        done: impl FnOnce(&Rc<Self>, Option<Value>) + 'static,
    ) {
        self.call(
            session.as_deref(),
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration": "function(op, value) { return this(op, value); }",
                "objectId": handle, "arguments": [{"value": op}, {"value": value}],
                "userGesture": true, "awaitPromise": true, "returnByValue": true,
            }),
            |this, answer| {
                let value = answer
                    .filter(|answer| answer.get("exceptionDetails").is_none())
                    .and_then(|mut answer| Some(answer.pointer_mut("/result/value")?.take()))
                    .filter(|value| !value.is_null());
                done(this, value);
            },
        );
    }

    /// Looks at the page's frames: first in the page's own process, and at
    /// frames of other sites only when nothing plays aloud there.
    fn survey(self: &Rc<Self>, done: impl FnOnce(&Rc<Self>, Vec<(Spot, Option<Found>)>) + 'static) {
        let this = self.clone();
        let survey = Rc::new(Survey {
            document: (self.document)(),
            left: Cell::new(0),
            frames: Cell::new(0),
            spots: RefCell::default(),
            seen: RefCell::default(),
            outside: Cell::new(false),
            done: RefCell::new(Some(Box::new(move |spots| done(&this, spots)))),
        });
        self.look_through(None, &survey);
    }

    fn look_through(self: &Rc<Self>, session: Option<String>, survey: &Rc<Survey>) {
        survey.left.set(survey.left.get() + 1);
        let survey = survey.clone();
        self.call(
            session.clone().as_deref(),
            "Page.getFrameTree",
            json!({}),
            move |this, tree| {
                let mut trees: Vec<&Value> =
                    tree.iter().filter_map(|t| t.get("frameTree")).collect();
                while let Some(tree) = trees.pop() {
                    trees.extend(tree["childFrames"].as_array().into_iter().flatten());
                    let Some(frame) = tree["frame"]["id"].as_str() else {
                        continue;
                    };
                    if survey.frames.get() == MOST_FRAMES {
                        break;
                    }
                    survey.frames.set(survey.frames.get() + 1);
                    this.look_in(session.clone(), frame, &survey);
                }
                this.looked(&survey);
            },
        );
    }

    fn look_in(self: &Rc<Self>, session: Option<String>, frame: &str, survey: &Rc<Survey>) {
        survey.left.set(survey.left.get() + 1);
        let survey = survey.clone();
        self.call(
            session.clone().as_deref(),
            "Page.createIsolatedWorld",
            json!({"frameId": frame, "worldName": WORLD}),
            move |this, answer| {
                let context = answer
                    .and_then(|answer| answer["executionContextId"].as_i64())
                    .filter(|context| *context > 0)
                    // The number could name another document's world by now.
                    .filter(|_| survey.document.is_some() && (this.document)() == survey.document);
                let Some(context) = context else {
                    return this.looked(&survey);
                };
                this.call(
                    session.clone().as_deref(),
                    "Runtime.evaluate",
                    json!({"expression": SCRIPT, "contextId": context}),
                    move |this, answer| {
                        let handle = answer.and_then(|answer| {
                            (answer.pointer("/result/type")? == "function")
                                .then(|| {
                                    answer
                                        .pointer("/result/objectId")?
                                        .as_str()
                                        .map(str::to_owned)
                                })
                                .flatten()
                        });
                        let Some(handle) = handle else {
                            return this.looked(&survey);
                        };
                        let spot = (session, handle);
                        this.run(&spot.clone(), "find", Value::Null, move |this, found| {
                            let found = found.and_then(Found::read);
                            survey.spots.borrow_mut().push((spot, found));
                            this.looked(&survey);
                        });
                    },
                );
            },
        );
    }

    fn looked(self: &Rc<Self>, survey: &Rc<Survey>) {
        survey.left.set(survey.left.get() - 1);
        if survey.left.get() > 0 {
            return;
        }
        let aloud = survey
            .spots
            .borrow()
            .iter()
            .any(|(_, found)| found.is_some_and(|found| found.playing && found.heard));
        if !aloud {
            if !survey.outside.replace(true) && self.sessions.borrow().is_none() {
                *self.sessions.borrow_mut() = Some(Vec::new());
                survey.left.set(1);
                return self.attach(None, survey);
            }
            let next =
                self.sessions
                    .borrow_mut()
                    .iter_mut()
                    .flatten()
                    .find_map(|(session, inside)| {
                        (!survey.seen.borrow().contains(session))
                            .then(|| (session.clone(), std::mem::replace(inside, true)))
                    });
            if let Some((session, inside)) = next {
                survey.seen.borrow_mut().push(session.clone());
                if !inside {
                    survey.left.set(1);
                    self.attach(Some(&session), survey);
                }
                return self.look_through(Some(session), survey);
            }
        }
        if let Some(done) = survey.done.borrow_mut().take() {
            done(survey.spots.take());
        }
    }

    /// Asks one process for the frames of other sites inside its own, now and
    /// as they come.
    fn attach(self: &Rc<Self>, session: Option<&str>, survey: &Rc<Survey>) {
        let survey = survey.clone();
        self.call(
            session,
            "Target.setAutoAttach",
            auto_attach(true),
            move |this, _| {
                this.looked(&survey);
            },
        );
    }

    /// Whether the page has a video the window could show. `changed` tells
    /// when to look again, until then or until [`Self::rest`].
    pub(crate) fn look(self: &Rc<Self>, done: impl FnOnce(bool) + 'static) {
        self.let_go();
        let turn = self.looks.get();
        self.survey(move |this, spots| {
            if this.looks.get() != turn {
                return;
            }
            done(spots.iter().any(|(_, found)| found.is_some()));
            for (spot, found) in &spots {
                this.run(spot, "notice", json!(found.is_some()), |this, answer| {
                    if answer.is_some() {
                        (this.changed)();
                    }
                });
            }
            *this.looked.borrow_mut() = spots.into_iter().map(|(spot, _)| spot).collect();
        });
    }

    fn let_go(self: &Rc<Self>) {
        self.looks.set(self.looks.get().wrapping_add(1));
        for spot in self.looked.take() {
            let (session, handle) = spot.clone();
            self.run(&spot, "still", Value::Null, move |this, _| {
                this.call(
                    session.as_deref(),
                    "Runtime.releaseObject",
                    json!({"objectId": handle}),
                    |_, _| {},
                );
            });
        }
    }

    /// The page is no longer watched for a video to offer.
    pub(crate) fn rest(self: &Rc<Self>) {
        self.let_go();
        if self.spot.borrow().is_none() && self.sessions.take().is_some() {
            self.call(None, "Target.setAutoAttach", auto_attach(false), |_, _| {});
        }
    }

    /// Moves the page's video out; with `aloud`, only one that is heard.
    pub(crate) fn open(self: &Rc<Self>, aloud: bool, done: impl FnOnce(Option<Report>) + 'static) {
        self.survey(move |this, spots| {
            let found: Vec<_> = spots
                .into_iter()
                .filter_map(|(spot, found)| Some((spot, found?)))
                .collect();
            let Some(spot) = best(&found) else {
                return done(None);
            };
            *this.spot.borrow_mut() = Some(spot.clone());
            this.run(&spot, "open", json!(aloud), move |_, answer| {
                done(answer.and_then(Report::read));
            });
        });
    }

    /// Answers when the video differs from `key`; `None` once it is back.
    pub(crate) fn wait(self: &Rc<Self>, key: &str, done: impl FnOnce(Option<Report>) + 'static) {
        let Some(spot) = self.spot.borrow().clone() else {
            return;
        };
        self.run(&spot, "wait", json!(key), move |_, answer| {
            let stopped = answer
                .as_ref()
                .is_some_and(|answer| answer["stopped"] == true);
            if !stopped {
                done(answer.and_then(Report::read));
            }
        });
    }

    pub(crate) fn act(self: &Rc<Self>, op: &str, value: Value) {
        if let Some(spot) = self.spot.borrow().clone() {
            self.run(&spot, op, value, |_, _| {});
        }
    }

    /// Puts the video back in its page, paused when asked.
    pub(crate) fn close(self: &Rc<Self>, pause: bool) {
        self.act("close", json!(pause));
        *self.spot.borrow_mut() = None;
    }
}

fn auto_attach(on: bool) -> Value {
    json!({"autoAttach": on, "waitForDebuggerOnStart": false, "flatten": true})
}

impl Drop for PageVideo {
    fn drop(&mut self) {
        for (receiver, token) in self.watches.take() {
            // SAFETY: the token this receiver gave, on its own thread.
            let _ = unsafe { receiver.remove_DevToolsProtocolEventReceived(token) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_script_finds_shows_and_returns_the_video() {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/test-video-window.mjs");
        let output = std::process::Command::new("node")
            .arg("--test")
            .arg(script)
            .output()
            .expect("Node runs the video window tests");
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn a_frame_that_plays_aloud_goes_before_a_larger_silent_one() {
        let found = |playing, heard, seen| Found {
            playing,
            heard,
            seen,
            area: 1.0,
        };
        let spots = [
            (0, found(false, true, 900.0)),
            (1, found(true, false, 800.0)),
            (2, found(true, true, 100.0)),
            (3, found(true, true, 50.0)),
        ];
        assert_eq!(best(&spots), Some(2));
        assert_eq!(best(&spots[..1]), Some(0));
        assert_eq!(best::<i32>(&[]), None);
    }

    #[test]
    fn a_report_is_bounded_and_a_broken_one_refused() {
        let sound = json!({"time": 3.0, "end": 60.0, "rate": 99.0, "playing": true, "waiting": false,
            "muted": false, "title": format!("a\n{}", "b".repeat(999)), "width": 16, "height": 9});
        let report = Report::read(sound.clone()).unwrap();
        assert_eq!((report.rate, report.title.len()), (16.0, 256));
        for (key, value) in [
            ("time", json!(-1.0)),
            ("time", json!(1e300)),
            ("time", json!("3")),
            ("playing", json!(1)),
            ("key", json!("k".repeat(5000))),
        ] {
            let mut broken = sound.clone();
            broken[key] = value;
            assert_eq!(Report::read(broken), None, "{key}");
        }
        let mut live = sound;
        live["end"] = json!(-5);
        assert_eq!(Report::read(live).unwrap().end, None);
    }
}
