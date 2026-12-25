//! When to make a copy, and which copies to keep. Times are Unix seconds.

/// A copy waits for this long without a change,
pub const QUIET: u64 = 10 * 60;
/// but no longer than this after the first change it lacks; and it comes no
/// sooner than this after the one before.
pub const APART: u64 = 60 * 60;

const DAY: u64 = 24 * 60 * 60;
const KEPT: u64 = 30 * DAY;

/// What a copy waits for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cadence {
    /// The first and the latest change no copy holds yet.
    changed: Option<(u64, u64)>,
    copied: Option<u64>,
}

impl Cadence {
    /// Something a backup holds changed.
    pub fn change(&mut self, now: u64) {
        let first = self.changed.map_or(now, |(first, _)| first);
        self.changed = Some((first, now));
    }

    /// Whether anything waits to be copied, as asked when the browser closes.
    pub fn pending(&self) -> bool {
        self.changed.is_some()
    }

    /// When the next copy is due, if one is.
    pub fn due(&self) -> Option<u64> {
        let apart = self.copied.map_or(0, |at| at.saturating_add(APART));
        self.changed.map(|(first, last)| {
            let quiet = last.saturating_add(QUIET);
            quiet.min(first.saturating_add(APART)).max(apart)
        })
    }

    /// A copy of the state at `taken` is safe on the other side. A change made
    /// in that second or after still waits: the copy may not hold it.
    pub fn copied(&mut self, taken: u64) {
        self.copied = Some(taken);
        self.changed = self
            .changed
            .filter(|(_, last)| *last >= taken)
            .map(|(first, last)| (first.max(taken), last));
    }
}

/// The copies to delete: everything of the last day stays, then one a day (the
/// latest) for thirty days. The newest copy stays however old it is.
pub fn expired<T: Clone>(copies: &[(T, u64)], now: u64) -> Vec<T> {
    let mut newest_first: Vec<&(T, u64)> = copies.iter().collect();
    newest_first.sort_by_key(|copy| std::cmp::Reverse(copy.1));
    let mut days = std::collections::HashSet::new();
    let mut gone = Vec::new();
    for (index, (id, taken)) in newest_first.into_iter().enumerate() {
        let age = now.saturating_sub(*taken);
        let first_of_day = days.insert(taken / DAY);
        if index > 0 && age >= DAY && (age >= KEPT || !first_of_day) {
            gone.push(id.clone());
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_waits_for_quiet_and_for_an_hour() {
        let mut cadence = Cadence::default();
        assert_eq!(cadence.due(), None);
        cadence.change(1_000);
        cadence.change(1_100);
        assert_eq!(cadence.due(), Some(1_100 + QUIET));
        cadence.copied(1_700);
        assert!(!cadence.pending());
        cadence.change(1_800);
        assert_eq!(cadence.due(), Some(1_700 + APART));
        // A change made while the copy was on its way still waits, and so
        // does one of the same second.
        cadence.change(9_000);
        cadence.copied(8_900);
        assert_eq!(cadence.due(), Some(8_900 + APART));
        cadence.copied(9_000);
        assert!(cadence.pending());
        cadence.copied(9_001);
        assert!(!cadence.pending());
    }

    #[test]
    fn work_without_a_pause_is_copied_within_the_hour() {
        let mut cadence = Cadence::default();
        for now in (10_000..10_000 + APART).step_by(60) {
            cadence.change(now);
            assert!(cadence.due().unwrap() >= now.min(10_000 + APART - 1));
        }
        assert_eq!(cadence.due(), Some(10_000 + APART));
    }

    #[test]
    fn a_day_in_full_then_one_a_day_for_thirty() {
        let now = 100 * DAY + DAY / 2;
        let copies = [
            ("an hour ago", now - 3600),
            ("five hours ago", now - 5 * 3600),
            ("yesterday, late", 99 * DAY + 3600),
            ("yesterday, early", 99 * DAY + 60),
            ("29 days ago", now - 29 * DAY),
            ("31 days ago", now - 31 * DAY),
        ];
        assert_eq!(expired(&copies, now), ["yesterday, early", "31 days ago"]);
        // The last good copy stays whatever its age.
        assert!(expired(&[("old", now - 90 * DAY)], now).is_empty());
        assert_eq!(
            expired(&[("old", now - 90 * DAY), ("older", now - 91 * DAY)], now),
            ["older"]
        );
    }
}
