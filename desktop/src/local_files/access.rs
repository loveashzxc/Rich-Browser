//! What one open page asked for beside itself and what it went without. Kept in
//! memory only, bounded, and never written to the log.
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use zephium_core::local_file::{covers, name_key, neighbour, Neighbour, Refusal, Scope, Use};

/// Different names, found or not: a page could otherwise try names out forever.
const MAX_NAMES: usize = 300;
const MAX_REQUESTS: u32 = 1000;
const MAX_BYTES: u64 = 128 * 1024 * 1024;

/// The names the person saw when they agreed.
pub(super) type Listed = Arc<BTreeSet<String>>;

#[derive(Clone, Debug, Serialize, specta::Type)]
pub(crate) struct LocalFileMiss {
    name: String,
    reason: Refusal,
}
#[derive(Clone, Debug, Serialize, specta::Type)]
pub(crate) struct LocalFileLink {
    pub site: String,
    pub address: String,
}
/// What the strip over the page says.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub(crate) struct LocalFileAccess {
    folder: String,
    scope: Scope,
    granted: bool,
    wanted: Vec<String>,
    missed: Vec<LocalFileMiss>,
    /// The page asked for more than is kept here.
    more: bool,
    pub link: Option<LocalFileLink>,
}

pub(super) struct Ledger {
    base: String,
    folder: String,
    scope: Scope,
    granted: Option<Listed>,
    names: BTreeMap<String, (String, Option<Refusal>)>,
    requests: u32,
    left: u64,
    more: bool,
}
impl Ledger {
    pub fn new(base: String, folder: String, scope: Scope, granted: Option<Listed>) -> Self {
        Self {
            base,
            folder,
            scope,
            granted,
            names: BTreeMap::new(),
            requests: 0,
            left: MAX_BYTES,
            more: false,
        }
    }
    pub fn granted(&self) -> bool {
        self.granted.is_some()
    }
    pub fn folder(&self) -> &str {
        &self.folder
    }
    /// Bytes the page may still take.
    pub fn left(&self) -> u64 {
        self.left
    }
    /// Settles one read: the bytes are the page's only if they still fit.
    pub fn settle(&mut self, name: &str, read: Result<Vec<u8>, Refusal>) -> Option<Vec<u8>> {
        let data = read.and_then(|data| {
            self.left = self
                .left
                .checked_sub(data.len() as u64)
                .ok_or(Refusal::Limit)?;
            Ok(data)
        });
        self.note(name, data.as_ref().err().copied());
        data.ok()
    }
    /// The browser asks for this by itself, whatever the page holds.
    fn automatic(&self, address: &str) -> bool {
        self.base
            .strip_suffix("p/")
            .and_then(|site| address.strip_prefix(site))
            == Some("favicon.ico")
    }
    fn spend(&mut self) -> bool {
        self.requests = self.requests.saturating_add(1);
        if self.requests > MAX_REQUESTS {
            self.more = true;
        }
        self.requests <= MAX_REQUESTS
    }
    /// Remembers the outcome for a name; the latest one stands.
    pub fn note(&mut self, name: &str, refusal: Option<Refusal>) -> bool {
        let key = name_key(name);
        // The made-up address is nobody's business, whatever form a page gives it.
        let own = self.base.split('/').nth(2).unwrap_or("");
        if key.contains(own) {
            return false;
        }
        if !self.names.contains_key(&key) && self.names.len() >= MAX_NAMES {
            self.more = true;
            return false;
        }
        self.names.insert(key, (name.to_owned(), refusal));
        true
    }
    /// A request the page made. Gives the file to read, if it may be read.
    pub fn ask(&mut self, address: &str, usage: Use) -> Option<Neighbour> {
        if self.automatic(address) || !self.spend() {
            return None;
        }
        let file = match neighbour(&self.base, address) {
            Ok(file) => file,
            Err((name, reason)) => {
                self.note(&name, Some(reason));
                return None;
            }
        };
        let refusal = if file.usage != usage {
            Some(Refusal::Kind)
        } else if self
            .granted
            .as_ref()
            .is_some_and(|listed| !covers(self.scope, listed, &file.path))
        {
            Some(Refusal::Unlisted)
        } else {
            None
        };
        (self.note(&file.path, refusal) && refusal.is_none() && self.granted()).then_some(file)
    }
    /// A report of something the page's own policy stopped before it was asked for.
    pub fn report(&mut self, body: &[u8]) {
        if let Ok(report) = serde_json::from_slice::<serde_json::Value>(body) {
            if let Some(address) = report["csp-report"]["blocked-uri"].as_str() {
                self.refuse(address, Refusal::Kind);
            }
        }
    }
    /// A page inside the page, or a move to a file beside it: never opened.
    pub fn blocked(&mut self, address: &str) {
        self.refuse(address, Refusal::Page);
    }
    /// Only the name and the reason are kept.
    fn refuse(&mut self, address: &str, refusal: Refusal) {
        let web = address.starts_with("https://") || address.starts_with("http://");
        if !web || self.automatic(address) || !self.spend() {
            return;
        }
        let (name, reason) = match neighbour(&self.base, address) {
            Ok(Neighbour { path, .. }) | Err((path, Refusal::Kind)) => (path, refusal),
            Err(refused) => refused,
        };
        // What the person is still asked about stays in the question.
        if refusal == Refusal::Page && self.granted() || !self.names.contains_key(&name_key(&name))
        {
            self.note(&name, Some(reason));
        }
    }
    /// What the person agrees to: nothing, where nothing may be offered.
    pub fn offer(&self) -> Option<Listed> {
        let wanted: BTreeSet<String> = self
            .names
            .iter()
            .filter(|(_, (_, refusal))| refusal.is_none())
            .map(|(key, _)| key.clone())
            .collect();
        (!self.granted() && self.scope != Scope::Never && !wanted.is_empty())
            .then(|| Arc::new(wanted))
    }
    pub fn view(&self) -> LocalFileAccess {
        let names = self.names.values();
        LocalFileAccess {
            folder: self
                .folder
                .trim_end_matches('\\')
                .rsplit('\\')
                .next()
                .unwrap_or("")
                .to_owned(),
            scope: self.scope,
            granted: self.granted(),
            wanted: names
                .clone()
                .filter(|(_, refusal)| refusal.is_none())
                .map(|(name, _)| name.clone())
                .collect(),
            missed: names
                .filter_map(|(name, refusal)| {
                    refusal.map(|reason| LocalFileMiss {
                        name: name.clone(),
                        reason,
                    })
                })
                .collect(),
            more: self.more,
            link: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "https://ab.invalid/p/";
    fn ledger(scope: Scope, listed: Option<&[&str]>) -> Ledger {
        let listed = listed.map(|names| Arc::new(names.iter().map(|n| name_key(n)).collect()));
        Ledger::new(BASE.into(), r"D:\Сайт".into(), scope, listed)
    }
    fn at(name: &str) -> String {
        format!("{BASE}{name}")
    }
    fn missed(ledger: &Ledger) -> Vec<(String, Refusal)> {
        let list = ledger.view().missed.into_iter();
        list.map(|m| (m.name, m.reason)).collect()
    }
    #[test]
    fn nothing_is_read_before_the_person_agrees() {
        let mut page = ledger(Scope::Folder, None);
        assert!(page.offer().is_none());
        assert!(page.ask(&at("a.css"), Use::Style).is_none());
        assert!(page.ask(&at("b.json"), Use::Script).is_none());
        let view = page.view();
        assert_eq!((view.folder.as_str(), view.granted), ("Сайт", false));
        assert_eq!(view.wanted, ["a.css"]);
        assert_eq!(missed(&page), [("b.json".into(), Refusal::Kind)]);
        assert_eq!(page.offer().unwrap().len(), 1);
        let mut home = ledger(Scope::Never, None);
        home.ask(&at("a.css"), Use::Style);
        assert!(home.offer().is_none());
    }
    #[test]
    fn a_file_is_given_only_for_the_use_its_kind_has() {
        let mut page = ledger(Scope::Folder, Some(&[]));
        for usage in [Use::Font, Use::Script, Use::Style] {
            assert!(page.ask(&at("a.png"), usage).is_none());
        }
        assert_eq!(missed(&page), [("a.png".into(), Refusal::Kind)]);
        assert!(page.ask(&at("a.png"), Use::Image).is_some());
        assert!(missed(&page).is_empty());
        assert!(page.offer().is_none());
    }
    #[test]
    fn a_name_that_was_not_shown_stays_closed_in_a_shared_folder() {
        let mut page = ledger(Scope::Listed, Some(&["a.css", r"a_files\b.js"]));
        assert!(page.ask(&at("a.css"), Use::Style).is_some());
        assert!(page.ask(&at("a_files/new.js"), Use::Script).is_some());
        assert!(page.ask(&at("passport.png"), Use::Image).is_none());
        assert_eq!(missed(&page), [("passport.png".into(), Refusal::Unlisted)]);
    }
    #[test]
    fn names_and_requests_are_bounded_whether_found_or_not() {
        for listed in [None, Some(&[][..])] {
            let mut page = ledger(Scope::Folder, listed);
            for i in 0..MAX_NAMES + 50 {
                let file = page.ask(&at(&format!("{i}.png")), Use::Image);
                assert_eq!(file.is_some(), listed.is_some() && i < MAX_NAMES);
                page.note(&format!("{i}.png"), Some(Refusal::Missing));
            }
            let view = page.view();
            assert_eq!((view.missed.len(), view.more), (MAX_NAMES, true));
        }
        let mut page = ledger(Scope::Folder, Some(&[]));
        let given = (0..MAX_REQUESTS + 9).filter(|_| page.ask(&at("a.png"), Use::Image).is_some());
        assert_eq!(given.count(), MAX_REQUESTS as usize);
        let whole = vec![0; MAX_BYTES as usize];
        assert!(page.settle("a.png", Ok(whole)).is_some());
        assert!(page.settle("b.png", Ok(vec![0])).is_none());
        assert!(page.settle("c.png", Err(Refusal::Link)).is_none());
        assert_eq!(
            missed(&page),
            [
                ("b.png".into(), Refusal::Limit),
                ("c.png".into(), Refusal::Link)
            ]
        );
    }
    #[test]
    fn a_move_to_a_file_beside_the_page_is_named() {
        let mut page = ledger(Scope::Folder, None);
        page.ask(&at("a.png"), Use::Image);
        page.blocked(&at("a.png"));
        assert_eq!(page.view().wanted, ["a.png"], "still to be agreed to");
        let mut page = ledger(Scope::Folder, Some(&[]));
        assert!(page.ask(&at("a.png"), Use::Image).is_some());
        page.blocked(&at("a.png"));
        page.blocked(&at("next.html#part"));
        page.blocked("https://ab.invalid/up.html");
        assert_eq!(
            missed(&page),
            [
                ("a.png".into(), Refusal::Page),
                ("next.html".into(), Refusal::Page),
                ("up.html".into(), Refusal::Outside),
            ]
        );
        assert!(page.ask(&at("a.png"), Use::Image).is_some());
        assert!(missed(&page).iter().all(|(name, _)| name != "a.png"));
    }
    #[test]
    fn a_report_only_adds_a_reason() {
        let mut page = ledger(Scope::Folder, None);
        page.ask(&at("a.js"), Use::Script);
        let report = |uri: &str| format!(r#"{{"csp-report":{{"blocked-uri":"{uri}"}}}}"#);
        for uri in [
            &at("a.js"),
            &at("data.json"),
            "https://ab.invalid/up.css",
            "https://cdn.example/x.js?token=1",
            "https://ab.invalid/favicon.ico",
            "https://ab.invalid",
            "http://ab.invalid/p/a.png",
            "https://ab.invalid:8/p/a.png",
            "eval",
            "inline",
            "blob",
        ] {
            page.report(report(uri).as_bytes());
        }
        for frame in ["about:blank", "data:text/html,x", &at("next.html")] {
            page.blocked(frame);
        }
        page.report(b"{");
        page.report(b"[]");
        assert_eq!(page.view().wanted, ["a.js"]);
        assert_eq!(
            missed(&page),
            [
                ("data.json".into(), Refusal::Kind),
                ("https://cdn.example/x.js".into(), Refusal::Internet),
                ("next.html".into(), Refusal::Page),
                ("up.css".into(), Refusal::Outside),
            ]
        );
    }
}
