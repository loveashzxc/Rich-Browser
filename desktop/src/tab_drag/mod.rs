//! A tab carried out of its own window's lists: the card that follows the
//! cursor, the window it is over, and what letting go there does. The point is
//! read from the system, never from a document, and only the window under the
//! cursor may say where in its list the tab would land.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use serde::Deserialize;
use tauri::{AppHandle, Manager, WebviewWindow};
use zephium_app::Command;
use zephium_core::ids::{ItemId, WindowId};

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use self::windows as native;

/// What a window's chrome hears while a tab is carried over it.
const EVENT_TAB_DRAG: &str = "zephium:tab-drag";
const MAX_TITLE_CHARS: usize = 200;
const MAX_NOTE_CHARS: usize = 40;
const MAX_ICON_SIDE: u32 = 64;

/// The card as the source window looks: its words and its colours.
#[derive(Clone, Deserialize, specta::Type)]
pub(crate) struct DragCard {
    /// Empty for a tab with nothing open, which the card names itself.
    pub(crate) title: String,
    /// How many tabs a folder carries, already worded.
    pub(crate) count: Option<String>,
    pub(crate) icon: Option<DragIcon>,
    pub(crate) panel: [u8; 3],
    pub(crate) page: [u8; 3],
    pub(crate) text: [u8; 3],
    pub(crate) muted: [u8; 3],
    pub(crate) line: [u8; 3],
}

/// Straight RGBA rows.
#[derive(Clone, Deserialize, specta::Type)]
pub(crate) struct DragIcon {
    pub(crate) side: u32,
    pub(crate) rgba: Vec<u8>,
}

impl DragCard {
    fn bounded(mut self) -> Self {
        let cut = |text: &mut String, most: usize| {
            if let Some((end, _)) = text.char_indices().nth(most) {
                text.truncate(end);
            }
        };
        cut(&mut self.title, MAX_TITLE_CHARS);
        if let Some(count) = &mut self.count {
            cut(count, MAX_NOTE_CHARS);
        }
        self.icon = self.icon.filter(|icon| {
            (1..=MAX_ICON_SIDE).contains(&icon.side)
                && icon.rgba.len() == (icon.side * icon.side * 4) as usize
        });
        self
    }
}

/// What is under the cursor, to the drag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Over {
    /// The desktop or another program.
    #[default]
    Nothing,
    /// A browser window this tab may go to, its own included.
    Window(String),
    /// A window of another profile, or a private one.
    Closed,
}

/// Where in a window's list a tab let go now would stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Spot {
    on_list: bool,
    before: Option<ItemId>,
}

#[derive(Debug, PartialEq, Eq)]
enum Release {
    Nothing,
    Move {
        window: WindowId,
        before: Option<ItemId>,
    },
    /// Over a window's page: its edge splits, elsewhere a window opens.
    /// `unheard`: the window has not said yet whether this is its list, so
    /// anything outside its page counts as one.
    Page {
        label: String,
        unheard: bool,
    },
    NewWindow,
}

/// `lone`: the tab is all its window holds, and the window travelled with it.
fn release(over: &Over, source: &str, lone: bool, spot: Option<Spot>, aimed: bool) -> Release {
    match over {
        Over::Closed => Release::Nothing,
        Over::Nothing if lone => Release::Nothing,
        Over::Nothing => Release::NewWindow,
        Over::Window(label) => {
            let spot = spot.filter(|_| label != source);
            match spot {
                Some(Spot {
                    on_list: true,
                    before,
                }) => crate::secondary_windows::window_id(label)
                    .map_or(Release::Nothing, |window| Release::Move { window, before }),
                None if label != source => Release::Page {
                    label: label.clone(),
                    unheard: true,
                },
                // A window carried over a page stays where it was put unless
                // an edge of that page asked for the tab.
                _ if lone && (label == source || !aimed) => Release::Nothing,
                _ => Release::Page {
                    label: label.clone(),
                    unheard: false,
                },
            }
        }
    }
}

struct Drag {
    /// Which drag this is, so a window's late answer is not taken for this one.
    number: u32,
    source: String,
    item: ItemId,
    lone: bool,
    /// The other windows that may take the tab.
    takers: Vec<String>,
    card: DragCard,
    over: Over,
    spot: Option<Spot>,
    /// A page edge under the cursor would split.
    aimed: bool,
    #[cfg(target_os = "windows")]
    window: Option<native::Carried>,
}

#[derive(Default)]
pub(crate) struct TabDrag {
    drag: Mutex<Option<Drag>>,
    begun: AtomicU32,
}

impl TabDrag {
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Drag>> {
        self.drag.lock().unwrap_or_else(|error| error.into_inner())
    }
}

fn allowed(caller: &WebviewWindow, command: &'static str) -> bool {
    crate::authorize(caller, crate::CallerPolicy::Main, command)
}

fn tell(app: &AppHandle, label: &str, at: Option<(f64, f64, u32)>) {
    let payload = at.map(|(x, y, drag)| serde_json::json!({ "x": x, "y": y, "drag": drag }));
    let _ = crate::try_emit_to_privileged(app, label, EVENT_TAB_DRAG, &payload);
}

fn preview(app: &AppHandle, label: &str, point: Option<(f64, f64)>) {
    if let Some(shell) = crate::caller::shell_for(app, label) {
        shell.dispatch(Command::DragOver { point });
    }
}

/// Lets a window go of the mark and the split preview it was showing.
fn leave(app: &AppHandle, source: &str, over: &Over) {
    if let Over::Window(label) = over {
        if label != source {
            tell(app, label, None);
        }
        preview(app, label, None);
    }
}

/// Starts carrying `id` out of the caller's window. None where a tab cannot
/// leave its window, so the caller drags it as before; otherwise whether the
/// tab is all that window holds, which a `kept` site never is.
#[tauri::command]
#[specta::specta]
pub(crate) fn tab_drag_start(
    caller: WebviewWindow,
    app: AppHandle,
    id: String,
    kept: bool,
    card: DragCard,
) -> Option<bool> {
    if !allowed(&caller, "tab_drag_start") || !crate::bounded(&id, crate::MAX_ITEM_ID_BYTES) {
        return None;
    }
    let item = ItemId::parse(&id)?;
    let source = caller.label().to_owned();
    #[cfg(target_os = "windows")]
    let takers = crate::secondary_windows::takers(&app, &source);
    #[cfg(not(target_os = "windows"))]
    let takers = None::<(bool, Vec<String>)>;
    let (alone, takers) = takers?;
    let lone = alone && !kept;
    let state = app.try_state::<TabDrag>()?;
    end(&app, true);
    let mut card = card.bounded();
    if card.title.is_empty() {
        card.title = crate::menu_text::label("New Tab");
    }
    let number = state.begun.fetch_add(1, Ordering::Relaxed);
    *state.slot() = Some(Drag {
        number,
        source,
        item,
        lone,
        takers,
        card,
        over: Over::Nothing,
        spot: None,
        aimed: false,
        #[cfg(target_os = "windows")]
        window: None,
    });
    Some(lone)
}

/// The cursor moved. `own`: it is over the caller's own tab lists, which show
/// the drag themselves.
#[tauri::command]
#[specta::specta]
pub(crate) fn tab_drag_move(caller: WebviewWindow, app: AppHandle, own: bool) {
    if !allowed(&caller, "tab_drag_move") {
        return;
    }
    #[cfg(target_os = "windows")]
    native::moved(&app, caller.label(), own);
    #[cfg(not(target_os = "windows"))]
    let _ = (app, own);
}

/// The caller's window says where the carried tab would land in its list.
#[tauri::command]
#[specta::specta]
pub(crate) fn tab_drag_spot(
    caller: WebviewWindow,
    app: AppHandle,
    drag: u32,
    on_list: bool,
    before: Option<String>,
) {
    if !allowed(&caller, "tab_drag_spot") {
        return;
    }
    let before = before
        .filter(|raw| crate::bounded(raw, crate::MAX_ITEM_ID_BYTES))
        .and_then(|raw| ItemId::parse(&raw));
    let Some(state) = app.try_state::<TabDrag>() else {
        return;
    };
    if let Some(held) = state.slot().as_mut() {
        if held.number == drag
            && matches!(&held.over, Over::Window(label) if label == caller.label())
        {
            held.spot = Some(Spot { on_list, before });
        }
    }
    #[cfg(target_os = "windows")]
    native::redraw(&app);
}

/// Lets the tab go. `own`: over the caller's own lists, where the caller
/// places it itself.
#[tauri::command]
#[specta::specta]
pub(crate) fn tab_drag_release(caller: WebviewWindow, app: AppHandle, own: bool) {
    if !allowed(&caller, "tab_drag_release") {
        return;
    }
    #[cfg(target_os = "windows")]
    if !own {
        native::moved(&app, caller.label(), false);
    }
    let Some(state) = app.try_state::<TabDrag>() else {
        return;
    };
    let Some((item, source, action)) = state.slot().as_ref().and_then(|drag| {
        (drag.source == caller.label()).then(|| {
            let action = if own {
                Release::Nothing
            } else {
                release(&drag.over, &drag.source, drag.lone, drag.spot, drag.aimed)
            };
            (drag.item, drag.source.clone(), action)
        })
    }) else {
        return;
    };
    // Read before the drag ends, which takes the card from under the cursor.
    let point = match &action {
        #[cfg(target_os = "windows")]
        Release::Page { label, .. } => native::point_in(&app, label),
        _ => None,
    };
    end(&app, false);
    let (window, command) = match action {
        Release::Nothing => return,
        Release::Move { window, before } => (
            source,
            Command::MoveToWindow {
                item,
                window,
                place: Some(before),
            },
        ),
        Release::Page { label, unheard } => {
            let Some((x, y)) = point.and_then(|(x, y)| crate::window_point(x, y)) else {
                return;
            };
            place_next_window(&app);
            let command = Command::DropInto {
                item,
                x,
                y,
                unheard,
            };
            (label, command)
        }
        Release::NewWindow => {
            place_next_window(&app);
            (source, Command::MoveToNewWindow(item))
        }
    };
    if let Some(shell) = crate::caller::shell_for(&app, &window) {
        let _ = crate::dispatch_operation(&app, &shell, command);
    }
}

#[tauri::command]
#[specta::specta]
pub(crate) fn tab_drag_cancel(caller: WebviewWindow, app: AppHandle) {
    if !allowed(&caller, "tab_drag_cancel") {
        return;
    }
    let mine = app.try_state::<TabDrag>().is_some_and(|state| {
        state
            .slot()
            .as_ref()
            .is_some_and(|drag| drag.source == caller.label())
    });
    if mine {
        end(&app, true);
    }
}

/// The window labelled `label` is closing: a drag out of it is over.
pub(crate) fn window_gone(app: &AppHandle, label: &str) {
    let source = app.try_state::<TabDrag>().is_some_and(|state| {
        let mut slot = state.slot();
        let Some(drag) = slot.as_mut() else {
            return false;
        };
        if matches!(&drag.over, Over::Window(over) if over == label) {
            drag.over = Over::Nothing;
            drag.spot = None;
        }
        drag.source == label
    });
    if source {
        end(app, false);
    }
}

/// The shell says whether letting go on the page under the cursor would split.
/// Said from any thread; the card belongs to the window thread.
pub(crate) fn aimed(app: &AppHandle, aimed: bool) {
    let Some(state) = app.try_state::<TabDrag>() else {
        return;
    };
    let changed = state.slot().as_mut().is_some_and(|drag| {
        let changed = drag.aimed != aimed;
        drag.aimed = aimed;
        changed
    });
    if changed {
        #[cfg(target_os = "windows")]
        {
            let held = app.clone();
            let _ = app.run_on_main_thread(move || native::redraw(&held));
        }
    }
}

fn place_next_window(app: &AppHandle) {
    #[cfg(target_os = "windows")]
    if let Some(point) = native::cursor() {
        crate::secondary_windows::open_next_at(app, point);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app;
}

/// `undo`: given up, so a window that travelled goes back.
fn end(app: &AppHandle, undo: bool) {
    let Some(drag) = app
        .try_state::<TabDrag>()
        .and_then(|state| state.slot().take())
    else {
        return;
    };
    leave(app, &drag.source, &drag.over);
    #[cfg(target_os = "windows")]
    native::finish(app, &drag.source, drag.window, undo);
    #[cfg(not(target_os = "windows"))]
    let _ = undo;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letting_go_follows_what_is_under_the_cursor() {
        let page = |label: &str, unheard: bool| Release::Page {
            label: label.into(),
            unheard,
        };
        let second = Over::Window("window-2".into());
        let own = Over::Window("main".into());
        let id = ItemId::from(7);
        let on_list = Some(Spot {
            on_list: true,
            before: Some(id),
        });
        let off_list = Some(Spot::default());
        let to_second = Release::Move {
            window: crate::secondary_windows::window_id("window-2").unwrap(),
            before: Some(id),
        };
        assert_eq!(release(&second, "main", false, on_list, false), to_second);
        // The only tab of a window joins another list the same way.
        assert_eq!(release(&second, "main", true, on_list, false), to_second);
        assert_eq!(
            release(&second, "main", false, off_list, false),
            page("window-2", false)
        );
        // No answer yet: the shell decides, and the tab is not lost.
        assert_eq!(
            release(&second, "main", false, None, false),
            page("window-2", true)
        );
        assert_eq!(
            release(&second, "main", true, None, false),
            page("window-2", true)
        );
        assert_eq!(
            release(&own, "main", false, None, false),
            page("main", false)
        );
        assert_eq!(
            release(&Over::Nothing, "main", false, None, false),
            Release::NewWindow
        );
        // A window that travelled with its only tab stays where it was put.
        assert_eq!(
            release(&Over::Nothing, "main", true, None, false),
            Release::Nothing
        );
        assert_eq!(
            release(&second, "main", true, off_list, false),
            Release::Nothing
        );
        assert_eq!(
            release(&second, "main", true, off_list, true),
            page("window-2", false)
        );
        assert_eq!(
            release(&Over::Closed, "main", false, on_list, true),
            Release::Nothing
        );
    }

    #[test]
    fn a_card_takes_only_what_it_can_draw() {
        let card = DragCard {
            title: "я".repeat(500),
            count: None,
            icon: Some(DragIcon {
                side: 32,
                rgba: vec![0; 10],
            }),
            panel: [0; 3],
            page: [0; 3],
            text: [0; 3],
            muted: [0; 3],
            line: [0; 3],
        }
        .bounded();
        assert_eq!(card.title.chars().count(), MAX_TITLE_CHARS);
        assert!(card.icon.is_none());
    }
}
