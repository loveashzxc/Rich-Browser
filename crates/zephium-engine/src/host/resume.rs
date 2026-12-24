//! Offers to go back to where a long page was left. The host reads how far the
//! shown pages are scrolled every few seconds; there is no channel from a page.
//! The offer is a button drawn inside the page itself: all it can do is scroll
//! that page, so a page that hides or presses it gains nothing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use webview2_com::ExecuteScriptCompletedHandler;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use wry::WebViewExtWindows;
use zephium_core::ids::{ItemId, ProfileId};
use zephium_core::ports::{engine::Partition, store::Store};
use zephium_core::resume::{page_key, ResumePoint, ScrollMetrics};

use super::EngineHost;
use crate::platform::imp::{schedule_browser_timeout, ContentPolicyTimeout};

const INTERVAL: Duration = Duration::from_secs(2);
const READ: &str = "document.readyState==='complete'&&document.documentElement?\
[scrollY,innerHeight,document.documentElement.scrollHeight]:null";

static ENABLED: AtomicBool = AtomicBool::new(true);
static LABEL: RwLock<String> = RwLock::new(String::new());

pub fn set_resume_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// The button's text in the interface language.
pub fn set_resume_label(label: String) {
    *LABEL
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = label;
}

enum Offer {
    Asked(Receiver<Option<ResumePoint>>),
    Settled,
}

struct Watched {
    page: String,
    offer: Offer,
    /// A reading is out: a page that never answers is not asked again.
    reading: bool,
    /// Where this page was last reported. A page left as it is says nothing
    /// more, so history cleared while it stays open does not come back.
    sent: Option<f64>,
}

impl Watched {
    fn moved(&mut self, offset: f64) -> bool {
        let moved = self.sent.is_none_or(|sent| (sent - offset).abs() >= 1.0);
        if moved {
            self.sent = Some(offset);
        }
        moved
    }
}

impl Default for Watched {
    fn default() -> Self {
        Self {
            page: String::new(),
            offer: Offer::Settled,
            reading: false,
            sent: None,
        }
    }
}

pub(crate) struct Resume {
    store: Arc<dyn Store + Send + Sync>,
    tabs: Rc<RefCell<HashMap<ItemId, Watched>>>,
    timer: Option<ContentPolicyTimeout>,
}

impl Resume {
    pub(crate) fn new(store: Arc<dyn Store + Send + Sync>) -> Self {
        Self {
            store,
            tabs: Rc::default(),
            timer: None,
        }
    }
}

impl EngineHost {
    pub(crate) fn schedule_resume_tick(&mut self) {
        if let Some(resume) = &mut self.resume {
            resume.timer = schedule_browser_timeout(INTERVAL, || {
                let _ = super::try_with(|host| {
                    host.resume_tick();
                    host.schedule_resume_tick();
                });
            });
        }
    }

    fn resume_tick(&mut self) {
        let Some(resume) = &self.resume else {
            return;
        };
        resume
            .tabs
            .borrow_mut()
            .retain(|id, _| self.views.contains_key(id));
        if !ENABLED.load(Ordering::Relaxed) {
            resume.tabs.borrow_mut().clear();
            return;
        }
        for (id, observed) in &self.views {
            if self.hidden.contains(id) || self.dormant.contains(id) {
                continue;
            }
            // A private window leaves nothing behind.
            let profile = match self.partitions.get(id) {
                Some(Partition::Default(profile) | Partition::Persistent(profile)) => *profile,
                Some(Partition::Ephemeral(_)) | None => continue,
            };
            read(
                resume.store.clone(),
                resume.tabs.clone(),
                observed.view.webview(),
                profile,
                *id,
            );
        }
    }
}

/// The key of the page the view shows now.
fn shown_page(
    core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
) -> Option<String> {
    let mut source = PWSTR::null();
    // SAFETY: an out pointer the runtime fills with its own string.
    if unsafe { core.Source(&mut source) }.is_err() || source.is_null() {
        return None;
    }
    // SAFETY: a null-terminated string, copied before it is freed.
    let page = unsafe { source.to_string() }
        .ok()
        .and_then(|url| page_key(&url));
    // SAFETY: the allocation the runtime handed over.
    unsafe { CoTaskMemFree(Some(source.0.cast())) };
    page
}

fn still_shown(asked: &str, now: Option<&str>) -> bool {
    now == Some(asked)
}

fn read(
    store: Arc<dyn Store + Send + Sync>,
    tabs: Rc<RefCell<HashMap<ItemId, Watched>>>,
    core: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    profile: ProfileId,
    tab: ItemId,
) {
    let page = shown_page(&core);
    let Some(page) = page else {
        tabs.borrow_mut().remove(&tab);
        return;
    };
    if std::mem::replace(&mut tabs.borrow_mut().entry(tab).or_default().reading, true) {
        return;
    }
    let page_core = core.clone();
    let answered = tabs.clone();
    let unsent = tabs.clone();
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |result, value| {
        if let Some(watched) = answered.borrow_mut().get_mut(&tab) {
            watched.reading = false;
        }
        let scroll = result
            .is_ok()
            .then(|| serde_json::from_str::<[f64; 3]>(&value).ok())
            .flatten()
            .and_then(|[offset, screen, height]| ScrollMetrics::new(offset, screen, height));
        let Some(scroll) = scroll else {
            return Ok(());
        };
        // The answer may be a later document's: it must not be written under
        // the address that was asked about.
        if !still_shown(&page, shown_page(&page_core).as_deref()) {
            return Ok(());
        }
        let mut tabs = tabs.borrow_mut();
        let watched = tabs.entry(tab).or_default();
        if watched.page != page {
            watched.page.clone_from(&page);
            watched.sent = None;
            watched.offer = Offer::Asked(store.resume_offer(profile, page.clone(), tab));
        }
        if let Offer::Asked(answer) = &watched.offer {
            match answer.try_recv() {
                Err(TryRecvError::Empty) => return Ok(()),
                // Only a page still at its top is offered: one that put the
                // person back by itself is left alone.
                Ok(Some(point)) if scroll.offset < scroll.screen / 2.0 => offer(&page_core, point),
                _ => {}
            }
            watched.offer = Offer::Settled;
        }
        if watched.moved(scroll.offset) {
            store.resume_note(profile, page.clone(), tab, scroll);
        }
        Ok(())
    }));
    // SAFETY: a fixed expression that only reads the page's scroll.
    if unsafe { core.ExecuteScript(&HSTRING::from(READ), &handler) }.is_err() {
        if let Some(watched) = unsent.borrow_mut().get_mut(&tab) {
            watched.reading = false;
        }
    }
}

fn offer(core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, point: ResumePoint) {
    let label = LABEL
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let script = offer_script(point, &label);
    let handler = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    // SAFETY: the script's only inputs are numbers and a JSON string of ours.
    let _ = unsafe { core.ExecuteScript(&HSTRING::from(script), &handler) };
}

fn offer_script(point: ResumePoint, label: &str) -> String {
    let label = if label.is_empty() {
        "Continue where you left off"
    } else {
        label
    };
    format!(
        "({})({},{},{})",
        include_str!("resume_offer.js"),
        point.offset,
        point.fraction,
        serde_json::Value::from(label)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_counts_only_for_the_page_still_shown() {
        assert!(still_shown(
            "https://a.example/1",
            Some("https://a.example/1")
        ));
        assert!(!still_shown(
            "https://a.example/1",
            Some("https://a.example/2")
        ));
        assert!(!still_shown("https://a.example/1", None));
    }

    #[test]
    fn a_page_left_as_it_is_is_reported_once() {
        let mut watched = Watched::default();
        assert!(watched.moved(4000.0));
        assert!(!watched.moved(4000.4), "cleared history must not come back");
        assert!(watched.moved(4100.0));
    }

    #[test]
    fn the_button_carries_the_place_and_a_quoted_label() {
        let point = ResumePoint {
            offset: 4200.0,
            fraction: 0.5,
        };
        let script = offer_script(point, "Дальше \"тут\"</script>");
        assert!(script.ends_with("(4200,0.5,\"Дальше \\\"тут\\\"</script>\")"));
        assert!(offer_script(point, "").ends_with("\"Continue where you left off\")"));
    }
}
