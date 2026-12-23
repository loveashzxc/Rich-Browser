//! What waits for the person: one fill in progress, and what each tab has
//! submitted. It decides nothing about pages and touches no storage. It only
//! makes sure an answer still belongs to the question that was asked.
//!
//! No saved password is kept here. A submitted one goes straight to
//! [`PasswordStore::review_submission`](super::PasswordStore::review_submission),
//! which seals it, and only the sealed review waits. A new one the browser made
//! up belongs to no account yet and waits with the fields it was made for.
use super::{EntryRevision, PasswordKey, PendingSave, SiteOrigin, StoreIdentity};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The name from the first page of a two-step sign-in.
const STEP_LIFE: Duration = Duration::from_secs(300);
/// From submitting until the site has shown whether it worked.
const SETTLE_LIFE: Duration = Duration::from_secs(60);
/// From then on, for the person to answer.
pub const OFFER_LIFE: Duration = Duration::from_secs(120);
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
    pub id: u32,
    /// The site it was typed for.
    pub origin: SiteOrigin,
    /// The account, or `None` when a page that changes a password did not
    /// say whose; then the person picks one of the saved ones.
    pub key: Option<PasswordKey>,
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
    id: u32,
    place: Place<T>,
    origin: SiteOrigin,
    /// One per account the person may mean; empty until the vault answers.
    reviews: Vec<PendingSave>,
    settled: bool,
    until: Instant,
}

struct Fill<T, D> {
    id: u32,
    place: Place<T>,
    document: D,
    accounts: Vec<EntryRevision>,
    chosen: Option<PasswordKey>,
    until: Instant,
}

struct Made<T, D> {
    id: u32,
    place: Place<T>,
    document: D,
    secret: Zeroizing<String>,
    until: Instant,
}

/// See the module's documentation. `D` is the engine's own one-use ticket.
pub struct PasswordDesk<T, D> {
    serial: u32,
    fill: Option<Fill<T, D>>,
    made: Option<Made<T, D>>,
    steps: Vec<Step<T>>,
    offers: Vec<Offer<T>>,
}

impl<T, D> Default for PasswordDesk<T, D> {
    fn default() -> Self {
        Self {
            serial: 0,
            fill: None,
            made: None,
            steps: Vec::new(),
            offers: Vec::new(),
        }
    }
}

impl<T: Clone + PartialEq, D> PasswordDesk<T, D> {
    fn next(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    fn expire(&mut self, now: Instant) {
        self.steps.retain(|step| now < step.until);
        self.offers.retain(|offer| now < offer.until);
        self.fill.take_if(|fill| now >= fill.until);
        self.made.take_if(|made| now >= made.until);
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
    ) -> Option<u32> {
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
    pub fn choose(&mut self, id: u32, account: usize, now: Instant) -> Option<EntryRevision> {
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
    pub fn approve(&mut self, id: u32, here: &Place<T>, now: Instant) -> Option<Approved<D>> {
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
    pub fn cancel_fill(&mut self, id: u32) {
        self.fill.take_if(|fill| fill.id == id);
        self.made.take_if(|made| made.id == id);
    }

    /// Offers a password made up for these empty fields. Replaces the one
    /// offered before.
    pub fn suggest(
        &mut self,
        place: Place<T>,
        document: D,
        secret: Zeroizing<String>,
        now: Instant,
    ) -> u32 {
        let id = self.next();
        self.made = Some(Made {
            id,
            place,
            document,
            secret,
            until: now + FILL_LIFE,
        });
        id
    }

    /// The person took exactly the password they were shown. `here` is where
    /// they are now. Used once.
    pub fn take_suggested(
        &mut self,
        id: u32,
        here: &Place<T>,
        now: Instant,
    ) -> Option<(D, Zeroizing<String>)> {
        self.expire(now);
        let made = self.made.take_if(|made| made.id == id)?;
        (made.place == *here).then_some((made.document, made.secret))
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
    /// `change` is whether the page asked for a new one in place of an old
    /// one. `None` when nobody can tell whose password it is.
    pub fn submitted(
        &mut self,
        place: Place<T>,
        origin: SiteOrigin,
        username: String,
        secret: Zeroizing<String>,
        change: bool,
        now: Instant,
    ) -> Option<Submitted> {
        self.expire(now);
        self.offers.retain(|offer| offer.place.tab != place.tab);
        let username = if username.is_empty() {
            self.steps
                .iter()
                .find(|step| step.place == place && step.origin == origin)
                .map(|step| step.username.clone())
        } else {
            Some(username)
        };
        let key = match username {
            Some(name) => {
                Some(PasswordKey::new(origin.as_str(), &name).filter(|_| !name.is_empty())?)
            }
            None if change => None,
            None => return None,
        };
        if self.offers.len() >= MAX_TABS {
            self.offers.remove(0);
        }
        let id = self.next();
        self.offers.push(Offer {
            id,
            place,
            origin: origin.clone(),
            reviews: Vec::new(),
            settled: false,
            until: now + SETTLE_LIFE,
        });
        Some(Submitted {
            id,
            origin,
            key,
            secret,
        })
    }

    /// The vault's answer. Nothing ends it: already saved, or unavailable.
    pub fn reviewed(&mut self, id: u32, reviews: Vec<PendingSave>) {
        let Some(at) = self.offers.iter().position(|offer| offer.id == id) else {
            return;
        };
        let offer = &mut self.offers[at];
        let sound = reviews.iter().all(|review| {
            review.belongs_to(&offer.place.scope) && review.key().origin() == &offer.origin
        });
        if sound && !reviews.is_empty() {
            offer.reviews = reviews;
        } else {
            self.offers.remove(at);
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

    /// What to show over this tab, if anything. More than one review means
    /// the person says which account it is.
    pub fn offer(&mut self, place: &Place<T>, now: Instant) -> Option<(u32, &[PendingSave])> {
        self.expire(now);
        let offer = self
            .offers
            .iter()
            .find(|offer| offer.place == *place && offer.settled && !offer.reviews.is_empty())?;
        Some((offer.id, &offer.reviews))
    }

    /// The person said yes to exactly the offer they were shown, for this
    /// one of its accounts.
    pub fn confirm(
        &mut self,
        id: u32,
        account: usize,
        here: &Place<T>,
        now: Instant,
    ) -> Option<PendingSave> {
        self.offer(here, now)
            .filter(|(shown, reviews)| *shown == id && account < reviews.len())?;
        let at = self.offers.iter().position(|offer| offer.id == id)?;
        Some(self.offers.remove(at).reviews.swap_remove(account))
    }

    /// The person said no.
    pub fn dismiss(&mut self, id: u32) {
        self.offers.retain(|offer| offer.id != id);
    }

    /// Another document took the tab, so its form is gone.
    pub fn left(&mut self, tab: &T) {
        self.fill.take_if(|fill| fill.place.tab == *tab);
        self.made.take_if(|made| made.place.tab == *tab);
    }

    /// The tab closed or moved to another profile.
    pub fn forget(&mut self, tab: &T) {
        self.steps.retain(|step| step.place.tab != *tab);
        self.offers.retain(|offer| offer.place.tab != *tab);
        self.left(tab);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PasswordStore, SaveMode, StoreError};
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
            self.send(desk, tab, name, text, false, now)
        }

        fn send(
            &self,
            desk: &mut Desk,
            tab: u32,
            name: &str,
            text: &str,
            change: bool,
            now: Instant,
        ) -> bool {
            let at = site("https://a.test");
            let sent = desk.submitted(place(tab), at, name.into(), secret(text), change, now);
            let Some(sent) = sent else {
                return false;
            };
            let id = sent.id;
            let reviews = self.store.review_submission(sent).unwrap();
            let asked = !reviews.is_empty();
            desk.reviewed(id, reviews);
            asked
        }
    }

    #[test]
    fn a_made_up_password_is_used_once_where_it_was_offered() {
        let now = Instant::now();
        let mut desk = Desk::default();
        let offer = |desk: &mut Desk| desk.suggest(place(1), "form", secret("made"), now);

        let id = offer(&mut desk);
        let (form, text) = desk.take_suggested(id, &place(1), now).unwrap();
        assert_eq!((form, text.as_str()), ("form", "made"));
        assert!(desk.take_suggested(id, &place(1), now).is_none());

        let first = offer(&mut desk);
        let second = offer(&mut desk);
        assert!(desk.take_suggested(first, &place(1), now).is_none());
        assert!(desk.take_suggested(second, &place(1), now).is_some());

        let id = offer(&mut desk);
        assert!(desk.take_suggested(id, &place(2), now).is_none());
        let id = offer(&mut desk);
        let mut other = place(1);
        other.scope = scope("synthetic-B");
        assert!(desk.take_suggested(id, &other, now).is_none());
        let id = offer(&mut desk);
        let late = now + FILL_LIFE;
        assert!(desk.take_suggested(id, &place(1), late).is_none());

        let ends: [fn(&mut Desk, u32); 3] = [
            |desk, id| desk.cancel_fill(id),
            |desk, _| desk.left(&1),
            |desk, _| desk.forget(&1),
        ];
        for end in ends {
            let id = offer(&mut desk);
            end(&mut desk, id);
            assert!(desk.take_suggested(id, &place(1), now).is_none());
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
        desk.cancel_fill(id + 1);
        desk.cancel_fill(id);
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
        let (id, reviews) = desk.offer(&place(1), now).unwrap();
        let key = reviews[0].key();
        assert_eq!(
            (key.origin().as_str(), key.username(), reviews.len()),
            ("https://a.test", "ann", 1)
        );
        assert_eq!(reviews[0].mode(), SaveMode::Add);
        assert!(vault.store.list("").unwrap().is_empty(), "nothing written");
        assert!(
            desk.offer(&place(2), now).is_none(),
            "only over its own tab"
        );
        assert!(desk.confirm(id, 0, &place(2), now).is_none());
        assert!(desk.confirm(id + 1, 0, &place(1), now).is_none());
        assert!(desk.confirm(id, 1, &place(1), now).is_none());
        let review = desk.confirm(id, 0, &place(1), now).unwrap();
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
        let (id, reviews) = desk.offer(&place(1), now).unwrap();
        assert_eq!(reviews[0].mode(), SaveMode::Update);

        // An entry that changed meanwhile is not overwritten.
        let review = desk.confirm(id, 0, &place(1), now).unwrap();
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
        assert!(desk.confirm(old, 0, &place(1), start).is_none());
        assert!(desk.confirm(new, 0, &place(1), start).is_some());

        // A form that never went away is never offered.
        assert!(vault.submit(&mut desk, 1, "ann", "one", start));
        desk.settled(&place(1), &a, start + SETTLE_LIFE);
        assert!(desk.offer(&place(1), start + SETTLE_LIFE).is_none());

        // The page may leave before the vault has answered.
        let sent = desk
            .submitted(
                place(1),
                a.clone(),
                "ann".into(),
                secret("one"),
                false,
                start,
            )
            .unwrap();
        desk.loaded(&place(1), None, Some(false), start);
        assert!(desk.offer(&place(1), start).is_none());
        let id = sent.id;
        desk.reviewed(id, vault.store.review_submission(sent).unwrap());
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
        assert_eq!(
            desk.offer(&place(1), now).unwrap().1[0].key().username(),
            "ann"
        );
        desk.forget(&1);
        assert!(!vault.submit(&mut desk, 1, "", "one", now), "a closed tab");
    }

    #[test]
    fn a_change_that_names_nobody_asks_which_saved_account_it_is() {
        let mut vault = vault();
        let now = Instant::now();
        let mut desk = Desk::default();
        let send = |vault: &Vault, desk: &mut Desk, text: &str, change: bool| {
            vault.send(desk, 1, "", text, change, now)
        };
        assert!(!send(&vault, &mut desk, "new", true), "nothing saved here");
        vault.add("https://a.test", "ann", "one");
        vault.add("https://a.test", "bob", "two");
        vault.add("https://b.test", "eve", "three");
        assert!(!send(&vault, &mut desk, "new", false), "a sign-in must say");
        assert!(send(&vault, &mut desk, "new", true));
        desk.loaded(&place(1), None, Some(false), now);
        let (id, reviews) = desk.offer(&place(1), now).unwrap();
        let names: Vec<_> = reviews.iter().map(|one| one.key().username()).collect();
        assert_eq!(names, ["ann", "bob"]);
        assert!(reviews.iter().all(|one| one.mode() == SaveMode::Update));
        let review = desk.confirm(id, 1, &place(1), now).unwrap();
        vault.store.confirm_save(review).unwrap();
        // Bob has it now, so only Ann is left to ask about.
        assert!(send(&vault, &mut desk, "new", true));
        desk.loaded(&place(1), None, Some(false), now);
        let (_, reviews) = desk.offer(&place(1), now).unwrap();
        assert_eq!((reviews.len(), reviews[0].key().username()), (1, "ann"));
    }

    #[test]
    fn a_page_that_left_takes_only_its_own_form() {
        let mut vault = vault();
        vault.add("https://a.test", "ann", "one");
        let a = site("https://a.test");
        let now = Instant::now();
        let mut desk = Desk::default();
        let ask = |desk: &mut Desk| {
            let accounts = vault.store.fill_candidates(&a).unwrap();
            desk.ask(place(1), &a, "form", accounts, now).unwrap()
        };
        let id = ask(&mut desk);
        desk.left(&2);
        assert!(desk.choose(id, 0, now).is_some());
        let id = ask(&mut desk);
        desk.left(&1);
        assert!(desk.choose(id, 0, now).is_none());
    }

    #[test]
    fn many_tabs_keep_only_the_newest_questions() {
        let now = Instant::now();
        let mut desk = Desk::default();
        for tab in 0..200 {
            desk.step(place(tab), site("https://a.test"), "ann".into(), now);
            let at = site("https://a.test");
            desk.submitted(place(tab), at, "ann".into(), secret("one"), false, now);
        }
        assert_eq!((desk.steps.len(), desk.offers.len()), (MAX_TABS, MAX_TABS));
        assert_eq!(desk.offers.last().unwrap().place.tab, 199);
    }
}
