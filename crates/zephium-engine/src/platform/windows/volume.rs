//! One tab's own volume: a factor on every audio and video element in its
//! documents and frames. The system mixer is not touched, and a page that makes
//! sound without such an element is not reached.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Frame, ICoreWebView2Frame2, ICoreWebView2Frame7, ICoreWebView2_4,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, ExecuteScriptCompletedHandler,
    FrameChildFrameCreatedEventHandler, FrameCreatedEventHandler, FrameDestroyedEventHandler,
};
use windows_core::{Interface, HSTRING};
use wry::WebViewExtWindows;

const SCRIPT: &str = include_str!("volume.js");

#[derive(Default)]
struct State {
    frames: Vec<(u64, ICoreWebView2Frame2)>,
    next: u64,
    /// The script new documents get, once the runtime has named it.
    registered: Option<HSTRING>,
    generation: u64,
    changed: bool,
    /// The runtime would not show a frame's own frames: nothing can be said
    /// about what there is to turn down.
    blind: bool,
}

pub struct PageVolume {
    core: ICoreWebView2,
    state: Rc<RefCell<State>>,
    reached: Rc<dyn Fn(bool)>,
}

impl PageVolume {
    /// Sets the factor, from 0 to 100, for this and later documents.
    pub fn set(&self, percent: u8) {
        let call = call(percent);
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
        // The documents already open. Once all have answered, say whether any
        // had something to turn down.
        let script = HSTRING::from(call);
        let frames: Vec<_> = self
            .state
            .borrow()
            .frames
            .iter()
            .map(|(_, frame)| frame.clone())
            .collect();
        let left = Rc::new(Cell::new(frames.len() + 1));
        let found = Rc::new(Cell::new(false));
        let done = || {
            let (left, found, state) = (left.clone(), found.clone(), self.state.clone());
            let reached = self.reached.clone();
            ExecuteScriptCompletedHandler::create(Box::new(move |result, count| {
                found.set(found.get() || result.is_err() || count != "0");
                left.set(left.get() - 1);
                if left.get() == 0 && percent < 100 && !state.borrow().blind {
                    reached(found.get());
                }
                Ok(())
            }))
        };
        // SAFETY: a script of ours on this view's own core and frames.
        unsafe {
            let _ = self.core.ExecuteScript(&script, &done());
            for frame in frames {
                let _ = frame.ExecuteScript(&script, &done());
            }
        }
    }
}

/// The same text for every tab: nothing in it tells one from another.
fn call(percent: u8) -> String {
    let level = f64::from(percent.min(100)) / 100.0;
    format!("({SCRIPT})({level})")
}

/// Keeps the frame, and every frame inside it, until it is destroyed.
fn keep(state: &Rc<RefCell<State>>, frame: ICoreWebView2Frame) {
    let Ok(frame) = frame.cast::<ICoreWebView2Frame2>() else {
        state.borrow_mut().blind = true;
        return;
    };
    let number = {
        let mut state = state.borrow_mut();
        state.next += 1;
        let number = state.next;
        state.frames.push((number, frame.clone()));
        number
    };
    let gone = Rc::downgrade(state);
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
    let Ok(nested) = frame.cast::<ICoreWebView2Frame7>() else {
        state.borrow_mut().blind = true;
        return;
    };
    let held = Rc::downgrade(state);
    let created = FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
        // SAFETY: the arguments of the event being handled.
        let frame = args.and_then(|args| unsafe { args.Frame() }.ok());
        if let (Some(state), Some(frame)) = (held.upgrade(), frame) {
            keep(&state, frame);
        }
        Ok(())
    }));
    // SAFETY: as above.
    if unsafe { nested.add_FrameCreated(&created, &mut token) }.is_err() {
        state.borrow_mut().blind = true;
    }
}

/// Keeps track of the view's frames from its start. `None` when the runtime
/// cannot reach them.
pub fn install_page_volume(
    view: &wry::WebView,
    reached: impl Fn(bool) + 'static,
) -> Option<PageVolume> {
    let core = view.webview();
    let frames = core.cast::<ICoreWebView2_4>().ok()?;
    let state: Rc<RefCell<State>> = Rc::default();
    let held = state.clone();
    let created = FrameCreatedEventHandler::create(Box::new(move |_, args| {
        // SAFETY: the arguments of the event being handled.
        if let Some(frame) = args.and_then(|args| unsafe { args.Frame() }.ok()) {
            keep(&held, frame);
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: the registration ends with the core.
    unsafe { frames.add_FrameCreated(&created, &mut token) }.ok()?;
    Some(PageVolume {
        core,
        state,
        reached: Rc::new(reached),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_script_carries_the_level_and_nothing_of_the_tab() {
        assert_eq!(super::call(35), super::call(35));
        assert!(super::call(35).ends_with(")(0.35)"));
        assert!(super::call(250).ends_with("(1)"));
    }
}
