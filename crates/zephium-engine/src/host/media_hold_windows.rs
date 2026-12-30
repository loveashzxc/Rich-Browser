//! Audio and video of a page the browser opened again by itself, as after a
//! restart: they wait until the person plays them. The script that holds them
//! runs before the page's own in every frame, and leaves the view once the
//! person plays something or goes to another page.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, NavigationStartingEventHandler,
};
use windows_core::{BOOL, HSTRING};
use wry::WebViewExtWindows;
use zephium_core::ids::ItemId;
use zephium_core::media::MediaPlace;

use super::EngineHost;

const LENT_GESTURE: Duration = Duration::from_millis(5500);
const SCRIPT: &str = include_str!("../platform/windows/media_hold.js");

enum Script {
    Adding,
    Added(HSTRING),
    Released,
}

pub(super) struct MediaHold {
    core: ICoreWebView2,
    script: Rc<RefCell<Script>>,
    navigation: Option<i64>,
}

fn call(place: Option<MediaPlace>) -> String {
    let place = place
        .and_then(MediaPlace::checked)
        .map_or("null".into(), |place| {
            format!("[{},{}]", place.seconds, place.duration)
        });
    format!("({SCRIPT})({place})")
}

fn release(core: &ICoreWebView2, script: &RefCell<Script>) {
    if let Script::Added(id) = script.replace(Script::Released) {
        // SAFETY: the id the runtime gave for this same core, on its own STA.
        let _ = unsafe { core.RemoveScriptToExecuteOnDocumentCreated(&id) };
    }
}

impl MediaHold {
    /// Holds the media of the view's next page, waiting for WebView2 to take
    /// the script so that this page runs it.
    fn install(view: &wry::WebView, place: Option<MediaPlace>) -> Self {
        let core = view.webview();
        let script = Rc::new(RefCell::new(Script::Adding));
        let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new({
            let (core, script) = (core.clone(), script.clone());
            move |result, id| {
                if result.is_ok() {
                    let released = matches!(*script.borrow(), Script::Released);
                    script.replace(Script::Added(HSTRING::from(id)));
                    if released {
                        release(&core, &script);
                    }
                }
                Ok(())
            }
        }));
        // SAFETY: a script of ours on this view's own core and STA.
        let started = unsafe {
            core.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(call(place)), &added)
        };
        if started.is_ok() {
            super::scriptlets::wait_until(|| !matches!(*script.borrow(), Script::Adding));
        }
        if !matches!(*script.borrow(), Script::Added(_)) {
            eprintln!("media: a restored page opens without the script that holds its media");
        }
        // The page's own redirects stay held; where the person goes does not.
        // WebView2 can lend the page we open a gesture that lasts 5 s, so what
        // follows at once is not taken for the person's.
        let mut opened: Option<Instant> = None;
        let starting = NavigationStartingEventHandler::create(Box::new({
            let (core, script) = (core.clone(), script.clone());
            move |_, args| {
                let mut person = BOOL::default();
                if let Some(args) = args {
                    // SAFETY: the event's own arguments, read inside it.
                    unsafe { args.IsUserInitiated(&mut person)? };
                }
                let since = opened.get_or_insert_with(Instant::now).elapsed();
                if since > LENT_GESTURE && person.as_bool() {
                    release(&core, &script);
                }
                Ok(())
            }
        }));
        let mut token = 0_i64;
        // SAFETY: the handler is removed with this value, on the same STA.
        let navigation = unsafe { core.add_NavigationStarting(&starting, &mut token) }
            .is_ok()
            .then_some(token);
        Self {
            core,
            script,
            navigation,
        }
    }

    pub(super) fn release(&self) {
        release(&self.core, &self.script);
    }
}

impl Drop for MediaHold {
    fn drop(&mut self) {
        if let Some(token) = self.navigation {
            // SAFETY: the token this core gave, on its own STA.
            let _ = unsafe { self.core.remove_NavigationStarting(token) };
        }
    }
}

impl EngineHost {
    /// Whether the tab's next view holds its media, and where they stood.
    pub(crate) fn expect_quiet_view(&mut self, id: ItemId, quiet: Option<Option<MediaPlace>>) {
        match quiet {
            Some(place) => self.quiet_views.insert(id, place),
            None => self.quiet_views.remove(&id),
        };
    }

    pub(super) fn hold_view_media(&mut self, id: ItemId, view: &wry::WebView) -> Option<MediaHold> {
        let place = self.quiet_views.remove(&id)?;
        Some(MediaHold::install(view, place))
    }

    pub(crate) fn release_media(&self, id: ItemId) {
        if let Some(hold) = self
            .views
            .get(&id)
            .and_then(|view| view.media_hold.as_ref())
        {
            hold.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_holds_playback_and_restores_a_place() {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/test-media-hold.mjs");
        let output = std::process::Command::new("node")
            .arg("--test")
            .arg(script)
            .output()
            .expect("Node runs the media hold tests");
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn the_script_is_told_only_a_sound_place() {
        let place = |seconds, duration| call(Some(MediaPlace { seconds, duration }));
        assert!(place(754.0, 1712.0).ends_with(")([754,1712])"));
        assert!(place(f64::NAN, 1712.0).ends_with(")(null)"));
        assert!(place(9.0, 5.0).ends_with(")(null)"));
        assert!(call(None).ends_with(")(null)"));
    }

    #[test]
    fn both_ways_to_make_a_view_hold_its_media_before_the_first_address() {
        let source = include_str!("construction.rs").replace("\r\n", "\n");
        for load in ["spare.view.load_url(url)", " view.load_url(url)"] {
            let before = source.split(load).next().unwrap();
            let hold = before.rfind("self.hold_view_media(").expect(load);
            assert!(hold > before.rfind("self.ensure_view_scriptlets(").unwrap());
        }
    }
}
