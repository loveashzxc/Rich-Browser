//! The menu a right click on a page opens, as chrome may know it.
//!
//! The engine keeps the native request and its command numbers. What leaves
//! it is this list: which commands apply, in the product's order, and never
//! an address or anything the page wrote.

/// One command of the page menu. The order of the variants is the order the
/// menu shows them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PageMenuCommand {
    OpenLinkInNewTab,
    SaveLink,
    CopyLinkAddress,
    OpenImageInNewTab,
    SaveImage,
    CopyImage,
    CopyImageAddress,
    SaveMedia,
    Loop,
    ShowControls,
    PictureInPicture,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteWithoutFormatting,
    SelectAll,
    Back,
    Forward,
    Reload,
    /// An entry an installed extension added, or a group of them.
    Extension,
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

/// One row. Its number is its place in [`PageMenu::items`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMenuItem {
    pub command: PageMenuCommand,
    /// The earlier row this one is nested under.
    pub parent: Option<u32>,
    /// Only an extension's entry is named by someone else; the rest are named
    /// in the person's language by chrome.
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
