//! Explicit desktop input only. These paths are never valid web navigation targets.
use std::collections::BTreeSet;
use url::Url;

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
/// One folder or file name that Windows keeps as written: no stream, device or trimmed ending.
fn ordinary_name(part: &str) -> bool {
    if part.is_empty() || part.ends_with(['.', ' ']) || part.contains(':') {
        return false;
    }
    let stem = part
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !(matches!(
        stem.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p)
            .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
    }))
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
    if !input[3..].split(['\\', '/']).all(ordinary_name) {
        return None;
    }
    media_type(input)
}

/// What a page may use a file beside it for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Style,
    Script,
    Image,
    Font,
}
/// The only files beside a page it may be given. None of them can hold another page,
/// and data files stay out: a page could read those, not only show them.
pub const NEIGHBOURS: &[(&str, Use, &str)] = &[
    ("css", Use::Style, "text/css"),
    ("js", Use::Script, "text/javascript"),
    ("mjs", Use::Script, "text/javascript"),
    ("png", Use::Image, "image/png"),
    ("jpg", Use::Image, "image/jpeg"),
    ("jpeg", Use::Image, "image/jpeg"),
    ("gif", Use::Image, "image/gif"),
    ("webp", Use::Image, "image/webp"),
    ("bmp", Use::Image, "image/bmp"),
    ("ico", Use::Image, "image/x-icon"),
    ("avif", Use::Image, "image/avif"),
    ("svg", Use::Image, "image/svg+xml"),
    ("woff", Use::Font, "font/woff"),
    ("woff2", Use::Font, "font/woff2"),
    ("ttf", Use::Font, "font/ttf"),
    ("otf", Use::Font, "font/otf"),
];
/// Folders a file may lie in below the page's own.
const MAX_DEPTH: usize = 16;
/// Longer names are neither opened nor remembered.
pub const MAX_NAME: usize = 512;

/// Why a page went without something it asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Missing,
    Kind,
    Outside,
    Link,
    Cloud,
    Large,
    Limit,
    Internet,
    Unlisted,
    /// A page inside the page, or a move to a file beside it.
    Page,
}

/// One file below the page's folder, named as Windows names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Neighbour {
    pub path: String,
    pub usage: Use,
    pub mime: &'static str,
}

/// Reads an address the page asked for. `base` is the address of the page's own
/// folder. The error carries the name to show and the reason.
pub fn neighbour(base: &str, address: &str) -> Result<Neighbour, (String, Refusal)> {
    let plain = address.split(['?', '#']).next().unwrap_or("");
    let site = base.find("://").and_then(|at| {
        let end = base[at + 3..].find('/')?;
        base.get(..at + 4 + end)
    });
    let Some(rest) = plain.strip_prefix(base) else {
        return Err(match site.and_then(|site| plain.strip_prefix(site)) {
            Some(path) => (shown(path), Refusal::Outside),
            None => (shown(plain), Refusal::Internet),
        });
    };
    let parts: Option<Vec<String>> = rest
        .split('/')
        .map(|part| decode(part).filter(|name| name_on_disk(name)))
        .collect();
    let Some(parts) = parts.filter(|parts| parts.len() <= MAX_DEPTH + 1) else {
        return Err((shown(rest), Refusal::Outside));
    };
    let path = parts.join("\\");
    if path.len() > MAX_NAME {
        return Err((shown(rest), Refusal::Outside));
    }
    let Some((_, usage, mime)) = path.rsplit_once('.').and_then(|(_, suffix)| {
        NEIGHBOURS
            .iter()
            .find(|(known, ..)| suffix.eq_ignore_ascii_case(known))
    }) else {
        return Err((path, Refusal::Kind));
    };
    Ok(Neighbour {
        path,
        usage: *usage,
        mime,
    })
}
fn name_on_disk(name: &str) -> bool {
    ordinary_name(name)
        && !name
            .chars()
            .any(|c| matches!(c, '/' | '\\' | '%') || unsafe_character(c))
}
/// Decodes an address part exactly once. A half-written escape refuses the whole part.
fn decode(part: &str) -> Option<String> {
    let mut out = Vec::with_capacity(part.len());
    let mut bytes = part.bytes();
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            (digit()? * 16 + digit()?) as u8
        } else {
            byte
        });
    }
    String::from_utf8(out).ok()
}
/// A refused name as text for the person: one line, no direction marks, bounded.
fn shown(raw: &str) -> String {
    decode(raw)
        .unwrap_or_else(|| raw.to_owned())
        .chars()
        .filter(|c| !unsafe_character(*c))
        .take(MAX_NAME / 4)
        .collect()
}

/// How much one permission may open, by where the page lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The page has a folder of its own.
    Folder,
    /// Downloads, the desktop: other people's files lie beside the page.
    Listed,
    /// A whole drive or the person's own folder: nothing is offered.
    Never,
}
/// `home` and `shared` are the person's folder and the ones programs save into.
pub fn scope(folder: &str, home: &str, shared: &[String]) -> Scope {
    let parts = |path: &str| -> Vec<String> {
        path.to_lowercase()
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let own = parts(folder);
    let (home, shared) = (
        parts(home),
        shared.iter().map(|p| parts(p)).collect::<Vec<_>>(),
    );
    if own.len() < 2
        || home.starts_with(&own)
        || shared
            .iter()
            .any(|place| place.len() > own.len() && place.starts_with(&own))
    {
        Scope::Never
    } else if shared.contains(&own) {
        Scope::Listed
    } else {
        Scope::Folder
    }
}
/// A name as the permission compares it: Windows does not tell letter case apart.
pub fn name_key(path: &str) -> String {
    path.to_lowercase()
}
/// Whether a permission covers `path`, given the names the person was shown.
pub fn covers(scope: Scope, listed: &BTreeSet<String>, path: &str) -> bool {
    let path = name_key(path);
    match scope {
        Scope::Folder => true,
        Scope::Never => false,
        Scope::Listed => match path.split_once('\\') {
            None => listed.contains(&path),
            Some((first, _)) => listed
                .iter()
                .any(|name| name.split_once('\\').is_some_and(|(top, _)| top == first)),
        },
    }
}

/// The site a page's link leads to, when it may leave the viewer at all. The
/// page's own address is not a site, however it is spelled.
pub fn link_site(own: &str, address: &str) -> Option<String> {
    let host = |text: &str| -> Option<String> {
        let url = Url::parse(text).ok()?;
        matches!(url.scheme(), "http" | "https")
            .then(|| url.host_str().map(|h| h.trim_end_matches('.').to_owned()))?
    };
    let (own, host) = (host(own)?, host(address)?);
    (crate::navigation::is_allowed_str(address)
        && host != own
        && !host.ends_with(&format!(".{own}")))
    .then_some(host)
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

    const BASE: &str = "https://0123456789abcdef.invalid/p/";
    fn asks(tail: &str) -> Result<Neighbour, (String, Refusal)> {
        neighbour(BASE, &format!("{BASE}{tail}"))
    }
    #[test]
    fn a_page_is_given_only_known_kinds_from_its_own_folder() {
        let found = asks("%D0%A1%D1%82%D1%80%20_files/Look.CSS?v=3#x").unwrap();
        assert_eq!(found.path, r"Стр _files\Look.CSS");
        assert_eq!((found.usage, found.mime), (Use::Style, "text/css"));
        for (extension, usage, mime) in NEIGHBOURS {
            let found = asks(&format!("a/b.{extension}")).unwrap();
            assert_eq!((found.usage, found.mime), (*usage, *mime));
        }
        for name in [
            "next.html",
            "data.json",
            "notes.txt",
            "list.csv",
            "a.pdf",
            "a.mp4",
            "a.mp3",
            "a.wasm",
            "a.js.map",
            "README",
            "a.js.download",
            "a.css.exe",
        ] {
            assert_eq!(asks(name), Err((name.into(), Refusal::Kind)), "{name}");
        }
    }
    #[test]
    fn no_spelling_of_an_address_leaves_the_folder() {
        for tail in [
            "",
            "/a.png",
            "a//b.png",
            "./a.png",
            "../a.png",
            "a/../../b.png",
            "%2e%2e/a.png",
            "%2E%2e%2fa.png",
            "a%2fb.png",
            "a%5cb.png",
            "a\\b.png",
            "C:/a.png",
            "C%3A/a.png",
            "a.png::$DATA",
            "a.txt%3Ab.png",
            "CON",
            "con.png",
            "NUL%20.png",
            "com1.css",
            "LPT%C2%B9.js",
            "a.png.",
            "a.png%20",
            "dir./a.png",
            "a%00.png",
            "a%0A.png",
            "a%E2%80%AEgnp.png",
            "a%252e.png",
            "a%2.png",
            "a%.png",
            "a%zz.png",
            "%ff.png",
            "a%3F.png",
            "a*.png",
        ] {
            let (_, reason) = asks(tail).expect_err(tail);
            assert_eq!(reason, Refusal::Outside, "{tail}");
        }
        assert!(asks(&format!("{}a.png", "d/".repeat(MAX_DEPTH))).is_ok());
        assert!(asks(&format!("{}a.png", "d/".repeat(MAX_DEPTH + 1))).is_err());
        assert!(asks(&format!("{}.png", "a".repeat(MAX_NAME))).is_err());
    }
    #[test]
    fn a_refusal_names_what_was_asked_without_marks_that_could_mislead() {
        let refused = |address: &str| neighbour(BASE, address).unwrap_err();
        assert_eq!(
            refused("https://0123456789abcdef.invalid/up/look.css"),
            ("up/look.css".into(), Refusal::Outside)
        );
        assert_eq!(
            refused("https://cdn.example/a.js?key=1"),
            ("https://cdn.example/a.js".into(), Refusal::Internet)
        );
        for other in [
            "https://0123456789abcdef.invalid.example/p/a.js",
            "http://0123456789abcdef.invalid/p/a.js",
            "https://0123456789abcdef.invalid:444/p/a.js",
        ] {
            assert_eq!(refused(other).1, Refusal::Internet, "{other}");
        }
        let (name, _) = refused(&format!("{BASE}a%E2%80%AE%0Ab{}", "c".repeat(9000)));
        assert!(name.starts_with("abc") && name.len() <= MAX_NAME);
    }
    #[test]
    fn a_shared_folder_opens_only_what_was_shown() {
        let home = r"C:\Users\me";
        let shared = [
            r"C:\Users\me\Downloads".to_owned(),
            r"D:\Work\Desktop".into(),
        ];
        let at = |folder: &str| scope(folder, home, &shared);
        for folder in [
            r"C:\",
            "D:",
            r"C:\Users",
            r"c:\users\ME",
            r"C:\Users\me\",
            r"D:\Work",
        ] {
            assert_eq!(at(folder), Scope::Never, "{folder}");
        }
        assert_eq!(at(r"c:\users\me\DOWNLOADS"), Scope::Listed);
        assert_eq!(at(r"D:\Work\Desktop\"), Scope::Listed);
        for folder in [r"C:\Users\me\Downloads\site", r"C:\Users\me2", r"D:\Site"] {
            assert_eq!(at(folder), Scope::Folder, "{folder}");
        }
        let listed = ["look.css", r"страница_files\a.js"]
            .map(name_key)
            .into_iter()
            .collect();
        for path in [
            "LOOK.css",
            r"Страница_files\a.js",
            r"страница_FILES\deep\new.png",
        ] {
            assert!(covers(Scope::Listed, &listed, path), "{path}");
            assert!(!covers(Scope::Never, &listed, path), "{path}");
        }
        for path in [
            "passport.png",
            r"Other_files\a.js",
            "страница_files",
            r"look.css\a.js",
        ] {
            assert!(!covers(Scope::Listed, &listed, path), "{path}");
            assert!(covers(Scope::Folder, &listed, path), "{path}");
        }
    }
    #[test]
    fn a_link_never_carries_the_pages_own_address_out() {
        let site = |address: &str| link_site(BASE, address);
        assert_eq!(
            site("https://example.org/a?b").as_deref(),
            Some("example.org")
        );
        for address in [
            "https://0123456789abcdef.invalid/p/next.html",
            "http://0123456789abcdef.invalid/",
            "https://0123456789ABCDEF.invalid:8443/p/",
            "https://0123456789abcdef.invalid./p/",
            "https://a.0123456789abcdef.invalid/",
            "https://u:p@example.org/",
            "mailto:a@b",
            "file:///D:/a",
            "javascript:alert(1)",
            "about:blank",
            "ms-settings:x",
        ] {
            assert_eq!(site(address), None, "{address}");
        }
    }
}
