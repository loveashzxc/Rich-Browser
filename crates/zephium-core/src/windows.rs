//! Windows are runtime entities projecting the one authoritative state.
//! Active tab and split tree are per-window, and a tab is in one window.

use std::collections::HashMap;

use crate::geometry::Size;
use crate::ids::{ItemId, ProfileId, SpaceId, WindowId};
use crate::layout::{Metrics, Mode};
use crate::split::Pane;

/// The first window's id, known before the window exists.
pub const FIRST_WINDOW: WindowId = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowKind {
    Main,
    App { origin: String },
}

#[derive(Debug)]
pub struct Window {
    pub id: WindowId,
    pub kind: WindowKind,
    pub profile: ProfileId,
    pub space: SpaceId,
    pub mode: Mode,
    pub size: Size,
    pub metrics: Metrics,
    /// An admitted request to keep the hidden card raised, not native completion.
    pub sidebar_peek: bool,
    pub active: Option<ItemId>,
    pub splits: Option<Pane>,
}

/// What [`Windows::act_for`] replaced.
#[must_use = "give it back to restore the window acted for before"]
pub struct Acting(Option<WindowId>);

#[derive(Default)]
pub struct Windows {
    order: Vec<WindowId>,
    map: HashMap<WindowId, Window>,
    /// The window the person is using.
    front: Option<WindowId>,
    /// The window whose command is being handled; an ambient event has none.
    commanding: Option<WindowId>,
    /// Tabs that live outside the first window.
    elsewhere: HashMap<ItemId, WindowId>,
    next: WindowId,
}

impl Windows {
    pub fn create(
        &mut self,
        kind: WindowKind,
        profile: ProfileId,
        space: SpaceId,
        size: Size,
    ) -> WindowId {
        self.next += 1;
        let id = self.next;
        self.map.insert(
            id,
            Window {
                id,
                kind,
                profile,
                space,
                mode: Mode::Sidebar,
                size,
                metrics: Metrics::default(),
                sidebar_peek: false,
                active: None,
                splits: None,
            },
        );
        self.order.push(id);
        self.front = Some(id);
        id
    }

    /// Removes a window that is neither in front nor acting. Tabs still in
    /// it return to the first window.
    pub fn remove(&mut self, id: WindowId) -> Option<Window> {
        if self.front == Some(id) || self.commanding == Some(id) {
            return None;
        }
        self.order.retain(|window| *window != id);
        self.elsewhere.retain(|_, window| *window != id);
        self.map.remove(&id)
    }

    pub fn get(&self, id: WindowId) -> Option<&Window> {
        self.map.get(&id)
    }

    pub fn get_mut(&mut self, id: WindowId) -> Option<&mut Window> {
        self.map.get_mut(&id)
    }

    /// The window a command acts in: the one it came from, or the one in
    /// front when it came from none.
    pub fn current(&self) -> Option<&Window> {
        self.commanding
            .or(self.front)
            .and_then(|id| self.map.get(&id))
    }

    pub fn current_mut(&mut self) -> Option<&mut Window> {
        self.commanding
            .or(self.front)
            .and_then(|id| self.map.get_mut(&id))
    }

    /// The window the person is using, whatever is being handled.
    pub fn front(&self) -> Option<&Window> {
        self.front.and_then(|id| self.map.get(&id))
    }

    /// False for a window that does not exist; the front one then stays.
    pub fn set_front(&mut self, id: WindowId) -> bool {
        let known = self.map.contains_key(&id);
        if known {
            self.front = Some(id);
        }
        known
    }

    /// Acts for `id` until the returned value goes back to [`Self::restore`].
    /// None, changing nothing, for a window that does not exist.
    pub fn act_for(&mut self, id: WindowId) -> Option<Acting> {
        self.map
            .contains_key(&id)
            .then(|| Acting(self.commanding.replace(id)))
    }

    /// Acts for no window at all, so that [`Self::current`] is none: for a
    /// report about a tab that is gone, which must not land in the front one.
    pub fn act_for_none(&mut self) -> Acting {
        // Window ids start at one.
        Acting(self.commanding.replace(FIRST_WINDOW - 1))
    }

    pub fn restore(&mut self, previous: Acting) {
        self.commanding = previous.0;
    }

    /// The window a tab lives in. Every tab is in exactly one.
    pub fn owner_of(&self, item: ItemId) -> Option<WindowId> {
        self.elsewhere
            .get(&item)
            .or_else(|| self.order.first())
            .copied()
    }

    /// The window a tab's page reports into: the one showing it, else the one
    /// it lives in.
    pub fn window_of(&self, item: ItemId) -> Option<WindowId> {
        self.iter()
            .find(|window| {
                window.active == Some(item)
                    || window
                        .splits
                        .as_ref()
                        .is_some_and(|splits| splits.tabs().contains(&item))
            })
            .map(|window| window.id)
            .or_else(|| self.owner_of(item))
    }

    /// False, leaving the tab where it is, for a window that does not exist.
    pub fn move_item(&mut self, item: ItemId, to: WindowId) -> bool {
        if !self.map.contains_key(&to) {
            return false;
        }
        if self.order.first() == Some(&to) {
            self.elsewhere.remove(&item);
        } else {
            self.elsewhere.insert(item, to);
        }
        true
    }

    /// Iterates logical windows in stable creation order.
    pub fn iter(&self) -> impl Iterator<Item = &Window> {
        self.order.iter().filter_map(|id| self.map.get(id))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Window> {
        self.map.values_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ProfileId, SpaceId};

    fn two() -> (Windows, WindowId, WindowId) {
        let mut windows = Windows::default();
        let profile = ProfileId::generate();
        let space = SpaceId::generate();
        let main = windows.create(WindowKind::Main, profile, space, Size::new(800.0, 600.0));
        let second = windows.create(WindowKind::Main, profile, space, Size::new(400.0, 300.0));
        (windows, main, second)
    }

    #[test]
    fn a_new_window_comes_in_front_and_the_front_one_cannot_be_removed() {
        let (mut windows, main, second) = two();
        assert_eq!(main, FIRST_WINDOW);
        assert_ne!(main, second);
        assert_eq!(windows.front().map(|window| window.id), Some(second));
        assert!(windows.remove(second).is_none());
        assert!(windows.remove(main).is_some());
        assert_eq!(windows.iter().count(), 1);
        assert_eq!(windows.current().map(|window| window.id), Some(second));
    }

    #[test]
    fn a_command_acts_in_its_own_window_and_an_unknown_one_is_refused() {
        let (mut windows, main, second) = two();
        let acting = windows.act_for(main).unwrap();
        assert_eq!(windows.current().map(|window| window.id), Some(main));
        assert_eq!(windows.front().map(|window| window.id), Some(second));
        assert!(windows.remove(main).is_none());
        assert!(windows.act_for(second + 1).is_none());
        assert_eq!(windows.current().map(|window| window.id), Some(main));
        windows.restore(acting);
        assert_eq!(windows.current().map(|window| window.id), Some(second));
        let acting = windows.act_for_none();
        assert!(windows.current().is_none());
        windows.restore(acting);
        assert!(!windows.set_front(second + 1));
        assert!(windows.set_front(main));
        assert_eq!(windows.current().map(|window| window.id), Some(main));
    }

    #[test]
    fn a_tab_is_in_exactly_one_window() {
        let (mut windows, main, second) = two();
        let tab = ItemId::generate();
        assert_eq!(windows.owner_of(tab), Some(main));
        windows.get_mut(second).unwrap().active = Some(tab);
        assert_eq!(windows.window_of(tab), Some(second));
        windows.get_mut(second).unwrap().active = None;
        assert_eq!(windows.window_of(tab), Some(main));
        assert!(windows.move_item(tab, second));
        assert_eq!(windows.owner_of(tab), Some(second));
        assert!(!windows.move_item(tab, second + 1));
        assert_eq!(windows.owner_of(tab), Some(second));
        assert!(windows.move_item(tab, main));
        assert_eq!(windows.owner_of(tab), Some(main));
        assert!(windows.move_item(tab, second));
        assert!(windows.set_front(main));
        assert!(windows.remove(second).is_some());
        assert_eq!(windows.owner_of(tab), Some(main));
    }
}
