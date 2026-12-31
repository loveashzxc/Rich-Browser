//! The one window a page's video can be moved to, and the look-out for a
//! video in the page being shown. The shell decides when; the page, its
//! engine and the window's controls only report.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::RwLock;
use std::time::Duration;

use serde_json::{json, Value};
use wry::WebViewExtWindows;
use zephium_core::ids::ItemId;
use zephium_core::ports::engine::{EngineEvent, VideoWindowEvent};

use super::permits::EventPermit;
use super::EngineHost;
use crate::fullscreen::NativeFullscreen;
use crate::platform::imp::video_window::page::{PageVideo, Report};
use crate::platform::imp::video_window::{Said, VideoWindow};
use crate::platform::imp::{schedule_browser_timeout, ContentPolicyTimeout};

/// A page settles before it is looked through again.
const LOOK_AFTER: Duration = Duration::from_millis(600);
/// How long the engine's window may take to appear once the video is out.
const APPEARS_WITHIN: Duration = Duration::from_millis(1500);

/// The controls are a view of their own, which the runtime cannot make inside
/// one of its own callbacks: it would wait there for itself.
const NEXT_TURN: Duration = Duration::from_millis(1);

static LOOK: RwLock<Value> = RwLock::new(Value::Null);

/// The window's texts in the interface language.
pub fn set_video_window_look(look: Value) {
    *LOOK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = look;
    let _ = super::try_with(|host| host.dress_open_video());
}

#[derive(Default)]
pub(super) struct Videos {
    open: Option<Open>,
    offer: Option<Offer>,
    /// A tab left while its page was still in fullscreen: its video goes out
    /// once the page is.
    after_fullscreen: Option<(ItemId, Option<[i32; 4]>)>,
    generation: u64,
}

struct Offer {
    id: ItemId,
    page: Rc<PageVideo>,
    told: Rc<Cell<Option<bool>>>,
    again: Option<ContentPolicyTimeout>,
}

struct Open {
    id: ItemId,
    generation: u64,
    permit: EventPermit,
    page: Rc<PageVideo>,
    /// Gone when the engine's window could not be told from others: it then
    /// stays as the engine shows it.
    window: Option<VideoWindow>,
    shown: Option<Report>,
    ready: bool,
    appears: Option<ContentPolicyTimeout>,
    dresses: Option<ContentPolicyTimeout>,
}

impl Open {
    fn dress(&self) {
        let Some(window) = self.window.as_ref().filter(|_| self.ready) else {
            return;
        };
        let mut look = LOOK
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        // The menu is light or dark with the rest of the browser.
        look["scheme"] = crate::color_scheme::chosen().css().into();
        window.run("look", &look);
        if let Some(shown) = &self.shown {
            window.run("show", &seen(shown));
        }
    }
}

/// What the controls are told of the video.
fn seen(report: &Report) -> Value {
    json!({
        "time": report.time, "end": report.end, "rate": report.rate,
        "playing": report.playing, "waiting": report.waiting,
        "muted": report.muted, "title": report.title,
    })
}

fn web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

impl EngineHost {
    /// The texts or the appearance have changed.
    pub(super) fn dress_open_video(&self) {
        if let Some(open) = &self.videos.open {
            open.dress();
        }
    }

    fn page_video(&self, id: ItemId) -> Option<Rc<PageVideo>> {
        let known = self
            .videos
            .open
            .as_ref()
            .filter(|open| open.id == id)
            .map(|open| &open.page)
            .or_else(|| {
                let offer = self.videos.offer.as_ref()?;
                (offer.id == id).then_some(&offer.page)
            });
        if let Some(page) = known {
            return Some(page.clone());
        }
        let view = self.views.get(&id)?;
        let navigation = view.navigation.clone();
        Some(PageVideo::new(
            &view.view,
            Rc::new(move || navigation.current_committed()),
            move || {
                let _ = super::try_with(move |host| host.look_again(id));
            },
        ))
    }

    /// The page being shown, whose video could be offered a window. Told
    /// again of the same page when its document has changed.
    pub(crate) fn watch_videos(&mut self, id: Option<ItemId>) {
        if self.videos.offer.as_ref().map(|offer| offer.id) != id {
            if let Some(offer) = self.videos.offer.take() {
                offer.page.rest();
            }
            if let Some((id, page)) = id.and_then(|id| Some((id, self.page_video(id)?))) {
                self.videos.offer = Some(Offer {
                    id,
                    page,
                    told: Rc::default(),
                    again: None,
                });
            }
        }
        if let Some(id) = id {
            self.look_again(id);
        }
    }

    fn look_again(&mut self, id: ItemId) {
        let Some(offer) = self.videos.offer.as_mut().filter(|offer| offer.id == id) else {
            return;
        };
        if offer.again.is_none() {
            offer.again = schedule_browser_timeout(LOOK_AFTER, move || {
                let _ = super::try_with(move |host| host.look_for_video(id));
            });
        }
    }

    fn look_for_video(&mut self, id: ItemId) {
        let Some(offer) = self.videos.offer.as_mut().filter(|offer| offer.id == id) else {
            return;
        };
        offer.again = None;
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let (told, permit, sink) = (
            offer.told.clone(),
            view.event_permit.clone(),
            self.sink.clone(),
        );
        let tell = move |offered| {
            if told.replace(Some(offered)) != Some(offered) {
                permit.emit(&sink, EngineEvent::VideoOffered { id, offered });
            }
        };
        match view.navigation.committed_snapshot() {
            Some((_, url)) if web(&url) => offer.page.look(tell),
            _ => tell(false),
        }
    }

    /// Moves the page's video to the window; with `aloud`, only one that is
    /// playing with sound. `VideoWindowEvent::Closed` follows when it cannot.
    pub(crate) fn open_video_window(&mut self, id: ItemId, aloud: bool, place: Option<[i32; 4]>) {
        self.close_open_video(false, None);
        self.videos.after_fullscreen = None;
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let inline =
            crate::platform::imp::fullscreen_state(&view.view) == NativeFullscreen::Inactive;
        if aloud && !inline {
            self.videos.after_fullscreen = Some((id, place));
            return;
        }
        let (permit, sink) = (view.event_permit.clone(), self.sink.clone());
        let refuse = move || {
            permit.emit(
                &sink,
                EngineEvent::VideoWindow {
                    id,
                    event: VideoWindowEvent::Closed,
                },
            );
        };
        let allowed = inline
            && view.presentable
            && view
                .navigation
                .committed_snapshot()
                .is_some_and(|(_, url)| web(&url));
        let mut browser = 0;
        // SAFETY: a query of this live view's own core on its thread.
        let named = unsafe { view.view.webview().BrowserProcessId(&mut browser) }.is_ok();
        let Some(page) = self.page_video(id).filter(|_| allowed && named) else {
            return refuse();
        };
        let permit = view.event_permit.clone();
        self.videos.generation += 1;
        let generation = self.videos.generation;
        let window = VideoWindow::new(browser, place, move |said| {
            let _ = super::try_with(move |host| host.video_said(generation, said));
        });
        page.open(aloud, move |report| {
            let _ = super::try_with(move |host| host.video_out(generation, report));
        });
        let window = window
            .inspect_err(|error| eprintln!("engine: video window without controls: {error}"))
            .ok();
        self.videos.open = Some(Open {
            id,
            generation,
            permit,
            page,
            window,
            shown: None,
            ready: false,
            appears: None,
            dresses: None,
        });
    }

    pub(super) fn open_video_after_fullscreen(&mut self, id: ItemId) {
        if let Some((_, place)) = self
            .videos
            .after_fullscreen
            .take_if(|(waiting, _)| *waiting == id)
        {
            self.open_video_window(id, true, place);
        }
    }

    fn open_video(&mut self, generation: u64) -> Option<&mut Open> {
        self.videos
            .open
            .as_mut()
            .filter(|open| open.generation == generation)
    }

    fn video_out(&mut self, generation: u64, report: Option<Report>) {
        let sink = self.sink.clone();
        let Some(open) = self.open_video(generation) else {
            return;
        };
        let Some(report) = report else {
            return self.close_open_video(false, Some(VideoWindowEvent::Closed));
        };
        let id = open.id;
        open.permit.emit(
            &sink,
            EngineEvent::VideoWindow {
                id,
                event: VideoWindowEvent::Opened,
            },
        );
        if open.window.is_some() {
            open.dresses = schedule_browser_timeout(NEXT_TURN, move || {
                let _ = super::try_with(move |host| host.dress_video(generation));
            });
            if open.dresses.is_none() {
                open.window = None;
            }
        }
        if let Some(window) = &open.window {
            window.shape(report.width, report.height);
            if !window.settle() {
                open.appears = schedule_browser_timeout(APPEARS_WITHIN, move || {
                    let _ = super::try_with(move |host| host.video_appeared(generation));
                });
            }
        }
        self.video_changed(generation, Some(report));
    }

    fn dress_video(&mut self, generation: u64) {
        let Some(id) = self.open_video(generation).map(|open| open.id) else {
            return;
        };
        let environment = self
            .partitions
            .get(&id)
            .and_then(|partition| self.environments.get(&partition.profile()))
            .cloned();
        if let Some(open) = self.open_video(generation) {
            open.dresses = None;
            open.window = open.window.take().and_then(|window| {
                window
                    .dress(environment?)
                    .inspect_err(|error| {
                        eprintln!("engine: video window without controls: {error}")
                    })
                    .ok()?;
                Some(window)
            });
        }
    }

    fn video_appeared(&mut self, generation: u64) {
        if let Some(open) = self.open_video(generation) {
            open.appears = None;
            if open.window.as_ref().is_some_and(|window| !window.settle()) {
                open.window = None;
            }
        }
    }

    fn video_changed(&mut self, generation: u64, report: Option<Report>) {
        let Some(open) = self.open_video(generation) else {
            return;
        };
        let Some(report) = report else {
            return self.close_open_video(false, Some(VideoWindowEvent::Closed));
        };
        if let Some(window) = &open.window {
            window.shape(report.width, report.height);
            if open.ready {
                window.run("show", &seen(&report));
            }
        }
        open.page.wait(&report.key, move |report| {
            let _ = super::try_with(move |host| host.video_changed(generation, report));
        });
        open.shown = Some(report);
    }

    fn video_said(&mut self, generation: u64, said: Said) {
        let sink = self.sink.clone();
        let Some(open) = self.open_video(generation) else {
            return;
        };
        let id = open.id;
        match said {
            Said::Toggle => open.page.act("toggle", Value::Null),
            Said::By(seconds) => open.page.act("by", json!(seconds)),
            Said::To(part) => open.page.act("to", json!(part)),
            Said::Mute => open.page.act("mute", Value::Null),
            Said::Ready => {
                open.ready = true;
                open.dress();
            }
            Said::Moved(place) => open.permit.emit(
                &sink,
                EngineEvent::VideoWindow {
                    id,
                    event: VideoWindowEvent::Placed(place),
                },
            ),
            Said::Settings => open.permit.emit(
                &sink,
                EngineEvent::VideoWindow {
                    id,
                    event: VideoWindowEvent::Settings,
                },
            ),
            Said::Close => self.close_open_video(true, Some(VideoWindowEvent::Closed)),
            Said::Return => self.close_open_video(false, Some(VideoWindowEvent::Returned)),
            Said::Never => self.close_open_video(false, Some(VideoWindowEvent::SiteOff)),
            Said::Gone => self.close_open_video(false, Some(VideoWindowEvent::Closed)),
        }
    }

    fn close_open_video(&mut self, pause: bool, event: Option<VideoWindowEvent>) {
        let Some(open) = self.videos.open.take() else {
            return;
        };
        open.page.close(pause);
        let offered = self.videos.offer.as_ref().map(|offer| offer.id) == Some(open.id);
        if !offered {
            open.page.rest();
        }
        if let Some(event) = event {
            open.permit
                .emit(&self.sink, EngineEvent::VideoWindow { id: open.id, event });
        }
    }

    pub(crate) fn close_video_window(&mut self, id: ItemId, pause: bool) {
        self.videos
            .after_fullscreen
            .take_if(|(waiting, _)| *waiting == id);
        if self.videos.open.as_ref().is_some_and(|open| open.id == id) {
            self.close_open_video(pause, Some(VideoWindowEvent::Closed));
        }
    }

    /// Its tab's own controls are the page's; the window only pauses.
    pub(crate) fn pause_video_window(&self) {
        if let Some(open) = &self.videos.open {
            open.page.act("pause", Value::Null);
        }
    }

    /// The view is going away, and what looked into it with it.
    pub(super) fn forget_videos(&mut self, id: ItemId) {
        self.videos
            .after_fullscreen
            .take_if(|(waiting, _)| *waiting == id);
        if self.videos.open.as_ref().is_some_and(|open| open.id == id) {
            self.videos.open = None;
        }
        if self
            .videos
            .offer
            .as_ref()
            .is_some_and(|offer| offer.id == id)
        {
            self.videos.offer = None;
        }
    }
}
