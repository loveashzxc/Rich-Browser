//! The menu a right click on a page opens, as chrome may know it.
//!
//! The engine keeps the native request and its command numbers. What leaves
//! it is this list: which commands apply, in the product's order, and never
//! an address. The one thing of the page's own is the start of the text the
//! person selected, which names the search for it.

/// One command of the page menu. The order of the variants is the order the
/// menu shows them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PageMenuCommand {
    OpenLinkInNewTab,
    OpenLinkBeside,
    OpenLinkPrivate,
    PreviewLink,
    CopyLinkAddress,
    SaveLink,
    OpenImageInNewTab,
    SaveImage,
    CopyImage,
    CopyImageAddress,
    CopyImageText,
    SaveMedia,
    Loop,
    ShowControls,
    PictureInPicture,
    Undo,
    Redo,
    Cut,
    Copy,
    SearchSelection,
    TranslateSelection,
    Paste,
    PasteWithoutFormatting,
    SelectAll,
    Back,
    Forward,
    Reload,
    BookmarkPage,
    CopyPageAddress,
    TranslatePage,
    /// An entry an installed extension added, or a group of them.
    Extension,
    SavePage,
    PrintPage,
    Inspect,
}

impl PageMenuCommand {
    /// The command a WebView2 menu item stands for, by the runtime's own
    /// unlocalized name. Every new window a page asks for opens as a tab, so
    /// both names of that command are one here.
    pub fn from_webview2(name: &str) -> Option<Self> {
        Some(match name {
            "openLinkInNewTab" | "openLinkInNewWindow" => Self::OpenLinkInNewTab,
            "saveLinkAs" => Self::SaveLink,
            "copyLinkLocation" | "copyLink" => Self::CopyLinkAddress,
            "openImageInNewTab" | "openImageInNewWindow" => Self::OpenImageInNewTab,
            "saveImageAs" => Self::SaveImage,
            "copyImage" => Self::CopyImage,
            "copyImageLocation" => Self::CopyImageAddress,
            "saveVideoAs" | "saveAudioAs" | "saveMediaAs" => Self::SaveMedia,
            "loop" => Self::Loop,
            "showAllControls" => Self::ShowControls,
            // The first is the runtime's own spelling.
            "pictureInPciture" | "pictureInPicture" => Self::PictureInPicture,
            "undo" => Self::Undo,
            "redo" => Self::Redo,
            "cut" => Self::Cut,
            "copy" => Self::Copy,
            "paste" => Self::Paste,
            "pasteAndMatchStyle" => Self::PasteWithoutFormatting,
            "selectAll" => Self::SelectAll,
            "back" => Self::Back,
            "forward" => Self::Forward,
            "reload" => Self::Reload,
            "extension" => Self::Extension,
            "inspectElement" => Self::Inspect,
            _ => return None,
        })
    }

    /// Whether choosing it makes the runtime ask to save a file.
    pub const fn saves(self) -> bool {
        matches!(self, Self::SaveLink | Self::SaveImage | Self::SaveMedia)
    }
}

/// A row of the browser's own, which the runtime has no command for. The
/// engine keeps what it is about until the row is chosen.
#[derive(Clone, PartialEq, Eq)]
pub enum PageMenuAction {
    OpenLinkBeside(String),
    OpenLinkPrivate(String),
    PreviewLink(String),
    SearchSelection(String),
    /// The address of Google Translate with the selected text, empty when the
    /// text is too long for one: the row is then shown but cannot be chosen.
    TranslateSelection(String),
    /// The address of Google Translate showing the page.
    TranslatePage(String),
    BookmarkPage,
    CopyPageAddress,
    SavePage,
    PrintPage,
    /// The address of the picture whose text is to be read. The engine
    /// does the reading itself.
    CopyImageText(String),
}

impl PageMenuAction {
    pub const fn command(&self) -> PageMenuCommand {
        match self {
            Self::OpenLinkBeside(_) => PageMenuCommand::OpenLinkBeside,
            Self::OpenLinkPrivate(_) => PageMenuCommand::OpenLinkPrivate,
            Self::PreviewLink(_) => PageMenuCommand::PreviewLink,
            Self::SearchSelection(_) => PageMenuCommand::SearchSelection,
            Self::TranslateSelection(_) => PageMenuCommand::TranslateSelection,
            Self::TranslatePage(_) => PageMenuCommand::TranslatePage,
            Self::BookmarkPage => PageMenuCommand::BookmarkPage,
            Self::CopyPageAddress => PageMenuCommand::CopyPageAddress,
            Self::SavePage => PageMenuCommand::SavePage,
            Self::PrintPage => PageMenuCommand::PrintPage,
            Self::CopyImageText(_) => PageMenuCommand::CopyImageText,
        }
    }
}

/// An address or what the person selected must not reach a log.
impl std::fmt::Debug for PageMenuAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.command().fmt(f)
    }
}

/// What the menu was opened on, as far as the browser's own rows need it.
#[derive(Default)]
pub struct PageMenuSubject {
    pub page: Option<String>,
    pub link: Option<String>,
    pub selection: Option<String>,
    pub editable: bool,
    /// A picture, a video or a sound rather than the page around it.
    pub media: bool,
    /// A private window sends nothing to a translation service.
    pub private: bool,
    /// The address of the picture clicked, when it was one.
    pub image: Option<String>,
}

impl PageMenuSubject {
    /// The browser's own rows for it. A field's text is not searched for: it
    /// may be anything the person typed.
    pub fn actions(self) -> Vec<PageMenuAction> {
        use PageMenuAction as Action;
        let web = |url: String| {
            (url.len() <= MAX_LINK_BYTES
                && (url.starts_with("https://") || url.starts_with("http://"))
                && crate::navigation::is_allowed_str(&url))
            .then_some(url)
        };
        if self.editable {
            return Vec::new();
        }
        let read = self
            .image
            .filter(|image| {
                ["https://", "http://", "data:", "blob:"]
                    .iter()
                    .any(|scheme| image.starts_with(scheme))
            })
            .map(Action::CopyImageText);
        let query = self.selection.as_deref().and_then(search_text);
        let translation = query.as_ref().filter(|_| !self.private).map(|_| {
            let selection = self.selection.as_deref().unwrap_or_default();
            Action::TranslateSelection(translate_text_address(selection).unwrap_or_default())
        });
        if let Some(link) = self.link {
            let mut actions = Vec::new();
            if let Some(link) = web(link) {
                actions.push(Action::OpenLinkBeside(link.clone()));
                actions.push(Action::OpenLinkPrivate(link.clone()));
                actions.push(Action::PreviewLink(link));
            }
            actions.extend(query.map(Action::SearchSelection));
            actions.extend(translation);
            actions.extend(read);
            return actions;
        }
        let Some(page) = self.page.and_then(web).filter(|_| !self.media) else {
            return read.into_iter().collect();
        };
        match query {
            Some(query) => [Some(Action::SearchSelection(query)), translation]
                .into_iter()
                .flatten()
                .chain([Action::PrintPage])
                .collect(),
            None if self.selection.is_some() => vec![Action::PrintPage],
            None => {
                let mut actions = vec![Action::BookmarkPage, Action::CopyPageAddress];
                actions.extend(
                    (!self.private)
                        .then(|| translate_page_address(&page))
                        .flatten()
                        .map(Action::TranslatePage),
                );
                actions.extend([Action::SavePage, Action::PrintPage]);
                actions
            }
        }
    }
}

const MAX_LINK_BYTES: usize = 8 * 1024;
/// The longest selection Google Translate takes in an address.
const MAX_TRANSLATE_CHARS: usize = 2000;
/// And the longest address: a first visit goes through a consent page that
/// encodes it a second time, and Google answers 400 past about 11 000.
const MAX_TRANSLATE_ADDRESS: usize = 6000;

/// The language translations are into: the interface's.
static TRANSLATE_INTO: std::sync::RwLock<&str> = std::sync::RwLock::new("en");

pub fn set_translation_language(language: &'static str) {
    *TRANSLATE_INTO
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = language;
}

fn translation_language() -> &'static str {
    *TRANSLATE_INTO
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Google Translate with `selection` filled in; none for text too long to
/// travel in an address, rather than a part of it.
fn translate_text_address(selection: &str) -> Option<String> {
    let text: String = selection.chars().take(MAX_TRANSLATE_CHARS + 1).collect();
    let text = text.trim();
    if text.is_empty() || selection.chars().count() > MAX_TRANSLATE_CHARS {
        return None;
    }
    let mut url = url::Url::parse("https://translate.google.com/").ok()?;
    url.query_pairs_mut()
        .append_pair("sl", "auto")
        .append_pair("tl", translation_language())
        .append_pair("text", text)
        .append_pair("op", "translate");
    Some(String::from(url)).filter(|url| url.len() <= MAX_TRANSLATE_ADDRESS)
}

/// Google Translate showing `page`, for a page on the public web only: an
/// address of this computer or its network is never sent out.
fn translate_page_address(page: &str) -> Option<String> {
    let parsed = url::Url::parse(page).ok()?;
    let public = match parsed.host()? {
        url::Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            name.contains('.')
                && ![".local", ".localhost", ".internal", ".lan", ".home.arpa"]
                    .iter()
                    .any(|suffix| name.ends_with(suffix))
        }
        // A bare address is as likely a router as a website.
        url::Host::Ipv4(_) | url::Host::Ipv6(_) => false,
    };
    if !public || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    // What follows "#" stays on this computer: sites put sign-in keys there.
    let mut shown = parsed.clone();
    shown.set_fragment(None);
    let mut url = url::Url::parse("https://translate.google.com/translate").ok()?;
    url.query_pairs_mut()
        .append_pair("sl", "auto")
        .append_pair("tl", translation_language())
        .append_pair("u", shown.as_str());
    Some(url.into())
}
/// The longest selection that is still something to search for.
const MAX_SEARCH_CHARS: usize = 300;
/// How much of it the menu shows.
const MAX_SEARCH_LABEL_CHARS: usize = 24;

fn search_text(selection: &str) -> Option<String> {
    let head: String = selection.chars().take(MAX_SEARCH_CHARS * 4).collect();
    let text: String = collapse(&head).chars().take(MAX_SEARCH_CHARS).collect();
    (!text.is_empty() && crate::navigation::search_query(&text).is_some()).then_some(text)
}

/// The start of what a search is for, to name it by.
pub fn search_label(query: &str) -> String {
    let mut label: String = query.chars().take(MAX_SEARCH_LABEL_CHARS).collect();
    if query.chars().nth(MAX_SEARCH_LABEL_CHARS).is_some() {
        label.truncate(label.trim_end().len());
        label.push('\u{2026}');
    }
    label
}

/// One row. Its number is its place in [`PageMenu::items`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMenuItem {
    pub command: PageMenuCommand,
    /// The earlier row this one is nested under.
    pub parent: Option<u32>,
    /// What an extension calls its entry, or the start of the text to search
    /// for; the rest are named in the person's language by chrome.
    pub label: Option<String>,
    /// For an entry that switches something on or off.
    pub checked: Option<bool>,
    /// False for the head of a nested list, which cannot be chosen itself.
    pub selectable: bool,
}

/// A menu waiting for the person's choice.
#[derive(Clone, Debug, PartialEq)]
pub struct PageMenu {
    /// Never zero and never used twice by one process.
    pub request: u32,
    /// Where the click landed, in the window's own logical pixels.
    pub x: f64,
    pub y: f64,
    pub items: Vec<PageMenuItem>,
}

/// The longest name an extension's entry keeps.
const MAX_LABEL_CHARS: usize = 80;

/// A name an extension gave its entry, made safe to show: no accelerator
/// marks or control and direction characters, bounded, and without the text
/// selected on the page, which an extension may have written into it.
pub fn extension_label(raw: &str, selection: Option<&str>) -> Option<String> {
    let mut plain = String::new();
    let mut characters = raw.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '&' {
            plain.push(character);
        } else if characters.next_if_eq(&'&').is_some() {
            plain.push('&');
        }
    }
    let mut plain = collapse(&plain);
    if let Some(selection) = selection.map(collapse).filter(|text| !text.is_empty()) {
        plain = without_selection(&plain, &selection);
    }
    let mut label: String = plain.chars().take(MAX_LABEL_CHARS).collect();
    if plain.chars().nth(MAX_LABEL_CHARS).is_some() {
        label.push('\u{2026}');
    }
    let label = label.trim();
    (!label.is_empty()).then(|| label.to_owned())
}

fn collapse(text: &str) -> String {
    let visible: String = text
        .chars()
        .filter(|character| {
            !matches!(character,
                '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
        .collect();
    visible
        .split(|character: char| character.is_whitespace() || character.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The runtime writes the whole selection, or its start and an ellipsis.
fn without_selection(label: &str, selection: &str) -> String {
    if label.contains(selection) {
        return label.replace(selection, "\u{2026}");
    }
    for ellipsis in ["\u{2026}", "..."] {
        let Some(end) = label.find(ellipsis) else {
            continue;
        };
        let head = &label[..end];
        let start = head
            .char_indices()
            .map(|(at, _)| at)
            .find(|at| selection.starts_with(&head[*at..]));
        if let Some(start) = start {
            let rest = &label[end + ellipsis.len()..];
            return format!("{}\u{2026}{rest}", &label[..start]);
        }
    }
    label.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_keeps_the_products_order() {
        use PageMenuCommand::*;
        let mut rows = [Inspect, Extension, Reload, SelectAll, SaveMedia, SaveImage];
        rows.sort();
        assert_eq!(
            rows,
            [SaveImage, SaveMedia, SelectAll, Reload, Extension, Inspect]
        );
        assert!(OpenLinkInNewTab < OpenImageInNewTab && PictureInPicture < Undo);
    }

    #[test]
    fn names_outside_the_product_are_not_commands() {
        for name in ["print", "savePageAs", "share", "custom", "other", ""] {
            assert_eq!(PageMenuCommand::from_webview2(name), None);
        }
    }

    #[test]
    fn the_browsers_own_rows_follow_what_was_clicked() {
        use PageMenuCommand::*;
        let rows = |subject: PageMenuSubject| {
            subject
                .actions()
                .iter()
                .map(PageMenuAction::command)
                .collect::<Vec<_>>()
        };
        let page = || PageMenuSubject {
            page: Some("https://a.example/".into()),
            ..Default::default()
        };
        assert_eq!(
            rows(page()),
            [
                BookmarkPage,
                CopyPageAddress,
                TranslatePage,
                SavePage,
                PrintPage
            ]
        );
        assert_eq!(
            rows(PageMenuSubject {
                private: true,
                ..page()
            }),
            [BookmarkPage, CopyPageAddress, SavePage, PrintPage]
        );
        let link = |url: &str| PageMenuSubject {
            link: Some(url.into()),
            ..page()
        };
        assert_eq!(
            rows(link("https://b.example/")),
            [OpenLinkBeside, OpenLinkPrivate, PreviewLink]
        );
        for refused in [
            "javascript:alert(1)",
            "file:///c:/secret",
            "about:blank",
            "mailto:a@b.example",
        ] {
            assert!(rows(link(refused)).is_empty(), "{refused}");
        }
        let selected = |text: &str| PageMenuSubject {
            selection: Some(text.into()),
            ..page()
        };
        assert_eq!(
            rows(selected("lakes")),
            [SearchSelection, TranslateSelection, PrintPage]
        );
        assert_eq!(
            rows(PageMenuSubject {
                private: true,
                ..selected("lakes")
            }),
            [SearchSelection, PrintPage]
        );
        let long = selected(&"a ".repeat(1_500)).actions();
        assert!(
            long.contains(&PageMenuAction::TranslateSelection(String::new())),
            "too long for an address: shown, with nowhere to go"
        );
        assert_eq!(rows(selected(" \n\u{200b}")), [PrintPage]);
        assert!(rows(PageMenuSubject {
            editable: true,
            ..selected("typed")
        })
        .is_empty());
        assert!(rows(PageMenuSubject {
            media: true,
            ..page()
        })
        .is_empty());
        assert!(rows(PageMenuSubject::default()).is_empty());
    }

    #[test]
    fn a_picture_offers_its_text_wherever_it_is_from_the_page() {
        use PageMenuCommand::*;
        let picture = |image: &str| PageMenuSubject {
            page: Some("https://a.example/".into()),
            image: Some(image.into()),
            media: true,
            ..PageMenuSubject::default()
        };
        let rows = |subject: PageMenuSubject| -> Vec<_> {
            subject
                .actions()
                .iter()
                .map(PageMenuAction::command)
                .collect()
        };
        for image in [
            "https://a.example/p.png",
            "data:image/png;base64,aGk=",
            "blob:x",
        ] {
            assert_eq!(rows(picture(image)), [CopyImageText], "{image}");
        }
        assert!(rows(picture("file:///c:/secret.png")).is_empty());
        let linked = PageMenuSubject {
            link: Some("https://b.example/".into()),
            ..picture("https://a.example/p.png")
        };
        assert_eq!(
            rows(linked),
            [OpenLinkBeside, OpenLinkPrivate, PreviewLink, CopyImageText]
        );
    }

    #[test]
    fn a_selection_is_bounded_and_never_printed() {
        let long = format!("mountain\u{202e}\n lakes {}", "x".repeat(5_000));
        let actions = PageMenuSubject {
            page: Some("https://a.example/".into()),
            selection: Some(long),
            ..Default::default()
        }
        .actions();
        let PageMenuAction::SearchSelection(query) = &actions[0] else {
            panic!("a search");
        };
        assert_eq!(query.chars().count(), MAX_SEARCH_CHARS);
        assert!(query.starts_with("mountain lakes xxx"));
        assert_eq!(
            search_label(query).chars().count(),
            MAX_SEARCH_LABEL_CHARS + 1
        );
        assert_eq!(search_label("lakes"), "lakes");
        assert_eq!(format!("{:?}", actions[0]), "SearchSelection");
    }

    #[test]
    fn a_selection_too_long_for_an_address_is_not_sent() {
        assert!(translate_text_address(&"a".repeat(2000)).is_some());
        assert!(translate_text_address(&"ы".repeat(900)).is_some());
        assert_eq!(translate_text_address(&"ы".repeat(1100)), None);
    }

    #[test]
    fn only_a_public_page_is_sent_to_the_translator() {
        assert_eq!(
            translate_page_address("https://ja.example.org/a?b=1&c=2").as_deref(),
            Some("https://translate.google.com/translate?sl=auto&tl=en&u=https%3A%2F%2Fja.example.org%2Fa%3Fb%3D1%26c%3D2")
        );
        let keyed = translate_page_address("https://example.org/in#access_token=abc").unwrap();
        assert!(!keyed.contains("access_token"), "{keyed}");
        for kept in [
            "http://localhost:8080/",
            "http://192.168.0.1/",
            "http://[::1]/",
            "http://router/",
            "http://nas.local/",
            "https://wiki.corp.internal/",
            "https://name:secret@example.org/",
        ] {
            assert_eq!(translate_page_address(kept), None, "{kept}");
        }
        assert_eq!(
            translate_text_address(" hallo & bye ").as_deref(),
            Some("https://translate.google.com/?sl=auto&tl=en&text=hallo+%26+bye&op=translate")
        );
    }

    #[test]
    fn an_extensions_label_is_bounded_and_plain() {
        assert_eq!(
            extension_label("&Block  R&&D\n\u{202e}ads", None).as_deref(),
            Some("Block R&D ads")
        );
        assert_eq!(extension_label(" \u{200b}\n", None), None);
        let long = extension_label(&"a".repeat(500), None).unwrap();
        assert_eq!(long.chars().count(), MAX_LABEL_CHARS + 1);
    }

    #[test]
    fn a_label_never_carries_the_selected_text() {
        assert_eq!(
            extension_label("Search 'my secret' here", Some("my  secret")).as_deref(),
            Some("Search '\u{2026}' here")
        );
        assert_eq!(
            extension_label("Look up my long sec...", Some("my long secret text")).as_deref(),
            Some("Look up \u{2026}")
        );
        assert_eq!(
            extension_label("Translate...", Some("my secret")).as_deref(),
            Some("Translate...")
        );
    }
}
