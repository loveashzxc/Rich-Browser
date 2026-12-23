//! Saved website passwords in a person's ordinary tabs. Private tabs, windows
//! a page sizes itself, extension surfaces and Work pages have no
//! [`TabPasswords`], so nothing listens or fills there.
use super::permits::EventPermit;
use super::EngineHost;
use crate::navigation_epoch::NavigationEpochTracker;
use crate::platform::windows::password_page::{FieldReport, FillTicket, PageReport, PasswordPage};
pub use crate::platform::windows::password_page::{FillOutcome, FillShape, SubmittedKind};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Settings4,
};
use windows_core::Interface;
use zephium_core::geometry::Rect;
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
    /// A person did something at a field for a login or a new password.
    Field(FieldEvent),
    /// They are about to, and nobody said yet whether this site has saved
    /// logins. See [`EngineHost::password_site_saved`].
    Asked { origin: String },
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldEvent {
    /// They pressed it. Both areas are in the window's own logical pixels.
    /// `field` lies within `page`, the part of the window its tab has.
    Pressed {
        field: Rect,
        page: Rect,
        /// It wants a new password.
        fresh: bool,
    },
    /// They pressed an arrow in it.
    Enter { last: bool },
    /// They typed, scrolled or went elsewhere, or the field did.
    Left,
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

/// WebView2 keeps what was typed into ordinary fields and lists it in a window
/// above all of ours. At a field where Rich Browser lists the saved logins it
/// has to stay away, and it cannot be closed once it is open.
struct EarlierEntries {
    core: ICoreWebView2,
    /// Whether the vault has logins for the site on screen, once known.
    saved: Cell<Option<bool>>,
    near: Cell<bool>,
    off: Cell<bool>,
}

impl EarlierEntries {
    fn settle(&self) {
        let off = self.near.get() && self.saved.get() == Some(true);
        if off == self.off.get() {
            return;
        }
        let set = unsafe { self.core.Settings() }
            .and_then(|settings| settings.cast::<ICoreWebView2Settings4>())
            .and_then(|settings| unsafe { settings.SetIsGeneralAutofillEnabled(!off) });
        if set.is_ok() {
            self.off.set(off);
        }
    }

    fn forget(&self) {
        self.saved.set(None);
        self.near.set(false);
        self.settle();
    }
}

/// The password path of one tab's view. Dropping it ends every ticket.
pub(super) struct TabPasswords {
    page: Rc<PasswordPage>,
    earlier: Rc<EarlierEntries>,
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
        self.earlier.forget();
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
        self.earlier.forget();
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
        fresh: bool,
        done: impl FnOnce(Option<PasswordTicket>) + 'static,
    ) {
        match self.views.get(&id).and_then(|view| view.passwords.as_ref()) {
            Some(passwords) => passwords
                .page
                .look(fresh, move |ticket| done(ticket.map(PasswordTicket))),
            None => done(None),
        }
    }

    pub(crate) fn password_site_saved(&self, id: ItemId, origin: &str, saved: bool) {
        if let Some(passwords) = self.views.get(&id).and_then(|view| view.passwords.as_ref()) {
            let shown = passwords.page.address();
            if shown.is_some_and(|(_, shown)| shown == origin) {
                passwords.earlier.saved.set(Some(saved));
                passwords.earlier.settle();
            }
        }
    }

    pub(crate) fn focus_password_page(&self, id: ItemId) {
        if let Some(view) = self.views.get(&id) {
            if view.passwords.is_some() && view.presentable {
                let _ = view.focus();
            }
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

/// Where the page says its field is, put on the window. The page only names
/// a part of its own area; that area is read from the window itself.
fn at_field(controller: &ICoreWebView2Controller, field: FieldReport) -> Option<FieldEvent> {
    Some(match field {
        FieldReport::Pressed { at, fresh } => {
            let page = crate::platform::windows::page_area(controller)?;
            FieldEvent::Pressed {
                field: within(page, at),
                page,
                fresh,
            }
        }
        FieldReport::Enter { last } => FieldEvent::Enter { last },
        FieldReport::Left => FieldEvent::Left,
        FieldReport::Near(_) => return None,
    })
}

fn within(page: Rect, [left, top, right, bottom]: [f64; 4]) -> Rect {
    Rect::new(
        page.x + left * page.width,
        page.y + top * page.height,
        (right - left) * page.width,
        (bottom - top) * page.height,
    )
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
        let controller = wry::WebViewExtWindows::controller(view);
        let earlier = Rc::new(EarlierEntries {
            core: wry::WebViewExtWindows::webview(view),
            saved: Cell::new(None),
            near: Cell::new(false),
            off: Cell::new(false),
        });
        let (entries, shown) = (earlier.clone(), navigation.clone());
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
                    PageReport::Field(FieldReport::Near(near)) => {
                        entries.near.set(near);
                        entries.settle();
                        let origin = shown.committed_snapshot().and_then(|(_, target)| {
                            crate::platform::windows::password_page::https_origin(&target)
                        });
                        match origin.filter(|_| near && entries.saved.get().is_none()) {
                            Some(origin) => PasswordEvent::Asked { origin },
                            None => return,
                        }
                    }
                    PageReport::Field(field) => match at_field(&controller, field) {
                        Some(event) => PasswordEvent::Field(event),
                        None => return,
                    },
                };
                to.event(tab.get(), profile, event);
            },
        );
        Some(TabPasswords {
            page,
            earlier,
            host,
            id: id.clone(),
            profile,
            permit: permit.clone(),
            asleep: Cell::new(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_lands_inside_its_own_half_of_the_window() {
        let half = Rect::new(600.0, 48.0, 500.0, 400.0);
        assert_eq!(
            within(half, [0.1, 0.25, 0.5, 0.375]),
            Rect::new(650.0, 148.0, 200.0, 50.0)
        );
        assert_eq!(within(half, [0.0, 0.0, 1.0, 1.0]), half);
    }
}
