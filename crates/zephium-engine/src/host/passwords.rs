//! Saved website passwords in a person's ordinary tabs. Private tabs, windows
//! a page sizes itself, extension surfaces and Work pages have no
//! [`TabPasswords`], so nothing listens or fills there.
use super::permits::EventPermit;
use super::EngineHost;
use crate::navigation_epoch::NavigationEpochTracker;
pub use crate::platform::windows::password_page::{FillOutcome, FillShape, SubmittedKind};
use crate::platform::windows::password_page::{FillTicket, PageReport, PasswordPage};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use zephium_core::ids::{ItemId, ProfileId};
use zephium_core::ports::engine::Partition;
use zeroize::Zeroizing;

/// What a tab's page did. Deliberately without `Debug`: it can carry what a
/// person typed, and goes to the vault's owner alone, never the event sink.
pub enum PasswordEvent {
    /// A person submitted a form at `origin`.
    Submitted {
        origin: String,
        kind: SubmittedKind,
        username: String,
        /// Empty only for the first page of a two-step sign-in.
        secret: Zeroizing<String>,
    },
    /// The page stayed and asks for no password any more.
    Settled { origin: String },
    /// Another document took the tab. What was asked about it is over.
    Left,
    /// That document finished loading. `asks` is whether it wants a password,
    /// and `None` when it could not be asked.
    Loaded {
        origin: Option<String>,
        asks: Option<bool>,
    },
    /// The tab closed or went to sleep.
    Closed,
}

/// The vault's owner. Called on the main thread and must not block it.
pub trait PasswordHost: Send + Sync {
    /// Whether Rich Browser keeps this profile's passwords in this run.
    /// `None` when that is unknown; then nobody saves any.
    fn manages(&self, profile: ProfileId) -> Option<bool>;
    fn event(&self, tab: ItemId, profile: ProfileId, event: PasswordEvent);
}

/// One form a person asked to fill. Used once, and only in the document it
/// was found in.
pub struct PasswordTicket(FillTicket);

impl PasswordTicket {
    /// The exact HTTPS origin whose accounts may be offered.
    pub fn origin(&self) -> &str {
        self.0.origin()
    }

    pub fn shape(&self) -> FillShape {
        self.0.shape()
    }
}

/// The password path of one tab's view. Dropping it ends every ticket.
pub(super) struct TabPasswords {
    page: Rc<PasswordPage>,
    host: Arc<dyn PasswordHost>,
    id: Rc<Cell<ItemId>>,
    profile: ProfileId,
    permit: EventPermit,
    asleep: Cell<bool>,
}

impl Drop for TabPasswords {
    fn drop(&mut self) {
        self.page.revoke();
        self.tell(PasswordEvent::Closed);
    }
}

impl TabPasswords {
    fn tell(&self, event: PasswordEvent) {
        self.host.event(self.id.get(), self.profile, event);
    }

    /// The tab sleeps: its document stays, and nothing typed stays with it.
    pub(super) fn sleep(&self) {
        self.asleep.set(true);
        self.page.pause();
        self.tell(PasswordEvent::Closed);
    }

    /// Only after [`Self::sleep`]: asking a page that never slept could take
    /// a sign-in still on its way for one the site accepted.
    pub(super) fn wake(&self) {
        if self.asleep.replace(false) {
            self.page.attach();
            self.loaded();
        }
    }

    fn committed(&self) {
        self.tell(PasswordEvent::Left);
        self.page.attach();
    }

    fn loaded(&self) {
        let (host, id, profile) = (self.host.clone(), self.id.clone(), self.profile);
        let permit = self.permit.clone();
        self.page.asks(move |origin, asks| {
            if permit.active_token().is_some() {
                host.event(id.get(), profile, PasswordEvent::Loaded { origin, asks });
            }
        });
    }
}

impl EngineHost {
    pub(crate) fn set_password_host(&mut self, host: Arc<dyn PasswordHost>) {
        self.passwords = Some(host);
    }

    /// Who saves passwords typed in a view of this partition: Rich Browser,
    /// WebView2, or nobody.
    pub(super) fn password_keeper(&self, partition: Partition) -> PasswordKeeper {
        if matches!(partition, Partition::Ephemeral(_)) {
            return PasswordKeeper::Nobody;
        }
        let Some(host) = &self.passwords else {
            return PasswordKeeper::WebView2;
        };
        match host.manages(partition.profile()) {
            Some(true) => PasswordKeeper::Rich(host.clone()),
            Some(false) => PasswordKeeper::WebView2,
            None => PasswordKeeper::Nobody,
        }
    }

    pub(super) fn password_committed(&self, id: ItemId) {
        if let Some(passwords) = self.views.get(&id).and_then(|view| view.passwords.as_ref()) {
            passwords.committed();
        }
    }

    pub(super) fn password_loaded(&self, id: ItemId) {
        if let Some(passwords) = self.views.get(&id).and_then(|view| view.passwords.as_ref()) {
            passwords.loaded();
        }
    }

    pub(crate) fn find_password_form(
        &self,
        id: ItemId,
        done: impl FnOnce(Option<PasswordTicket>) + 'static,
    ) {
        match self.views.get(&id).and_then(|view| view.passwords.as_ref()) {
            Some(passwords) => passwords
                .page
                .look(move |ticket| done(ticket.map(PasswordTicket))),
            None => done(None),
        }
    }

    pub(crate) fn fill_password(
        &self,
        id: ItemId,
        ticket: PasswordTicket,
        username: &str,
        secret: Option<Zeroizing<String>>,
        current: impl Fn() -> bool + 'static,
        done: impl FnOnce(FillOutcome) + 'static,
    ) {
        let Some(view) = self.views.get(&id) else {
            return done(FillOutcome::Changed);
        };
        let Some(passwords) = view.passwords.as_ref().filter(|_| view.presentable) else {
            return done(FillOutcome::Changed);
        };
        let permit = passwords.permit.clone();
        let current = move || permit.active_token().is_some() && current();
        passwords
            .page
            .fill(ticket.0, username, secret, current, done);
    }
}

pub(super) enum PasswordKeeper {
    Rich(Arc<dyn PasswordHost>),
    WebView2,
    Nobody,
}

impl PasswordKeeper {
    pub(super) fn listen(
        self,
        view: &wry::WebView,
        navigation: &NavigationEpochTracker,
        id: &Rc<Cell<ItemId>>,
        profile: ProfileId,
        permit: &EventPermit,
    ) -> Option<TabPasswords> {
        let Self::Rich(host) = self else {
            return None;
        };
        let (to, tab, heard) = (host.clone(), id.clone(), permit.clone());
        let page = PasswordPage::new(
            wry::WebViewExtWindows::webview(view),
            navigation.clone(),
            move |report| {
                if heard.active_token().is_none() {
                    return;
                }
                let event = match report {
                    PageReport::Submitted {
                        origin,
                        kind,
                        username,
                        secret,
                    } => PasswordEvent::Submitted {
                        origin,
                        kind,
                        username,
                        secret,
                    },
                    PageReport::Settled { origin } => PasswordEvent::Settled { origin },
                };
                to.event(tab.get(), profile, event);
            },
        );
        Some(TabPasswords {
            page,
            host,
            id: id.clone(),
            profile,
            permit: permit.clone(),
            asleep: Cell::new(false),
        })
    }
}
