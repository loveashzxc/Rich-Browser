//! One tab's own volume: a factor on every audio and video element in its
//! documents and frames. The system mixer is not touched, and a page that makes
//! sound without such an element is not reached.

use std::cell::RefCell;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Frame2, ICoreWebView2_4,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, ExecuteScriptCompletedHandler,
    FrameCreatedEventHandler, FrameDestroyedEventHandler,
};
use windows_core::{Interface, HSTRING};
use wry::WebViewExtWindows;
use zephium_core::ids::DownloadId;

const SCRIPT: &str = include_str!("volume.js");

#[derive(Default)]
struct State {
    frames: Vec<(u64, ICoreWebView2Frame2)>,
    next: u64,
    /// The script new documents get, once the runtime has named it.
    registered: Option<HSTRING>,
    generation: u64,
    changed: bool,
}

pub struct PageVolume {
    core: ICoreWebView2,
    name: String,
    token: String,
    state: Rc<RefCell<State>>,
}

impl PageVolume {
    /// Sets the factor, from 0 to 100, for this and later documents.
    pub fn set(&self, percent: u8) {
        let call = call(&self.name, &self.token, percent);
        let generation = {
            let mut state = self.state.borrow_mut();
            // A tab never turned down has no script in it at all.
            if percent >= 100 && !state.changed {
                return;
            }
            state.changed = true;
            state.generation += 1;
            if let Some(id) = state.registered.take() {
                // SAFETY: the id the runtime gave for this same core.
                let _ = unsafe { self.core.RemoveScriptToExecuteOnDocumentCreated(&id) };
            }
            state.generation
        };
        if percent < 100 {
            let (core, state) = (self.core.clone(), self.state.clone());
            let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |result, id| {
                    if result.is_ok() {
                        let id = HSTRING::from(id);
                        let mut state = state.borrow_mut();
                        if state.generation == generation {
                            state.registered = Some(id);
                        } else {
                            // SAFETY: as above.
                            let _ = unsafe { core.RemoveScriptToExecuteOnDocumentCreated(&id) };
                        }
                    }
                    Ok(())
                },
            ));
            // SAFETY: the script's inputs are ours.
            let _ = unsafe {
                self.core
                    .AddScriptToExecuteOnDocumentCreated(&HSTRING::from(call.as_str()), &handler)
            };
        }
        // The documents already open.
        let script = HSTRING::from(call);
        let done = || ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        // SAFETY: a script of ours on this view's own core and frames.
        unsafe {
            let _ = self.core.ExecuteScript(&script, &done());
            let frames: Vec<_> = self
                .state
                .borrow()
                .frames
                .iter()
                .map(|(_, frame)| frame.clone())
                .collect();
            for frame in frames {
                let _ = frame.ExecuteScript(&script, &done());
            }
        }
    }
}

fn call(name: &str, token: &str, percent: u8) -> String {
    let level = f64::from(percent.min(100)) / 100.0;
    format!("({SCRIPT})(\"{name}\",\"{token}\",{level})")
}

/// Keeps track of the view's frames from its start. `None` when the runtime
/// cannot reach them.
pub fn install_page_volume(view: &wry::WebView) -> Option<PageVolume> {
    let core = view.webview();
    let frames = core.cast::<ICoreWebView2_4>().ok()?;
    let state: Rc<RefCell<State>> = Rc::default();
    let held = state.clone();
    let created = FrameCreatedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        // SAFETY: the arguments of the event being handled.
        let Ok(frame) =
            unsafe { args.Frame() }.and_then(|frame| frame.cast::<ICoreWebView2Frame2>())
        else {
            return Ok(());
        };
        let number = {
            let mut state = held.borrow_mut();
            state.next += 1;
            let number = state.next;
            state.frames.push((number, frame.clone()));
            number
        };
        let gone = Rc::downgrade(&held);
        let destroyed = FrameDestroyedEventHandler::create(Box::new(move |_, _| {
            if let Some(state) = gone.upgrade() {
                state
                    .borrow_mut()
                    .frames
                    .retain(|(held, _)| *held != number);
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: the frame's own event, for as long as the frame lives.
        let _ = unsafe { frame.add_Destroyed(&destroyed, &mut token) };
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: the registration ends with the core.
    unsafe { frames.add_FrameCreated(&created, &mut token) }.ok()?;
    Some(PageVolume {
        core,
        name: format!("__rb{}", DownloadId::generate()),
        token: DownloadId::generate().to_string(),
        state,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_level_travels_as_a_bounded_factor() {
        let script = super::call("__rbA", "B", 35);
        assert!(script.ends_with(")(\"__rbA\",\"B\",0.35)"));
        assert!(super::call("a", "b", 250).ends_with(",1)"));
    }
}
