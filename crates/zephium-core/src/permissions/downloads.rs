//! Whether a site may save files to this computer. On platforms that
//! report the initiating gesture, the first download from a site waits for
//! the person and the answer is kept per profile and site; a download
//! nobody clicked is confirmed even on a site that is allowed. On Windows
//! the initiating gesture of an ordinary download is not reported, so a
//! single download is admitted by product policy instead (see
//! `windows_download_gate`), an explicit block still refuses, and
//! WebView2's own prompt keeps guarding automatic download series.

use super::PageOrigin;

/// Sites one profile keeps a download decision for.
pub const MAX_DOWNLOAD_SITES: usize = 512;

/// How long a download waits for the person before it is cancelled.
pub const DOWNLOAD_PERMISSION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// What one site may do with downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadGate {
    /// Saved without asking.
    Open,
    /// The person is asked first.
    Ask,
    /// Refused without asking.
    Refuse,
}

/// The gate for one download. `remembered` is the site's saved decision,
/// true for Allow and false for Block. `clicked` is false only when the
/// engine reports that nobody clicked.
pub const fn download_gate(remembered: Option<bool>, clicked: bool) -> DownloadGate {
    match (remembered, clicked) {
        (Some(false), _) => DownloadGate::Refuse,
        (Some(true), true) => DownloadGate::Open,
        _ => DownloadGate::Ask,
    }
}

/// Where a download came from, as far as the platform can honestly say.
/// Absence of information is its own class, never a reported user action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadSource {
    /// The person started it from the browser itself (menu or command).
    ExplicitCommand,
    /// First download of a popup that a confirmed native user action opened.
    PopupUserInitiated,
    /// First download of a popup opened without a confirmed user action.
    PopupUninitiated,
    /// An ordinary download in an existing document whose initiating
    /// gesture the platform does not report (Windows `DownloadStarting`
    /// says neither who clicked nor which frame asked).
    UnknownGesture,
}

/// The Windows gate for one download. An explicit site Block always wins,
/// and a profile whose saved decisions could not be read refuses rather
/// than treating a failed load as an empty list. A single download is
/// admitted without the browser's own site card: in an existing document
/// by the single-download policy, and in a popup opened by a confirmed
/// user action likewise. A popup opened by itself still asks per download
/// on a site that is not blocked, as on macOS. Remembered Allow never
/// disables WebView2's own multiple-automatic-downloads control, which
/// stays with the native prompt; admitting the first download here never
/// writes a permanent site decision.
pub const fn windows_download_gate(
    remembered: Option<bool>,
    sites_loaded: bool,
    source: DownloadSource,
) -> DownloadGate {
    match source {
        _ if !sites_loaded => DownloadGate::Refuse,
        _ if matches!(remembered, Some(false)) => DownloadGate::Refuse,
        DownloadSource::PopupUninitiated => DownloadGate::Ask,
        _ => DownloadGate::Open,
    }
}

/// Whether the person's Allow lets a held download go on. A site blocked
/// since the card was shown stays blocked, and an answer after the wait is
/// over counts as Not now.
pub const fn download_answer_allows(allow: bool, remembered: Option<bool>, expired: bool) -> bool {
    allow && !expired && !matches!(remembered, Some(false))
}

/// A download the person is asked about, under the address field of the tab
/// it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadPermissionPrompt {
    /// Per-tab, never zero.
    pub request: u32,
    /// The site the tab shows; the decision is kept for it.
    pub site: PageOrigin,
    /// The suggested file name, already made safe.
    pub filename: String,
    /// The site is already allowed; only this download is asked about.
    pub allowed: bool,
    /// The engine reports that nobody clicked anything that downloads.
    pub unclicked: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_site_never_asks_and_an_allowed_one_asks_only_without_a_click() {
        assert_eq!(download_gate(Some(false), true), DownloadGate::Refuse);
        assert_eq!(download_gate(Some(false), false), DownloadGate::Refuse);
        assert_eq!(download_gate(Some(true), true), DownloadGate::Open);
        assert_eq!(download_gate(Some(true), false), DownloadGate::Ask);
        assert_eq!(download_gate(None, true), DownloadGate::Ask);
        assert_eq!(download_gate(None, false), DownloadGate::Ask);
    }

    #[test]
    fn windows_admits_a_single_download_without_a_site_card_but_never_overrides_a_block() {
        use DownloadSource::*;
        // No saved decision: an ordinary single download (and a popup a
        // confirmed click opened) opens under the single-download policy.
        assert_eq!(
            windows_download_gate(None, true, UnknownGesture),
            DownloadGate::Open
        );
        assert_eq!(
            windows_download_gate(None, true, PopupUserInitiated),
            DownloadGate::Open
        );
        assert_eq!(
            windows_download_gate(Some(true), true, UnknownGesture),
            DownloadGate::Open
        );
        assert_eq!(
            windows_download_gate(Some(true), true, PopupUserInitiated),
            DownloadGate::Open
        );
        // An explicit browser command is never a site question.
        assert_eq!(
            windows_download_gate(None, true, ExplicitCommand),
            DownloadGate::Open
        );
        assert_eq!(
            windows_download_gate(Some(false), true, ExplicitCommand),
            DownloadGate::Refuse
        );
        assert_eq!(
            windows_download_gate(None, false, ExplicitCommand),
            DownloadGate::Refuse
        );
        // A popup nobody initiated still asks about this one download,
        // on a new site and on an allowed one alike.
        assert_eq!(
            windows_download_gate(None, true, PopupUninitiated),
            DownloadGate::Ask
        );
        assert_eq!(
            windows_download_gate(Some(true), true, PopupUninitiated),
            DownloadGate::Ask
        );
        // An explicit block refuses every source, click or not.
        for source in [PopupUserInitiated, PopupUninitiated, UnknownGesture] {
            assert_eq!(
                windows_download_gate(Some(false), true, source),
                DownloadGate::Refuse,
                "{source:?}"
            );
        }
        // Unavailable decisions are not an empty list: refuse until a
        // successful load proves there is no block to honor.
        for source in [PopupUserInitiated, PopupUninitiated, UnknownGesture] {
            assert_eq!(
                windows_download_gate(None, false, source),
                DownloadGate::Refuse,
                "{source:?}"
            );
            assert_eq!(
                windows_download_gate(Some(true), false, source),
                DownloadGate::Refuse,
                "{source:?}"
            );
        }
    }

    #[test]
    fn an_allow_is_refused_for_a_site_blocked_since_or_after_the_wait() {
        assert!(download_answer_allows(true, None, false));
        assert!(download_answer_allows(true, Some(true), false));
        assert!(!download_answer_allows(true, Some(false), false));
        assert!(!download_answer_allows(true, None, true));
        assert!(!download_answer_allows(false, Some(true), false));
    }
}
