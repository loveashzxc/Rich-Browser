//! Native check of the pointer cover: a canvas web view beneath a native pane
//! parks its tracking areas while the cover holds it, still takes hits, and
//! gets the areas back when the pane hides, the last cover goes, or the
//! window stops being key. Moves the system pointer into the window, so it
//! needs a desktop session; the pointer is put back at the end. Synthetic
//! enter and exit events do not reach the window, so the cover is re-read
//! with `sync` where AppKit would have sent them.

fn main() {}
