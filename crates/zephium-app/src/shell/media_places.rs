//! Playback across a restart. A page the browser opens again by itself holds
//! its audio and video until the person plays them, at the place they stood.
//! The places are kept on this computer, by tab and without an address, for
//! open tabs that are not private; they go with their tab.

use super::*;
use std::collections::HashMap;
use zephium_core::media::MediaPlace;

const KEY: &str = "tabs.media-places";
/// Most places kept: those of the tabs used last.
const MAX_PLACES: usize = 200;
/// Something this short in front of a longer video on the same page does not
/// take its place, in seconds.
const LONGEST_ADVERT: f64 = 120.0;

#[derive(Default)]
pub(super) struct MediaPlaces {
    /// Tabs nothing has played in since the browser opened their page again.
    held: HashMap<ItemId, url::Url>,
    places: HashMap<ItemId, (url::Url, MediaPlace)>,
    written: String,
    /// Pages opening now were chosen for the launch, not just by the person.
    pub(super) launching: bool,
}

impl Shell {
    /// The session's tabs were just read.
    pub(super) fn restore_media_places(&mut self) {
        let written = self.store.app_setting(KEY).unwrap_or_default();
        let saved: HashMap<String, MediaPlace> = serde_json::from_str(&written).unwrap_or_default();
        self.media_places.written = written;
        for id in self.items.tab_ids() {
            let Some(url) = self.items.tab(id).and_then(|tab| tab.url.clone()) else {
                continue;
            };
            let place = saved.get(&id.to_string()).copied();
            if let Some(place) = place.and_then(MediaPlace::checked) {
                self.media_places.places.insert(id, (url.clone(), place));
            }
            self.media_places.held.insert(id, url);
        }
    }

    pub(super) fn note_launch_pages(&mut self, effects: &[Effect]) {
        if !self.media_places.launching {
            return;
        }
        for effect in effects {
            if let Effect::CreateView { id, url } = effect {
                if let Ok(url) = url::Url::parse(url) {
                    self.media_places.held.insert(*id, url);
                }
            }
        }
    }

    /// Whether a view opening `url` holds its media, and where they stood.
    pub(super) fn quiet_view(&self, id: ItemId, url: &str) -> Option<Option<MediaPlace>> {
        let held = self.media_places.held.get(&id)?;
        (held.as_str() == url).then(|| {
            self.media_places
                .places
                .get(&id)
                .filter(|(page, _)| page == held)
                .map(|(_, place)| *place)
        })
    }

    /// The person sends an open tab to another page.
    pub(super) fn release_media_for(&mut self, id: ItemId, url: &str) {
        if self
            .media_places
            .held
            .get(&id)
            .is_some_and(|held| held.as_str() != url)
        {
            self.release_tab_media(id);
        }
    }

    /// Sound in a tab is sound the person asked for.
    pub(super) fn release_tab_media(&mut self, id: ItemId) {
        if self.media_places.held.remove(&id).is_some() {
            let _ = self.engine.release_media(id);
        }
    }

    /// Notes where the tab's media stands, as its page last reported it.
    pub(super) fn note_media_place(&mut self, id: ItemId) {
        let Some((media, at)) = self.media.reported(id) else {
            return;
        };
        let Some(url) = self.items.tab(id).and_then(|tab| tab.url.clone()) else {
            return;
        };
        if self.media_places.held.contains_key(&id) {
            return;
        }
        let places = &mut self.media_places.places;
        match media.place_after(at.elapsed().as_secs_f64()) {
            Some(place) => {
                let advert = places.get(&id).is_some_and(|(page, kept)| {
                    *page == url
                        && place.duration <= LONGEST_ADVERT
                        && place.duration < kept.duration
                });
                if !advert {
                    places.insert(id, (url, place));
                }
            }
            None if media.ended => {
                places.remove(&id);
            }
            None => {}
        }
    }

    pub(super) fn save_media_places(&mut self) {
        for id in self.items.view_ids() {
            self.note_media_place(id);
        }
        let mut places = std::mem::take(&mut self.media_places.places);
        places.retain(|id, (page, _)| {
            self.items
                .tab(*id)
                .is_some_and(|tab| tab.url.as_ref() == Some(page))
                && self
                    .profile_of_item(*id)
                    .is_some_and(|profile| !self.incognito_profile(profile))
        });
        let mut saved: Vec<_> = places
            .iter()
            .map(|(id, (_, place))| (*id, *place))
            .collect();
        saved.sort_by_key(|(id, _)| {
            let used = self.items.tab(*id).and_then(|tab| tab.last_active_ms);
            (std::cmp::Reverse(used), *id)
        });
        saved.truncate(MAX_PLACES);
        self.media_places.places = places;
        let saved: std::collections::BTreeMap<_, _> = saved
            .into_iter()
            .map(|(id, place)| (id.to_string(), place))
            .collect();
        let written = if saved.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&saved).unwrap_or_default()
        };
        if written != self.media_places.written
            && self.store.set_app_setting(KEY.to_owned(), written.clone())
        {
            self.media_places.written = written;
        }
    }
}
