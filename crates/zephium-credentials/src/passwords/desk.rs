//! What waits for the person: one fill in progress, and what each tab has
//! submitted. It decides nothing about pages and touches no storage. It only
//! makes sure an answer still belongs to the question that was asked.
//!
//! No password is kept here. A submitted one goes straight to
//! [`PasswordStore::review_submission`](super::PasswordStore::review_submission),
//! which seals it, and only the sealed review waits.
use super::{EntryRevision, PasswordKey, PendingSave, SaveMode, SiteOrigin, StoreIdentity};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The name from the first page of a two-step sign-in.
const STEP_LIFE: Duration = Duration::from_secs(300);
/// From submitting until the site has shown whether it worked.
const SETTLE_LIFE: Duration = Duration::from_secs(60);
/// From then on, for the person to answer.
const OFFER_LIFE: Duration = Duration::from_secs(120);
/// The account list and Windows Hello together.
const FILL_LIFE: Duration = Duration::from_secs(150);
const MAX_TABS: usize = 64;

/// One tab of one profile. `T` is the caller's own tab identity, which must
/// never be reused for another tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place<T> {
    /// The tab.
    pub tab: T,
    /// The profile whose vault answers.
    pub scope: StoreIdentity,
}

/// A login to review in the vault right away. Deliberately without `Debug`.
pub struct Submitted {
    /// Names the question when the review comes back.
    pub id: u64,
    /// The account, at the site it was typed for.
    pub key: PasswordKey,
    /// Moves into the vault's review.
    pub secret: Zeroizing<String>,
}

/// A fill the person chose and Windows Hello approved.
pub struct Approved<D> {
    /// The page's form, as it was when the person asked.
    pub document: D,
    /// The exact account they chose.
    pub key: PasswordKey,
}

struct Step<T> {
    place: Place<T>,
    origin: SiteOrigin,
    username: String,
    until: Instant,
}

struct Offer<T> {
    id: u64,
    place: Place<T>,
    origin: SiteOrigin,
    review: Option<PendingSave>,
    settled: bool,
    until: Instant,
}

struct Fill<T, D> {
    id: u64,
    place: Place<T>,
    document: D,
    accounts: Vec<EntryRevision>,
    chosen: Option<PasswordKey>,
    until: Instant,
}

/// See the module's documentation. `D` is the engine's own one-use ticket.
pub struct PasswordDesk<T, D> {
    serial: u64,
    fill: Option<Fill<T, D>>,
    steps: Vec<Step<T>>,
    offers: Vec<Offer<T>>,
}

impl<T, D> Default for PasswordDesk<T, D> {
    fn default() -> Self {
        Self {
            serial: 0,
            fill: None,
            steps: Vec::new(),
            offers: Vec::new(),
        }
    }
}

impl<T: Clone + PartialEq, D> PasswordDesk<T, D> {
    fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    fn expire(&mut self, now: Instant) {
        self.steps.retain(|step| now < step.until);
        self.offers.retain(|offer| now < offer.until);
        self.fill.take_if(|fill| now >= fill.until);
    }

    /// The person asked to fill this form. Replaces any earlier question.
    /// `None` when there is nothing to choose from.
    pub fn ask(
        &mut self,
        place: Place<T>,
        origin: &SiteOrigin,
        document: D,
        accounts: Vec<EntryRevision>,
        now: Instant,
    ) -> Option<u64> {
        self.fill = None;
        let sound = accounts
            .iter()
            .all(|account| account.scope == place.scope && account.key.origin() == origin);
        if accounts.is_empty() || !sound {
            return None;
        }
        let id = self.next();
        self.fill = Some(Fill {
            id,
            place,
            document,
            accounts,
            chosen: None,
            until: now + FILL_LIFE,
        });
        Some(id)
    }

    /// The person picked an account. Its revision goes to Windows Hello; the
    /// choice cannot be changed any more.
    pub fn choose(&mut self, id: u64, account: usize, now: Instant) -> Option<EntryRevision> {
        self.expire(now);
        let fill = self.fill.as_mut().filter(|fill| fill.id == id)?;
        if fill.chosen.is_some() {
            return None;
        }
        let revision = fill.accounts.get(account)?.clone();
        fill.chosen = Some(revision.key.clone());
        Some(revision)
    }

    /// Windows Hello agreed. `here` is where the person is now. Anything but
    /// the same tab and profile ends the fill.
    pub fn approve(&mut self, id: u64, here: &Place<T>, now: Instant) -> Option<Approved<D>> {
        self.expire(now);
        let fill = self.fill.take_if(|fill| fill.id == id)?;
        let key = fill.chosen?;
        (fill.place == *here).then_some(Approved {
            document: fill.document,
            key,
        })
    }

    /// The person dismissed the list or Windows Hello, moved to another tab
    /// or profile, or the page went elsewhere.
    pub fn cancel_fill(&mut self) {
        self.fill = None;
    }

    /// The first page of a two-step sign-in was submitted.
    pub fn step(&mut self, place: Place<T>, origin: SiteOrigin, username: String, now: Instant) {
        self.expire(now);
        self.steps.retain(|step| step.place.tab != place.tab);
        if self.steps.len() >= MAX_TABS {
            self.steps.remove(0);
        }
        self.steps.push(Step {
            place,
            origin,
            username,
            until: now + STEP_LIFE,
        });
    }

    /// A password was submitted. It replaces what this tab had waiting.
    /// `None` when nobody can tell whose password it is.
    pub fn submitted(
        &mut self,
        place: Place<T>,
        origin: SiteOrigin,
        username: String,
        secret: Zeroizing<String>,
        now: Instant,
    ) -> Option<Submitted> {
        self.expire(now);
        self.offers.retain(|offer| offer.place.tab != place.tab);
        let username = if username.is_empty() {
            let step = self
                .steps
                .iter()
                .find(|step| step.place == place && step.origin == origin)?;
            step.username.clone()
        } else {
            username
        };
        let key = PasswordKey::new(origin.as_str(), &username).filter(|_| !username.is_empty())?;
        if self.offers.len() >= MAX_TABS {
            self.offers.remove(0);
        }
        let id = self.next();
        self.offers.push(Offer {
            id,
            place,
            origin,
            review: None,
            settled: false,
            until: now + SETTLE_LIFE,
        });
        Some(Submitted { id, key, secret })
    }

    /// The vault's answer. `None` ends it: already saved, or unavailable.
    pub fn reviewed(&mut self, id: u64, review: Option<PendingSave>) {
        let Some(at) = self.offers.iter().position(|offer| offer.id == id) else {
            return;
        };
        match review.filter(|review| review.belongs_to(&self.offers[at].place.scope)) {
            Some(review) => self.offers[at].review = Some(review),
            None => {
                self.offers.remove(at);
            }
        }
    }

    /// The tab finished loading another document. `asks` is whether it shows
    /// a password field again, which at the same site means the site did not
    /// accept the password. When the page could not say, nothing is offered.
    pub fn loaded(
        &mut self,
        place: &Place<T>,
        origin: Option<&SiteOrigin>,
        asks: Option<bool>,
        now: Instant,
    ) {
        self.offers.retain(|offer| {
            let accepted = match asks {
                Some(asks) => !asks || origin != Some(&offer.origin),
                None => false,
            };
            offer.settled || offer.place != *place || accepted
        });
        self.settle(place, now, |_| true);
    }

    /// The submitted form left the page, which stayed.
    pub fn settled(&mut self, place: &Place<T>, origin: &SiteOrigin, now: Instant) {
        self.settle(place, now, |offer| offer.origin == *origin);
    }

    fn settle(&mut self, place: &Place<T>, now: Instant, which: impl Fn(&Offer<T>) -> bool) {
        self.expire(now);
        for offer in &mut self.offers {
            if offer.place == *place && !offer.settled && which(offer) {
                offer.settled = true;
                offer.until = now + OFFER_LIFE;
            }
        }
    }

    /// What to show over this tab, if anything.
    pub fn offer(
        &mut self,
        place: &Place<T>,
        now: Instant,
    ) -> Option<(u64, &PasswordKey, SaveMode)> {
        self.expire(now);
        let offer = self
            .offers
            .iter()
            .find(|offer| offer.place == *place && offer.settled)?;
        let review = offer.review.as_ref()?;
        Some((offer.id, review.key(), review.mode()))
    }

    /// The person said yes to exactly the offer they were shown.
    pub fn confirm(&mut self, id: u64, here: &Place<T>, now: Instant) -> Option<PendingSave> {
        self.offer(here, now).filter(|(shown, ..)| *shown == id)?;
        let at = self.offers.iter().position(|offer| offer.id == id)?;
        self.offers.remove(at).review
    }

    /// The person said no.
    pub fn dismiss(&mut self, id: u64) {
        self.offers.retain(|offer| offer.id != id);
    }

    /// The tab closed or moved to another profile.
    pub fn forget(&mut self, tab: &T) {
        self.steps.retain(|step| step.place.tab != *tab);
        self.offers.retain(|offer| offer.place.tab != *tab);
        self.fill.take_if(|fill| fill.place.tab == *tab);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PasswordStore, StoreError};
    use super::*;

    type Desk = PasswordDesk<u32, &'static str>;

    struct Vault {
        store: PasswordStore,
        _folder: tempfile::TempDir,
    }

    fn scope(name: &str) -> StoreIdentity {
        StoreIdentity::new(name).unwrap()
    }

    fn place(tab: u32) -> Place<u32> {
        Place {
            tab,
            scope: scope("synthetic-A"),
        }
    }

    fn site(address: &str) -> SiteOrigin {
        SiteOrigin::parse(address).unwrap()
    }

    fn secret(text: &str) -> Zeroizing<String> {
        Zeroizing::new(text.to_owned())
    }

    fn vault() -> Vault {
        let folder = tempfile::tempdir().unwrap();
        let store =
            PasswordStore::open(&folder.path().join("test.sqlite"), scope("synthetic-A")).unwrap();
        Vault {
            store,
            _folder: folder,
        }
    }

    impl Vault {
        fn add(&mut self, address: &str, name: &str, text: &str) {
            self.store
                .save(address, name, secret(text), "", SaveMode::Add)
                .unwrap();
        }

        /// Submits and reviews, as the host does.
        fn submit(&self, desk: &mut Desk, tab: u32, name: &str, text: &str, now: Instant) -> bool {
            let at = site("https://a.test");
            let Some(sent) = desk.submitted(place(tab), at, name.into(), secret(text), now) else {
                return false;
            };
            let review = self.store.review_submission(sent.key, sent.secret).unwrap();
            let asked = review.is_some();
            desk.reviewed(sent.id, review);
            asked
        }
    }

    #[test]
    fn a_fill_ends_with_the_place_time_or_choice_it_was_asked_in() {
        let mut vault = vault();
        vault.add("https://a.test", "ann", "one");
        vault.add("https://a.test", "bob", "two");
        vault.add("https://b.test", "ann", "three");
        let a = site("https://a.test");
        let accounts = || vault.store.fill_candidates(&a).unwrap();
        let now = Instant::now();
        let mut desk = Desk::default();

        let id = desk.ask(place(1), &a, "form", accounts(), now).unwrap();
        assert!(desk.approve(id, &place(1), now).is_none(), "nothing chosen");
        let id = desk.ask(place(1), &a, "form", accounts(), now).unwrap();
        assert!(desk.choose(id, 2, now).is_none(), "not on the list");
        assert_eq!(desk.choose(id, 1, now).unwrap().account().username(), "bob");
        assert!(desk.choose(id, 0, now).is_none(), "chosen once");
        let approved = desk.approve(id, &place(1), now).unwrap();
        assert_eq!(
            (approved.document, approved.key.username()),
            ("form", "bob")
        );
        assert!(desk.approve(id, &place(1), now).is_none(), "approved once");

        let chosen = |desk: &mut Desk| {
            let id = desk.ask(place(1), &a, "form", accounts(), now).unwrap();
            desk.choose(id, 0, now).unwrap();
            id
        };
        let id = chosen(&mut desk);
        assert!(desk.approve(id, &place(2), now).is_none(), "another tab");
        assert!(desk.approve(id, &place(1), now).is_none(), "and it is over");
        let id = chosen(&mut desk);
        let elsewhere = Place {
            tab: 1,
            scope: scope("synthetic-B"),
        };
        assert!(
            desk.approve(id, &elsewhere, now).is_none(),
            "another profile"
        );
        let id = chosen(&mut desk);
        assert!(desk.approve(id, &place(1), now + FILL_LIFE).is_none());
        let id = chosen(&mut desk);
        desk.cancel_fill();
        assert!(desk.approve(id, &place(1), now).is_none());
        let id = chosen(&mut desk);
        desk.forget(&1);
        assert!(desk.approve(id, &place(1), now).is_none());
        let first = chosen(&mut desk);
        let second = chosen(&mut desk);
        assert!(desk.approve(first, &place(1), now).is_none());
        assert!(desk.approve(second, &place(1), now).is_some());

        // Accounts of another site or profile are never offered.
        let foreign = vault
            .store
            .fill_candidates(&site("https://b.test"))
            .unwrap();
        assert!(desk.ask(place(1), &a, "form", foreign, now).is_none());
        assert!(desk.ask(elsewhere, &a, "form", accounts(), now).is_none());
        assert!(desk.ask(place(1), &a, "form", Vec::new(), now).is_none());
    }

    #[test]
    fn an_offer_waits_for_the_site_and_then_for_the_person() {
        let mut vault = vault();
        let now = Instant::now();
        let mut desk = Desk::default();
        assert!(vault.submit(&mut desk, 1, "ann", "one", now));
        assert!(desk.offer(&place(1), now).is_none(), "not settled yet");
        // The sign-in ends at another site, as many do.
        desk.loaded(&place(1), Some(&site("https://b.test")), Some(false), now);
        let (id, key, mode) = desk.offer(&place(1), now).unwrap();
        assert_eq!(
            (key.origin().as_str(), key.username()),
            ("https://a.test", "ann")
        );
        assert_eq!(mode, SaveMode::Add);
        assert!(vault.store.list("").unwrap().is_empty(), "nothing written");
        assert!(
            desk.offer(&place(2), now).is_none(),
            "only over its own tab"
        );
        assert!(desk.confirm(id, &place(2), now).is_none());
        assert!(desk.confirm(id + 1, &place(1), now).is_none());
        let review = desk.confirm(id, &place(1), now).unwrap();
        vault.store.confirm_save(review).unwrap();
        assert!(desk.offer(&place(1), now).is_none());

        // The same password again is no question; another one is an update.
        assert!(!vault.submit(&mut desk, 1, "ann", "one", now));
        desk.settled(&place(1), &site("https://a.test"), now);
        assert!(desk.offer(&place(1), now).is_none());
        assert!(vault.submit(&mut desk, 1, "ann", "two", now));
        desk.settled(&place(1), &site("https://b.test"), now);
        assert!(desk.offer(&place(1), now).is_none(), "another site's news");
        desk.settled(&place(1), &site("https://a.test"), now);
        let (id, _, mode) = desk.offer(&place(1), now).unwrap();
        assert_eq!(mode, SaveMode::Update);

        // An entry that changed meanwhile is not overwritten.
        let review = desk.confirm(id, &place(1), now).unwrap();
        vault
            .store
            .save(
                "https://a.test",
                "ann",
                secret("three"),
                "",
                SaveMode::Update,
            )
            .unwrap();
        assert_eq!(vault.store.confirm_save(review), Err(StoreError::Invalid));
    }

    #[test]
    fn an_offer_ends_by_refusal_time_tab_or_a_newer_one() {
        let vault = vault();
        let start = Instant::now();
        let mut desk = Desk::default();
        let a = site("https://a.test");
        let settled = |desk: &mut Desk, text: &str| {
            assert!(vault.submit(desk, 1, "ann", text, start));
            desk.settled(&place(1), &a, start);
            desk.offer(&place(1), start).unwrap().0
        };

        // The site asks for the password again: it was wrong.
        assert!(vault.submit(&mut desk, 1, "ann", "typo", start));
        desk.loaded(&place(1), Some(&a), Some(true), start);
        assert!(desk.offer(&place(1), start).is_none());
        // Nobody could tell what the page shows.
        assert!(vault.submit(&mut desk, 1, "ann", "typo", start));
        desk.loaded(&place(1), Some(&site("https://b.test")), None, start);
        assert!(desk.offer(&place(1), start).is_none());
        // Once accepted, a later sign-in form does not take it back.
        let id = settled(&mut desk, "one");
        desk.loaded(&place(1), Some(&a), Some(true), start);
        assert_eq!(desk.offer(&place(1), start).unwrap().0, id);

        desk.dismiss(id);
        assert!(desk.offer(&place(1), start).is_none());
        settled(&mut desk, "one");
        assert!(desk.offer(&place(1), start + OFFER_LIFE).is_none());
        settled(&mut desk, "one");
        desk.forget(&1);
        assert!(desk.offer(&place(1), start).is_none());
        let old = settled(&mut desk, "one");
        let new = settled(&mut desk, "two");
        assert!(desk.confirm(old, &place(1), start).is_none());
        assert!(desk.confirm(new, &place(1), start).is_some());

        // A form that never went away is never offered.
        assert!(vault.submit(&mut desk, 1, "ann", "one", start));
        desk.settled(&place(1), &a, start + SETTLE_LIFE);
        assert!(desk.offer(&place(1), start + SETTLE_LIFE).is_none());

        // The page may leave before the vault has answered.
        let sent = desk
            .submitted(place(1), a.clone(), "ann".into(), secret("one"), start)
            .unwrap();
        desk.loaded(&place(1), None, Some(false), start);
        assert!(desk.offer(&place(1), start).is_none());
        let review = vault
            .store
            .review_submission(sent.key, sent.secret)
            .unwrap();
        desk.reviewed(sent.id, review);
        assert!(desk.offer(&place(1), start).is_some());
    }

    #[test]
    fn a_name_from_the_first_step_serves_only_its_own_tab_site_and_time() {
        let vault = vault();
        let now = Instant::now();
        let a = site("https://a.test");
        let mut desk = Desk::default();
        assert!(!vault.submit(&mut desk, 1, "", "one", now), "nobody's");
        desk.step(place(1), a.clone(), "ann".into(), now);
        assert!(!vault.submit(&mut desk, 2, "", "one", now), "another tab");
        assert!(!vault.submit(&mut desk, 1, "", "one", now + STEP_LIFE));
        desk.step(place(1), site("https://b.test"), "ann".into(), now);
        assert!(!vault.submit(&mut desk, 1, "", "one", now), "another site");
        desk.step(place(1), a.clone(), "ann".into(), now);
        assert!(vault.submit(&mut desk, 1, "", "one", now));
        desk.loaded(&place(1), None, Some(false), now);
        assert_eq!(desk.offer(&place(1), now).unwrap().1.username(), "ann");
        desk.forget(&1);
        assert!(!vault.submit(&mut desk, 1, "", "one", now), "a closed tab");
    }

    #[test]
    fn many_tabs_keep_only_the_newest_questions() {
        let now = Instant::now();
        let mut desk = Desk::default();
        for tab in 0..200 {
            desk.step(place(tab), site("https://a.test"), "ann".into(), now);
            let at = site("https://a.test");
            desk.submitted(place(tab), at, "ann".into(), secret("one"), now);
        }
        assert_eq!((desk.steps.len(), desk.offers.len()), (MAX_TABS, MAX_TABS));
        assert_eq!(desk.offers.last().unwrap().place.tab, 199);
    }
}
