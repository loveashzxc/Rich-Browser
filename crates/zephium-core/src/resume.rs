//! Where a person stopped reading a long page, so the next visit can offer to
//! go back there. One book per profile: nothing here is written for a private
//! window, and clearing history clears it.
//!
//! An entry remembers the tab that wrote it. That tab is never offered its own
//! place, so a reload, back and forward, and a restored tab stay quiet.

use serde::{Deserialize, Serialize};

use crate::ids::ItemId;

pub const MAX_ENTRIES: usize = 500;
pub const KEEP_SECONDS: i64 = 60 * 24 * 60 * 60;
const MAX_KEY_BYTES: usize = 2048;
/// How far down, in screens, a place is worth remembering.
const DEEP_SCREENS: f64 = 1.5;

/// The address a place is kept under; none for a page that is never offered:
/// not the web, pointing at its own anchor, or a chat or a map, whose
/// scrolling is not reading.
pub fn page_key(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.fragment().is_some()
        || url.len() > MAX_KEY_BYTES
    {
        return None;
    }
    let host = parsed.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    const APPS: [&str; 12] = [
        "web.whatsapp.com",
        "web.telegram.org",
        "discord.com",
        "app.slack.com",
        "messenger.com",
        "teams.microsoft.com",
        "chatgpt.com",
        "claude.ai",
        "gemini.google.com",
        "openstreetmap.org",
        "2gis.ru",
        "maps.apple.com",
    ];
    let map = host.starts_with("maps.")
        || ((host.starts_with("google.") || host.starts_with("yandex."))
            && parsed.path().starts_with("/maps"));
    (!map && !APPS.contains(&host)).then(|| parsed.into())
}

/// A page's scroll as it was read, in its own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMetrics {
    pub offset: f64,
    pub screen: f64,
    pub height: f64,
}

impl ScrollMetrics {
    /// Values come from the page, so anything that is not a sane scroll is
    /// dropped.
    pub fn new(offset: f64, screen: f64, height: f64) -> Option<Self> {
        let sane = |value: f64| value.is_finite() && (0.0..=1e9).contains(&value);
        (sane(offset) && sane(screen) && sane(height) && screen >= 1.0 && height >= screen)
            .then_some(Self {
                offset,
                screen,
                height,
            })
    }

    fn deep(self) -> bool {
        self.offset > self.screen * DEEP_SCREENS
    }

    fn fraction(self) -> f64 {
        (self.offset / (self.height - self.screen).max(1.0)).min(1.0)
    }
}

/// Where to go back to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResumePoint {
    pub offset: f64,
    pub fraction: f64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    page: String,
    tab: String,
    offset: f64,
    fraction: f64,
    at: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ResumeBook {
    entries: Vec<Entry>,
}

impl ResumeBook {
    /// An unreadable book is an empty one: nothing depends on it.
    pub fn parse(stored: &str) -> Self {
        serde_json::from_str(stored).unwrap_or_default()
    }

    pub fn to_stored(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Takes in what a tab shows now; true when the book changed.
    pub fn note(&mut self, page: &str, tab: ItemId, scroll: ScrollMetrics, now: i64) -> bool {
        let tab = tab.to_string();
        let held = self.entries.iter().position(|entry| entry.page == page);
        if !scroll.deep() {
            // Only its own writer scrolling back up forgets a place: a fresh
            // visit starts at the top before the offer is taken.
            return match held {
                Some(at) if self.entries[at].tab == tab => {
                    self.entries.remove(at);
                    true
                }
                _ => false,
            };
        }
        if let Some(at) = held {
            let entry = &self.entries[at];
            if entry.tab == tab && (entry.offset - scroll.offset).abs() < 1.0 {
                return false;
            }
            self.entries.remove(at);
        }
        self.entries.push(Entry {
            page: page.to_owned(),
            tab,
            offset: scroll.offset,
            fraction: scroll.fraction(),
            at: now,
        });
        self.entries
            .retain(|entry| now.saturating_sub(entry.at) <= KEEP_SECONDS);
        if self.entries.len() > MAX_ENTRIES {
            self.entries.drain(..self.entries.len() - MAX_ENTRIES);
        }
        true
    }

    pub fn offer(&self, page: &str, tab: ItemId, now: i64) -> Option<ResumePoint> {
        let tab = tab.to_string();
        self.entries
            .iter()
            .find(|entry| entry.page == page)
            .filter(|entry| entry.tab != tab && now.saturating_sub(entry.at) <= KEEP_SECONDS)
            .map(|entry| ResumePoint {
                offset: entry.offset,
                fraction: entry.fraction,
            })
    }

    /// Forgets the pages at these addresses; true when any was held.
    pub fn forget(&mut self, urls: &[String]) -> bool {
        let pages: std::collections::HashSet<String> = urls
            .iter()
            .filter_map(|url| {
                let mut parsed = url::Url::parse(url).ok()?;
                parsed.set_fragment(None);
                Some(parsed.into())
            })
            .collect();
        let held = self.entries.len();
        self.entries.retain(|entry| !pages.contains(&entry.page));
        self.entries.len() != held
    }

    /// Forgets what was written at or after `since`, or everything.
    pub fn clear(&mut self, since: Option<i64>) -> bool {
        let held = self.entries.len();
        self.entries
            .retain(|entry| since.is_some_and(|since| entry.at < since));
        self.entries.len() != held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll(offset: f64) -> ScrollMetrics {
        ScrollMetrics::new(offset, 800.0, 10_000.0).unwrap()
    }

    #[test]
    fn a_deep_place_is_offered_to_another_tab_only() {
        let (mine, other) = (ItemId::from(1), ItemId::from(2));
        let page = "https://a.example/long";
        let mut book = ResumeBook::default();
        assert!(
            !book.note(page, mine, scroll(1_000.0), 10),
            "not deep enough"
        );
        assert!(book.note(page, mine, scroll(4_600.0), 10));
        assert!(!book.note(page, mine, scroll(4_600.0), 11), "unchanged");
        assert_eq!(book.offer(page, mine, 12), None);
        assert_eq!(book.offer(page, other, 12).unwrap().fraction, 0.5);
        assert!(!book.note(page, other, scroll(0.0), 13), "a fresh visit");
        assert!(
            book.note(page, mine, scroll(0.0), 14),
            "read back to the top"
        );
        assert_eq!(book.offer(page, other, 15), None);
    }

    #[test]
    fn places_are_bounded_expire_and_are_forgotten_with_history() {
        let (mine, other) = (ItemId::from(1), ItemId::from(2));
        let mut book = ResumeBook::default();
        for number in 0..=MAX_ENTRIES {
            book.note(
                &format!("https://a.example/{number}"),
                mine,
                scroll(2_000.0),
                number as i64,
            );
        }
        assert_eq!(book.offer("https://a.example/0", other, 600), None);
        assert!(book.offer("https://a.example/1", other, 600).is_some());
        assert_eq!(
            book.offer("https://a.example/1", other, KEEP_SECONDS + 2),
            None
        );
        assert!(book.forget(&["https://a.example/1#part".into()]));
        assert_eq!(book.offer("https://a.example/1", other, 600), None);
        assert!(book.clear(Some(100)));
        assert!(book.offer("https://a.example/99", other, 600).is_some());
        assert_eq!(book.offer("https://a.example/100", other, 600), None);
        assert!(book.clear(None));
        let again = ResumeBook::parse(&book.to_stored());
        assert!(again.entries.is_empty());
        assert!(ResumeBook::parse("not json").entries.is_empty());
    }

    #[test]
    fn anchors_chats_maps_and_other_schemes_are_never_kept() {
        assert_eq!(
            page_key("https://a.example/x?y=1").as_deref(),
            Some("https://a.example/x?y=1")
        );
        for refused in [
            "https://a.example/x#part",
            "file:///c:/x",
            "https://web.telegram.org/k/",
            "https://www.google.com/maps/place/x",
            "https://maps.google.com/",
            "https://yandex.ru/maps/213",
        ] {
            assert_eq!(page_key(refused), None, "{refused}");
        }
        assert!(ScrollMetrics::new(f64::NAN, 800.0, 900.0).is_none());
        assert!(ScrollMetrics::new(0.0, 0.0, 900.0).is_none());
        assert!(ScrollMetrics::new(0.0, 900.0, 800.0).is_none());
    }
}
