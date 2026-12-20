//! Trusted, process-local vault lifecycle. Nothing in this module is a wire type.

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ScopeStamp {
    profile: String,
    generation: u64,
}

impl ScopeStamp {
    pub(crate) fn profile(&self) -> &str {
        &self.profile
    }
}

#[derive(Default)]
pub(crate) struct ScopeGate {
    stamp: Option<ScopeStamp>,
    generation: u64,
}

impl ScopeGate {
    /// Changes authority only from the native projection. An absent, invalid,
    /// or private profile is never eligible.
    pub(crate) fn project(&mut self, current: Option<(&str, bool)>) {
        let next = current.and_then(|(id, persistent)| {
            (persistent
                && !id.is_empty()
                && id.len() <= 96
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
            .then_some(id)
        });
        if self.stamp.as_ref().map(ScopeStamp::profile) == next {
            return;
        }
        let Some(generation) = self.generation.checked_add(1) else {
            self.stamp = None;
            return;
        };
        self.generation = generation;
        self.stamp = next.map(|profile| ScopeStamp {
            profile: profile.to_owned(),
            generation,
        });
    }

    pub(crate) fn capture(&self) -> Option<ScopeStamp> {
        self.stamp.clone()
    }

    pub(crate) fn matches(&self, stamp: &ScopeStamp) -> bool {
        self.stamp.as_ref() == Some(stamp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_trusted_persistent_profile_can_issue_an_operation_scope() {
        let mut observed = ScopeGate::default();
        assert!(observed.capture().is_none());
        observed.project(Some(("profile_a", false)));
        assert!(observed.capture().is_none());
        observed.project(Some(("../other-profile", true)));
        assert!(observed.capture().is_none());
        observed.project(Some(("profile_a", true)));
        let ticket = observed.capture().expect("persistent profile");
        assert_eq!(ticket.profile(), "profile_a");
        assert!(observed.matches(&ticket));
    }

    #[test]
    fn a_profile_transition_revokes_tickets_even_after_returning_to_the_same_id() {
        let mut observed = ScopeGate::default();
        observed.project(Some(("profile_a", true)));
        let earlier = observed.capture().unwrap();
        observed.project(Some(("profile_a", true)));
        assert!(observed.matches(&earlier));
        observed.project(Some(("private", false)));
        assert!(!observed.matches(&earlier));
        observed.project(Some(("profile_a", true)));
        assert!(!observed.matches(&earlier));
        assert!(observed.matches(&observed.capture().unwrap()));
    }

    #[test]
    fn a_lost_native_projection_fails_closed_before_a_commit() {
        let mut observed = ScopeGate::default();
        observed.project(Some(("profile-a", true)));
        let started = observed.capture().unwrap();
        observed.project(None);
        assert!(observed.capture().is_none());
        assert!(!observed.matches(&started));
        observed.project(Some(("profile-b", true)));
        assert!(!observed.matches(&started));
    }
}
