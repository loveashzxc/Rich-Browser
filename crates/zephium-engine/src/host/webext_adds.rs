//! One native extension add per profile at a time, and what happens to it while
//! it runs. WebView2 takes seconds to unpack a large package, so the answer
//! arrives long after the request.

use std::collections::HashMap;

use zephium_core::ids::{ExtensionInstallId, ProfileId};
use zephium_core::ports::engine::WebExtensionLoad;

pub(super) enum Cancel {
    /// Turned off, replaced, or its profile is going: the late item is disabled.
    Disable,
    /// Removed by the person: its native record is erased once the add answers.
    Remove(Box<WebExtensionLoad>),
}

pub(super) struct Running<T> {
    pub(super) load: WebExtensionLoad,
    pub(super) generation: u64,
    pub(super) cancel: Option<Cancel>,
    pub(super) expired: bool,
    pub(super) native: T,
}

#[derive(Debug, PartialEq)]
pub(super) enum Admission {
    Start(WebExtensionLoad),
    /// Settled later: by the running add, or after it has answered.
    Wait,
    /// The running add is past its budget and nothing may start behind it.
    Stuck,
}

pub(super) struct Adds<T> {
    running: HashMap<ProfileId, Running<T>>,
    waiting: Vec<(ProfileId, WebExtensionLoad)>,
}

impl<T> Default for Adds<T> {
    fn default() -> Self {
        Self {
            running: HashMap::new(),
            waiting: Vec::new(),
        }
    }
}

impl<T> Adds<T> {
    pub(super) fn request(&mut self, profile: ProfileId, load: WebExtensionLoad) -> Admission {
        self.unqueue(profile, load.install);
        let Some(running) = self.running.get_mut(&profile) else {
            return Admission::Start(load);
        };
        if running.load.install == load.install {
            if running.load == load && running.cancel.is_none() && !running.expired {
                return Admission::Wait;
            }
            running.cancel.get_or_insert(Cancel::Disable);
        }
        if running.expired {
            return Admission::Stuck;
        }
        self.waiting.push((profile, load));
        Admission::Wait
    }

    pub(super) fn started(&mut self, profile: ProfileId, running: Running<T>) {
        self.running.insert(profile, running);
    }

    /// Returns whether the running add is for this installation.
    pub(super) fn cancel(
        &mut self,
        profile: ProfileId,
        install: ExtensionInstallId,
        cancel: Cancel,
    ) -> bool {
        self.unqueue(profile, install);
        let Some(running) = self
            .running
            .get_mut(&profile)
            .filter(|running| running.load.install == install)
        else {
            return false;
        };
        if matches!(cancel, Cancel::Remove(_)) || running.cancel.is_none() {
            running.cancel = Some(cancel);
        }
        true
    }

    /// The native add answered; only now may the profile start another.
    pub(super) fn answer(&mut self, profile: ProfileId, generation: u64) -> Option<Running<T>> {
        if self.running.get(&profile)?.generation != generation {
            return None;
        }
        self.running.remove(&profile)
    }

    pub(super) fn next(&mut self, profile: ProfileId) -> Option<WebExtensionLoad> {
        if self.running.contains_key(&profile) {
            return None;
        }
        let index = self
            .waiting
            .iter()
            .position(|(owner, _)| *owner == profile)?;
        Some(self.waiting.remove(index).1)
    }

    /// Returns the installations to report as not started. The add itself stays
    /// until it answers.
    pub(super) fn expire(
        &mut self,
        profile: ProfileId,
        generation: u64,
    ) -> Vec<ExtensionInstallId> {
        let Some(running) = self
            .running
            .get_mut(&profile)
            .filter(|running| running.generation == generation && !running.expired)
        else {
            return Vec::new();
        };
        running.expired = true;
        let mut failed: Vec<_> = running
            .cancel
            .is_none()
            .then_some(running.load.install)
            .into_iter()
            .collect();
        self.waiting.retain(|(owner, load)| {
            if *owner == profile {
                failed.push(load.install);
            }
            *owner != profile
        });
        failed
    }

    /// The profile's extensions are being retired. Returns what the running add
    /// holds natively, for the caller to close.
    pub(super) fn forget(&mut self, profile: ProfileId) -> Option<&mut T> {
        self.waiting.retain(|(owner, _)| *owner != profile);
        let running = self.running.get_mut(&profile)?;
        running.cancel.get_or_insert(Cancel::Disable);
        Some(&mut running.native)
    }

    /// The browser process is gone, so its add can no longer answer or touch a
    /// later one.
    pub(super) fn abandon(&mut self, profile: ProfileId) {
        self.running.remove(&profile);
    }

    pub(super) fn running(&self) -> impl Iterator<Item = (&ProfileId, &Running<T>)> {
        self.running.iter()
    }

    fn unqueue(&mut self, profile: ProfileId, install: ExtensionInstallId) {
        self.waiting
            .retain(|(owner, load)| *owner != profile || load.install != install);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(install: u128, root: &str) -> WebExtensionLoad {
        WebExtensionLoad {
            install: ExtensionInstallId::from(install),
            extension_id: "a".repeat(32),
            root: root.into(),
            permissions: vec![],
            external_native_messaging: false,
            native_messaging_grantable: false,
            match_patterns: vec![],
            start_background: false,
        }
    }

    fn start(adds: &mut Adds<()>, profile: ProfileId, wanted: WebExtensionLoad, generation: u64) {
        let Admission::Start(load) = adds.request(profile, wanted) else {
            panic!("expected to start");
        };
        adds.started(
            profile,
            Running {
                load,
                generation,
                cancel: None,
                expired: false,
                native: (),
            },
        );
    }

    #[test]
    fn a_profile_starts_the_next_add_only_after_the_answer() {
        let mut adds = Adds::default();
        let profile = ProfileId::generate();
        let other = ProfileId::generate();
        start(&mut adds, profile, load(1, "a"), 1);
        assert_eq!(adds.request(profile, load(2, "b")), Admission::Wait);
        assert_eq!(adds.request(profile, load(2, "b")), Admission::Wait);
        assert_eq!(adds.next(profile), None);
        // Another profile is not held back.
        assert!(matches!(
            adds.request(other, load(3, "c")),
            Admission::Start(_)
        ));
        assert!(adds.answer(profile, 7).is_none());
        assert_eq!(adds.next(profile), None);
        assert!(adds
            .answer(profile, 1)
            .is_some_and(|done| done.cancel.is_none()));
        assert_eq!(adds.next(profile), Some(load(2, "b")));
        assert_eq!(adds.next(profile), None);
    }

    #[test]
    fn a_repeat_after_cancel_waits_so_the_old_answer_cannot_touch_it() {
        let mut adds = Adds::default();
        let profile = ProfileId::generate();
        let install = ExtensionInstallId::from(1);
        start(&mut adds, profile, load(1, "a"), 1);
        // The same package asked for again is the same add.
        assert_eq!(adds.request(profile, load(1, "a")), Admission::Wait);
        assert_eq!(adds.next(profile), None);
        assert!(adds.cancel(profile, install, Cancel::Disable));
        assert_eq!(adds.request(profile, load(1, "a")), Admission::Wait);
        let old = adds.answer(profile, 1).expect("the cancelled add answers");
        assert!(matches!(old.cancel, Some(Cancel::Disable)));
        assert_eq!(adds.next(profile), Some(load(1, "a")));
    }

    #[test]
    fn a_new_package_cancels_the_running_one() {
        let mut adds = Adds::default();
        let profile = ProfileId::generate();
        start(&mut adds, profile, load(1, "a"), 1);
        assert_eq!(adds.request(profile, load(1, "b")), Admission::Wait);
        assert!(adds
            .answer(profile, 1)
            .is_some_and(|done| done.cancel.is_some()));
        assert_eq!(adds.next(profile), Some(load(1, "b")));
    }

    #[test]
    fn removal_outranks_disabling_and_drops_the_queued_request() {
        let mut adds = Adds::default();
        let profile = ProfileId::generate();
        let install = ExtensionInstallId::from(1);
        start(&mut adds, profile, load(1, "a"), 1);
        assert!(adds.cancel(profile, install, Cancel::Disable));
        assert!(adds.cancel(profile, install, Cancel::Remove(Box::new(load(1, "a")))));
        assert!(adds.cancel(profile, install, Cancel::Disable));
        assert!(!adds.cancel(profile, ExtensionInstallId::from(2), Cancel::Disable));
        let done = adds.answer(profile, 1).expect("answers");
        assert!(matches!(done.cancel, Some(Cancel::Remove(_))));
        assert_eq!(adds.next(profile), None);
    }

    #[test]
    fn an_expired_add_fails_what_waits_and_still_blocks_the_profile() {
        let mut adds = Adds::default();
        let profile = ProfileId::generate();
        start(&mut adds, profile, load(1, "a"), 1);
        assert_eq!(adds.request(profile, load(2, "b")), Admission::Wait);
        assert!(adds.expire(profile, 9).is_empty());
        assert_eq!(
            adds.expire(profile, 1),
            vec![ExtensionInstallId::from(1), ExtensionInstallId::from(2)]
        );
        assert!(adds.expire(profile, 1).is_empty());
        assert_eq!(adds.request(profile, load(3, "c")), Admission::Stuck);
        assert_eq!(adds.request(profile, load(1, "a")), Admission::Stuck);
        assert_eq!(adds.next(profile), None);
        assert!(adds.answer(profile, 1).is_some_and(|done| done.expired));
        assert!(matches!(
            adds.request(profile, load(3, "c")),
            Admission::Start(_)
        ));
    }

    #[test]
    fn retiring_a_profile_cancels_without_forgetting_the_running_add() {
        let mut adds = Adds::default();
        let profile = ProfileId::generate();
        start(&mut adds, profile, load(1, "a"), 1);
        assert_eq!(adds.request(profile, load(2, "b")), Admission::Wait);
        assert!(adds.forget(profile).is_some());
        assert_eq!(adds.request(profile, load(2, "b")), Admission::Wait);
        assert!(adds
            .answer(profile, 1)
            .is_some_and(|done| done.cancel.is_some()));
        assert_eq!(adds.next(profile), Some(load(2, "b")));

        start(&mut adds, profile, load(1, "a"), 2);
        adds.abandon(profile);
        assert!(adds.answer(profile, 2).is_none());
        assert_eq!(adds.running().count(), 0);
    }
}
