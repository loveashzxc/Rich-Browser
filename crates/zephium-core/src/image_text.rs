//! What reading the text of a page's picture came to.

/// The most of it that is kept and shown.
pub const MAX_IMAGE_TEXT_CHARS: usize = 20_000;

#[derive(Clone, PartialEq, Eq)]
pub enum ImageText {
    Read(String),
    Empty,
    /// The system has no language to read with; the one to add.
    NoLanguage(String),
    /// The picture could not be had or decoded.
    Unreadable,
}

/// The text of a picture must not reach a log.
impl std::fmt::Debug for ImageText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Read(_) => "Read",
            Self::Empty => "Empty",
            Self::NoLanguage(_) => "NoLanguage",
            Self::Unreadable => "Unreadable",
        })
    }
}
