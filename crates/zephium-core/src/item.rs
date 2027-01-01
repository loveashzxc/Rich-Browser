//! A sidebar item: folder or tab. A pinned tab is a bookmark that can be
//! alive; there is no separate bookmarks model.

use url::Url;

use crate::ids::{ItemId, SpaceId};

pub const MAX_PAGE_TITLE_CHARS: usize = 512;
pub const MAX_CUSTOM_TAB_TITLE_CHARS: usize = 160;

pub fn sanitize_custom_tab_title(value: &str) -> Option<String> {
    let clean: String = value
        .trim()
        .chars()
        .filter(|c| page_title_char_is_allowed(*c))
        .take(MAX_CUSTOM_TAB_TITLE_CHARS)
        .collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_owned())
}

fn page_title_char_is_allowed(c: char) -> bool {
    !c.is_control()
        && !matches!(
            c,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// Reports whether a title is already in the canonical representation used
/// by browser chrome. This is the allocation-free validation counterpart to
/// [`sanitize_page_title`] for trusted-state projection boundaries.
pub fn page_title_is_sanitized(title: &str) -> bool {
    if title.is_empty() {
        return false;
    }
    let mut characters = 0_usize;
    for c in title.chars() {
        if !page_title_char_is_allowed(c) {
            return false;
        }
        characters += 1;
        if characters > MAX_PAGE_TITLE_CHARS {
            return false;
        }
    }
    true
}

/// Page titles and legacy/session titles are equally untrusted. Keep one
/// canonical sanitizer so restored data cannot bypass the renderer boundary.
pub fn sanitize_page_title(title: &str) -> String {
    let title: String = title
        .chars()
        .filter(|c| page_title_char_is_allowed(*c))
        .take(MAX_PAGE_TITLE_CHARS)
        .collect();
    if title.is_empty() {
        "Untitled".into()
    } else {
        title
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Active,
    Inactive,
    Hibernated,
}

/// A browser-owned page has no URL or native content WebView. The closed
/// discriminator can later be extended for independently owned documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserOwnedTab {
    Settings,
    Extensions,
    /// Opaque tab marker only. The local path never enters the item graph.
    LocalFile,
    /// The source of a page, shown read-only. Transient: it holds a document
    /// the shell keeps in memory, so it is never saved with the session.
    Source,
}

impl BrowserOwnedTab {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Settings => "Settings",
            Self::Extensions => "Extensions",
            Self::LocalFile => "📄",
            Self::Source => "Page Source",
        }
    }
}

/// Content ownership is separate from a committed network URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabContent {
    Web,
    BrowserOwned(BrowserOwnedTab),
    /// Native guest ownership is bound separately by the extension broker.
    /// This marker carries no URL, install ID, or execution authority.
    ExtensionOwned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SpaceSection {
    Pinned,
    Today,
}

/// Where an item lives: a space's Essentials (`Favorites`) or a section of
/// a space. Children of a folder share the folder's placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Placement {
    Favorites {
        space: SpaceId,
    },
    Space {
        space: SpaceId,
        section: SpaceSection,
    },
}

#[derive(Clone, Debug)]
pub struct TabState {
    pub content: TabContent,
    pub title: String,
    /// A personal label in chrome; it never replaces the page title.
    pub custom_title: Option<Box<str>>,
    /// The name of the local file this tab shows. Runtime only: whatever is
    /// saved, recorded or handed on takes `title`, the opaque marker.
    pub(crate) document_name: Option<Box<str>>,
    pub url: Option<Url>,
    pub loading: bool,
    /// Something the page asked for that waits on the person. Runtime only,
    /// and cleared when the tab commits another document.
    pub page_request: Option<Box<PageRequest>>,
    /// Counts the requests set on this tab, so an answer names the one it
    /// was shown.
    pub page_request_serial: u32,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub zoom: f64,
    pub lifecycle: Lifecycle,
    /// When the person last had this tab in front, in Unix milliseconds.
    /// Persisted, so archiving idle tabs holds across a relaunch.
    pub last_active_ms: Option<u64>,
    /// The last navigation the person asked for that did not load. Runtime
    /// only: never persisted, and cleared by the next attempt or commit.
    pub failure: Option<Box<NavigationFailure>>,
    /// Process-local native state, never restored or persisted.
    pub capture: Option<(
        crate::ports::engine::NavigationPresentationId,
        crate::ports::engine::MediaCaptureState,
    )>,
    /// Sound and mute. Process-local: never restored or persisted.
    pub audio: crate::audio::TabAudio,
    // Distinct from `url`: a restored/hibernated tab has a url but no live view.
    pub(crate) view: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageRequest {
    /// A link for an application on this computer, and that application's
    /// name when the system knows one.
    ExternalApp {
        url: Url,
        app: Option<String>,
        /// The site that asked, kept for an "always" answer and named on the
        /// card.
        site: Option<crate::permissions::PageOrigin>,
    },
    /// A new tab the page tried to open that was not let through, with its
    /// address when it was an ordinary web page.
    Popup { url: Option<Url> },
    /// A native address was unreadable or too large to open. No partial URL
    /// or authority to retry is retained; this notice can only be dismissed.
    NavigationRefused { embedded: bool },
    /// The site or its proxy asks to sign in; the engine holds the request.
    HttpAuth(crate::http_auth::HttpAuthPrompt),
    /// The site wants to save a file; the engine holds the download.
    Download(crate::permissions::DownloadPermissionPrompt),
    /// AutoFill was asked for on a page that is not encrypted.
    InsecureAutofill,
    /// The page stopped responding; the person may wait or end it.
    Unresponsive,
    /// What the text of a picture the person chose came to.
    ImageText(crate::image_text::ImageText),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationFailure {
    pub url: Url,
    pub reason: crate::ports::engine::NavigationFailureReason,
    /// The engine replaced the page with an empty error document. The view
    /// stays out of the layout, history intact, until another document
    /// commits in it.
    pub covers_page: bool,
    /// A refused page the person may open anyway: only where the refusal is
    /// Zephium's own check, which an allowance lifts.
    pub can_continue: bool,
}

impl TabState {
    /// What the person sees as the title. Never to be saved.
    pub fn shown_title(&self) -> &str {
        self.document_name.as_deref().unwrap_or(&self.title)
    }

    pub(crate) fn new() -> Self {
        Self {
            content: TabContent::Web,
            title: "New Tab".into(),
            custom_title: None,
            document_name: None,
            url: None,
            loading: false,
            page_request: None,
            page_request_serial: 0,
            can_go_back: false,
            can_go_forward: false,
            zoom: 1.0,
            lifecycle: Lifecycle::Inactive,
            last_active_ms: None,
            failure: None,
            capture: None,
            audio: crate::audio::TabAudio::default(),
            view: false,
        }
    }

    pub(crate) fn browser_owned(page: BrowserOwnedTab) -> Self {
        Self {
            content: TabContent::BrowserOwned(page),
            title: page.title().into(),
            ..Self::new()
        }
    }

    pub(crate) fn extension_owned() -> Self {
        Self {
            content: TabContent::ExtensionOwned,
            title: "Extension".into(),
            ..Self::new()
        }
    }

    pub fn has_view(&self) -> bool {
        self.view
    }

    /// Whether the native view is laid out: it lives and no failure covers
    /// it.
    pub fn shows_page(&self) -> bool {
        self.view && !self.failure_covers_page()
    }

    pub fn failure_covers_page(&self) -> bool {
        self.failure
            .as_ref()
            .is_some_and(|failure| failure.covers_page)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderColor {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl FolderColor {
    pub const PALETTE: [Self; 6] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::PALETTE.into_iter().find(|color| color.id() == id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct FolderAppearance {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<FolderColor>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub show_title: bool,
}

impl FolderAppearance {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

// A damaged or obsolete palette token must not discard
// the tab tree, focus or windows when restoring an older/partially bad file.
impl<'de> serde::Deserialize<'de> for FolderAppearance {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            color: Option<String>,
            #[serde(default)]
            show_title: bool,
        }
        let wire = <Wire as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self {
            color: wire.color.as_deref().and_then(FolderColor::from_id),
            show_title: wire.show_title,
        })
    }
}
#[derive(Clone, Debug)]
pub enum ItemKind {
    Folder {
        name: String,
        collapsed: bool,
        appearance: FolderAppearance,
    },
    Tab(TabState),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: ItemId,
    pub parent: Option<ItemId>,
    pub placement: Placement,
    pub kind: ItemKind,
}

impl Item {
    pub fn tab(&self) -> Option<&TabState> {
        match &self.kind {
            ItemKind::Tab(t) => Some(t),
            ItemKind::Folder { .. } => None,
        }
    }

    pub(crate) fn tab_mut(&mut self) -> Option<&mut TabState> {
        match &mut self.kind {
            ItemKind::Tab(t) => Some(t),
            ItemKind::Folder { .. } => None,
        }
    }
}
