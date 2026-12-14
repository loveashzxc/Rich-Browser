//! Check network sources independently of the document that owns the prompt.

use std::cell::Cell;

use zephium_core::ids::ItemId;
#[cfg(target_os = "macos")]
use zephium_core::permissions::download_gate;
use zephium_core::permissions::{
    download_answer_allows, DownloadGate, DownloadPermissionPrompt, MAX_DOWNLOAD_SITES,
};
#[cfg(target_os = "windows")]
use zephium_core::permissions::{windows_download_gate, DownloadSource};
use zephium_core::ports::engine::EngineEvent;

use super::*;
use crate::host::permits::Sink;

/// The tab a page's download is asked about on, and the site it shows.
#[derive(Clone)]
pub(in crate::host) struct SiteAsk {
    pub item: Rc<Cell<ItemId>>,
    pub permit: EventPermit,
    pub sink: Sink,
    pub site: Option<PageOrigin>,
    /// A person's click opened the new tab this download starts in: the
    /// engine's word for that first download, on macOS from WebKit's
    /// `isUserInitiated`, on Windows from WebView2's new-window
    /// `UserInitiated`. It never describes a download in an existing tab.
    pub opened_by_click: bool,
}

/// A transfer that may not choose its destination until the person answers.
pub(super) struct SiteHold {
    ask: SiteAsk,
    file_origin: PageOrigin,
    site: PageOrigin,
    allowed: bool,
    clicked: bool,
    preferences: Option<DownloadPreferences>,
    request: Option<u32>,
}

pub(super) struct Prompt {
    item: Rc<Cell<ItemId>>,
    shown_on: ItemId,
    permit: EventPermit,
    sink: Sink,
    site: PageOrigin,
    /// Only the site question gathers further downloads; a confirmation of
    /// one unclicked download stands alone.
    gathers: bool,
    transfers: Vec<DownloadId>,
}

/// How the site gate is decided for one download. Platforms that report
/// the initiating gesture decide by click; Windows classifies the source
/// instead, because `DownloadStarting` reports neither the click nor the
/// frame.
pub(super) enum SiteGate {
    #[cfg(target_os = "macos")]
    Clicked(bool),
    #[cfg(target_os = "windows")]
    Windows(DownloadSource),
}

/// Classifies a Windows download by the evidence actually available.
/// `DownloadStarting` says neither who clicked nor which frame asked, so
/// the one trusted click signal is a native popup's first download:
/// WebView2's `UserInitiated` for the new window, carried on the
/// opener's ask and consumed once by the initial-download flag. An
/// ordinary download in an existing document is honestly unknown — it is
/// never rewritten as a confirmed click.
#[cfg(target_os = "windows")]
pub(in crate::host) const fn windows_source(
    explicit_command: bool,
    initial_open: bool,
    opened_by_click: bool,
) -> DownloadSource {
    if explicit_command {
        DownloadSource::ExplicitCommand
    } else if initial_open && opened_by_click {
        DownloadSource::PopupUserInitiated
    } else if initial_open {
        DownloadSource::PopupUninitiated
    } else {
        DownloadSource::UnknownGesture
    }
}

/// What admission does with a page's download.
pub(super) enum SiteAdmission {
    Open,
    Hold(SiteHold),
    Refuse,
}

fn site_answer(document: Option<bool>, file: Option<bool>) -> Option<bool> {
    if file == Some(false) {
        Some(false)
    } else {
        document
    }
}

impl Downloads {
    #[cfg(target_os = "windows")]
    pub(in crate::host) fn permits_save(&self, profile: ProfileId, origin: &PageOrigin) -> bool {
        let answer = self
            .sites
            .borrow()
            .get(&profile)
            .and_then(|sites| sites.get(origin).copied());
        matches!(
            windows_download_gate(
                answer,
                self.sites_loaded.borrow().contains(&profile),
                DownloadSource::ExplicitCommand
            ),
            DownloadGate::Open
        )
    }

    /// Replaces what `profile` keeps per site. Reaching this with a list —
    /// empty or not — is the proof its decisions were read; a profile that
    /// never gets here has unavailable decisions, not an empty list.
    pub(in crate::host) fn set_sites(&self, profile: ProfileId, sites: Vec<(PageOrigin, bool)>) {
        self.sites.borrow_mut().insert(
            profile,
            sites.into_iter().take(MAX_DOWNLOAD_SITES).collect(),
        );
        self.sites_loaded.borrow_mut().insert(profile);
    }

    /// `ask` is None for a download the person started from the browser
    /// itself. `fallback` names the site when the tab has not committed one.
    pub(super) fn site_admission(
        &self,
        profile: ProfileId,
        ask: Option<SiteAsk>,
        fallback: &PageOrigin,
        gate: SiteGate,
    ) -> SiteAdmission {
        #[cfg(target_os = "windows")]
        if !self.permits_save(profile, fallback) {
            return SiteAdmission::Refuse;
        }
        let Some(ask) = ask else {
            return SiteAdmission::Open;
        };
        let site = ask.site.clone().unwrap_or_else(|| fallback.clone());
        let remembered = self
            .sites
            .borrow()
            .get(&profile)
            .and_then(|sites| sites.get(&site).copied());
        let (decided, clicked) = match gate {
            #[cfg(target_os = "macos")]
            SiteGate::Clicked(clicked) => (download_gate(remembered, clicked), clicked),
            #[cfg(target_os = "windows")]
            SiteGate::Windows(source) => {
                let loaded = self.sites_loaded.borrow().contains(&profile);
                let clicked = matches!(
                    source,
                    DownloadSource::ExplicitCommand | DownloadSource::PopupUserInitiated
                );
                (windows_download_gate(remembered, loaded, source), clicked)
            }
        };
        match decided {
            DownloadGate::Open => SiteAdmission::Open,
            DownloadGate::Refuse => SiteAdmission::Refuse,
            DownloadGate::Ask => SiteAdmission::Hold(SiteHold {
                ask,
                site,
                file_origin: fallback.clone(),
                allowed: remembered == Some(true),
                clicked,
                preferences: None,
                request: None,
            }),
        }
    }

    /// Chooses the destination, unless the transfer waits for the person.
    /// The confirmed warning choice is snapshotted here, at admission:
    /// flipping the switch during the transfer does not change what this
    /// file will be held for.
    pub(super) fn decide(self: &Rc<Self>, id: DownloadId, preferences: DownloadPreferences) {
        if let Some(transfer) = self.active.borrow_mut().get_mut(&id) {
            transfer.warn_dangerous_types = preferences.warn_dangerous_types;
        }
        if !self.hold_for_site(id, preferences.clone()) {
            self.choose_destination(id, preferences);
        }
    }

    fn hold_for_site(&self, id: DownloadId, preferences: DownloadPreferences) -> bool {
        let mut active = self.active.borrow_mut();
        let Some(transfer) = active.get_mut(&id) else {
            return false;
        };
        let filename = transfer.record.filename.clone();
        let profile = transfer.partition.profile();
        let Some(hold) = transfer.site.as_mut() else {
            return false;
        };
        if hold.request.is_some() {
            return true;
        }
        hold.preferences = Some(preferences);
        let shown_on = hold.ask.item.get();
        let gathers = !hold.allowed;
        let mut prompts = self.prompts.borrow_mut();
        let joined = prompts.iter_mut().find(|(_, prompt)| {
            prompt.gathers
                && gathers
                && prompt.shown_on == shown_on
                && prompt.item.get() == shown_on
                && prompt.site == hold.site
        });
        if let Some((request, prompt)) = joined {
            prompt.transfers.push(id);
            hold.request = Some(*request);
            transfer.deadline =
                DecisionDeadline::new(DecisionPhase::SitePermission, Instant::now());
            drop(prompts);
            drop(active);
            // The list shows the file's own name while it waits.
            self.changed(profile);
            return true;
        }
        if prompts.values().any(|prompt| prompt.shown_on == shown_on) {
            // One question per tab: a page that keeps asking while one waits
            // is not heard.
            hold.request = None;
            drop(prompts);
            drop(active);
            self.cancel(id, None);
            return true;
        }
        let request = self.next_prompt.get().max(1);
        self.next_prompt.set(request.wrapping_add(1).max(1));
        let prompt = DownloadPermissionPrompt {
            request,
            site: hold.site.clone(),
            filename,
            allowed: hold.allowed,
            unclicked: !hold.clicked,
        };
        prompts.insert(
            request,
            Prompt {
                item: hold.ask.item.clone(),
                shown_on,
                permit: hold.ask.permit.clone(),
                sink: hold.ask.sink.clone(),
                site: hold.site.clone(),
                gathers,
                transfers: vec![id],
            },
        );
        hold.request = Some(request);
        transfer.deadline = DecisionDeadline::new(DecisionPhase::SitePermission, Instant::now());
        let (permit, sink) = (hold.ask.permit.clone(), hold.ask.sink.clone());
        drop(prompts);
        drop(active);
        self.changed(profile);
        permit.emit(
            &sink,
            EngineEvent::DownloadPermissionRequested {
                id: shown_on,
                prompt,
            },
        );
        true
    }

    /// The person's answer to `request` on `item`. False when nothing waits
    /// on it there.
    pub(in crate::host) fn answer_site(
        self: &Rc<Self>,
        item: ItemId,
        request: u32,
        allow: bool,
    ) -> bool {
        let prompt = {
            let mut prompts = self.prompts.borrow_mut();
            match prompts.get(&request) {
                Some(prompt) if prompt.shown_on == item && prompt.item.get() == item => {
                    prompts.remove(&request)
                }
                _ => None,
            }
        };
        let Some(prompt) = prompt else {
            return false;
        };
        for id in prompt.transfers {
            let preferences = {
                let mut active = self.active.borrow_mut();
                let Some(transfer) = active.get_mut(&id) else {
                    continue;
                };
                let Some(hold) = transfer.site.take() else {
                    continue;
                };
                let remembered = self
                    .sites
                    .borrow()
                    .get(&transfer.partition.profile())
                    .and_then(|sites| {
                        site_answer(
                            sites.get(&hold.site).copied(),
                            sites.get(&hold.file_origin).copied(),
                        )
                    });
                let expired = transfer.deadline.expired(Instant::now());
                if !download_answer_allows(allow, remembered, expired) {
                    None
                } else {
                    transfer.confirmed = true;
                    transfer.deadline =
                        DecisionDeadline::new(DecisionPhase::Admission, Instant::now());
                    hold.preferences
                }
            };
            match preferences {
                Some(preferences) => self.choose_destination(id, preferences),
                None => self.cancel(id, None),
            }
        }
        true
    }

    /// The transfer stops waiting on its prompt; a prompt nothing waits on
    /// any more is taken down.
    pub(super) fn release_site(&self, id: DownloadId) {
        let request = self
            .active
            .borrow_mut()
            .get_mut(&id)
            .and_then(|transfer| transfer.site.take())
            .and_then(|hold| hold.request);
        let Some(request) = request else {
            return;
        };
        let ended = {
            let mut prompts = self.prompts.borrow_mut();
            let Some(prompt) = prompts.get_mut(&request) else {
                return;
            };
            prompt.transfers.retain(|transfer| *transfer != id);
            if !prompt.transfers.is_empty() {
                return;
            }
            prompts.remove(&request)
        };
        if let Some(prompt) = ended {
            prompt.permit.emit(
                &prompt.sink,
                EngineEvent::DownloadPermissionEnded {
                    id: prompt.shown_on,
                    request,
                },
            );
        }
    }

    /// Whether a transfer waits for the person, which only its page going
    /// away or its deadline ends.
    pub(super) fn waits_for_site(transfer: &Transfer) -> bool {
        transfer
            .site
            .as_ref()
            .is_some_and(|hold| hold.request.is_some())
    }

    /// Whether a transfer is held for the site question at all, including
    /// the moment before its card is shown.
    pub(super) fn has_site_hold(transfer: &Transfer) -> bool {
        transfer.site.is_some()
    }

    /// The page a waiting transfer came from is still the one it was.
    pub(super) fn site_source_current(transfer: &Transfer) -> bool {
        transfer
            .site
            .as_ref()
            .is_some_and(|hold| hold.ask.permit.active_token().is_some())
            && transfer.source.as_ref().is_some_and(Source::current)
    }
}

impl crate::host::EngineHost {
    pub(crate) fn set_download_sites(
        &mut self,
        profile: ProfileId,
        sites: Vec<(PageOrigin, bool)>,
    ) {
        if self.erasure_tombstones.contains(&profile) {
            return;
        }
        if let Some(downloads) = &self.downloads {
            downloads.set_sites(profile, sites);
        }
    }

    pub(crate) fn answer_download_permission(&mut self, item: ItemId, request: u32, allow: bool) {
        if let Some(downloads) = self.downloads.clone() {
            downloads.answer_site(item, request, allow);
        }
    }
}

#[cfg(test)]
#[cfg(target_os = "windows")]
mod tests {
    use super::*;

    #[test]
    fn windows_classifies_the_source_without_inventing_a_click() {
        // An explicit browser command never reaches the site gate as a
        // page download, whatever the popup flags say.
        assert_eq!(
            windows_source(true, true, true),
            DownloadSource::ExplicitCommand
        );
        assert_eq!(
            windows_source(true, false, false),
            DownloadSource::ExplicitCommand
        );
        // The one trusted signal: a click opened this popup tab, and this
        // is its first download (the opener's flag is consumed once).
        assert_eq!(
            windows_source(false, true, true),
            DownloadSource::PopupUserInitiated
        );
        // A popup opened by itself is not a click.
        assert_eq!(
            windows_source(false, true, false),
            DownloadSource::PopupUninitiated
        );
        // An ordinary download in an existing document stays unknown even
        // when a stale opener flag is still around: the flag describes
        // only the popup's first download, never a later one.
        assert_eq!(
            windows_source(false, false, true),
            DownloadSource::UnknownGesture
        );
        assert_eq!(
            windows_source(false, false, false),
            DownloadSource::UnknownGesture
        );
    }

    #[test]
    fn windows_admits_single_downloads_and_keeps_every_refusal() {
        for document in [None, Some(true), Some(false)] {
            for file in [None, Some(true), Some(false)] {
                let answer = super::site_answer(document, file);
                assert_eq!(
                    answer == Some(false),
                    document == Some(false) || file == Some(false)
                );
                assert_eq!(
                    answer == Some(true),
                    document == Some(true) && file != Some(false)
                );
            }
        }
        let gate = |remembered, loaded, explicit, initial, clicked| {
            windows_download_gate(
                remembered,
                loaded,
                windows_source(explicit, initial, clicked),
            )
        };
        // Product policy: a first single download from a new site opens
        // without the site card — in an existing tab (gesture unknown)
        // and in a click-opened popup alike.
        assert_eq!(gate(None, true, false, false, false), DownloadGate::Open);
        assert_eq!(gate(None, true, false, true, true), DownloadGate::Open);
        assert_eq!(
            gate(Some(true), true, false, false, false),
            DownloadGate::Open
        );
        // A popup opened by itself still asks about this one download.
        assert_eq!(gate(None, true, false, true, false), DownloadGate::Ask);
        assert_eq!(
            gate(Some(true), true, false, true, false),
            DownloadGate::Ask
        );
        // An explicit block refuses every source.
        assert_eq!(
            gate(Some(false), true, false, false, false),
            DownloadGate::Refuse
        );
        assert_eq!(
            gate(Some(false), true, false, true, true),
            DownloadGate::Refuse
        );
        assert_eq!(
            gate(Some(false), true, false, true, false),
            DownloadGate::Refuse
        );
        // Decisions that could not be loaded refuse instead of posing as
        // an empty list; a successfully loaded empty list admits.
        assert_eq!(gate(None, false, false, false, false), DownloadGate::Refuse);
        assert_eq!(
            gate(Some(true), false, false, false, false),
            DownloadGate::Refuse
        );
        assert_eq!(gate(None, true, false, false, false), DownloadGate::Open);
    }
}
