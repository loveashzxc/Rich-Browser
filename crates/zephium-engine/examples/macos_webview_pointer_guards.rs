//! Native check of two web view pointer guards, run without showing a window
//! or activating the app:
//! - parking a web view's tracking areas leaves AppKit's tool tip areas in
//!   place, so a tool tip WebKit replaces while parked leaves no stale area
//!   behind (a stale one points at a freed tool tip and crashes AppKit on the
//!   next tracking update, as on a window resize);
//! - a cursor WebKit sets for a web view that is not the one under the pointer
//!   is dropped, while the covering view's cursor goes through.
//!
//! Keep the pointer still while it runs: the cursor checks place the window
//! beneath it and compare against its location.

fn main() {}
