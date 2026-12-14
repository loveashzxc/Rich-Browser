//! Trackpad feedback for gestures that commit. Rate limited, and a no-op
//! where the platform has none.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Haptic {
    /// Snapping into a slot.
    Align,
    /// Crossing into a new state: a gesture committing.
    Level,
}

pub fn haptic(_kind: Haptic) {}
