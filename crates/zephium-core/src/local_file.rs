//! Explicit desktop input only. These paths are never valid web navigation targets.
pub const FORMATS: &[(&str, &str)] = &[
    ("htm", "text/html"),
    ("html", "text/html"),
    ("pdf", "application/pdf"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("ico", "image/x-icon"),
    ("avif", "image/avif"),
    ("svg", "image/svg+xml"),
];
pub fn media_type(name: &str) -> Option<&'static str> {
    let (_, suffix) = name.rsplit_once('.')?;
    FORMATS
        .iter()
        .find(|(ext, _)| suffix.eq_ignore_ascii_case(ext))
        .map(|(_, mime)| *mime)
}
fn unsafe_character(c: char) -> bool {
    c.is_control()
        || matches!(
            c, '"' | '<' | '>' | '?' | '*' | '|' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}
pub fn candidate(input: &str) -> Option<&'static str> {
    let raw = input.as_bytes();
    if input.len() > 32760
        || raw.len() < 4
        || !raw[0].is_ascii_alphabetic()
        || raw[1] != b':'
        || !matches!(raw[2], b'/' | b'\\')
        || input.chars().any(unsafe_character)
    {
        return None;
    }
    for part in input[3..].split(['\\', '/']) {
        if part.is_empty() || part.ends_with(['.', ' ']) || part.contains(':') {
            return None;
        }
        let stem = part.split('.').next()?.trim_end().to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
        }) {
            return None;
        }
    }
    media_type(input)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_drive_absolute_document_can_reach_the_native_handle_check() {
        for value in [
            r"\\server\a.pdf",
            r"\\?\D:\a.pdf",
            r"\\.\NUL",
            r"D:thing.html",
            "//host/a.pdf",
            "file://host/a.pdf",
            "https://host/file.png",
            "rich-file://id/a.html",
            r"D:\..\data.pdf",
            r"D:\a.txt:hidden.html",
            r"D:\NUL.jpg",
            r"D:\COM1\test.htm",
            r"C:\a.exe",
            r"C:\a.png.",
            r"Z:\PRN .pdf",
            r"C:\aa\",
            "X:/a\0.png",
            "D:/a\u{202e}gnp.jpg",
            "C:/a.html?name.png",
            "C:/a.hta",
            "C:/a.mp4",
        ] {
            assert!(candidate(value).is_none(), "{value}");
        }
        for (ext, mime) in FORMATS {
            let path = format!("D:/Проверка/Свой файл.{ext}");
            assert_eq!(candidate(&path), Some(*mime));
            assert!(crate::navigation::classify(&path).is_none());
            assert!(!crate::search::remote_query_allowed(&path));
            assert!(!crate::search::remote_query_allowed(
                &path.replace('/', r"\")
            ));
        }
        assert!(!crate::navigation::is_allowed_str("rich-file://id/a.html"));
    }
}
