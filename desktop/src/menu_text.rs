//! Native menu text in the interface language. The frame's translations are
//! embedded; only the language shown is parsed, when it is chosen. A string
//! not yet translated, or English itself, is the text the menu was built with.

use std::collections::HashMap;
use std::sync::RwLock;

const DICTIONARIES: &[(&str, &str)] = &[
    ("de", include_str!("../../frame/messages/de.json")),
    ("es", include_str!("../../frame/messages/es.json")),
    ("fr", include_str!("../../frame/messages/fr.json")),
    ("it", include_str!("../../frame/messages/it.json")),
    ("ja", include_str!("../../frame/messages/ja.json")),
    ("ko", include_str!("../../frame/messages/ko.json")),
    ("pt-BR", include_str!("../../frame/messages/pt-BR.json")),
    ("ru", include_str!("../../frame/messages/ru.json")),
    ("tr", include_str!("../../frame/messages/tr.json")),
    ("uk", include_str!("../../frame/messages/uk.json")),
    ("zh-CN", include_str!("../../frame/messages/zh-CN.json")),
    ("zh-TW", include_str!("../../frame/messages/zh-TW.json")),
];

static SHOWN: RwLock<Option<(&'static str, HashMap<String, String>)>> = RwLock::new(None);

fn translated(tag: &str) -> Option<&'static str> {
    // Apple names Chinese by script; the dictionaries are named by region.
    let lower = tag.to_ascii_lowercase();
    if lower.starts_with("zh-hant") {
        return Some("zh-TW");
    }
    if lower.starts_with("zh-hans") {
        return Some("zh-CN");
    }
    let base = tag.split(['-', '_']).next().unwrap_or(tag);
    DICTIONARIES
        .iter()
        .map(|(locale, _)| *locale)
        .find(|locale| locale.eq_ignore_ascii_case(tag))
        .or_else(|| {
            DICTIONARIES
                .iter()
                .map(|(locale, _)| *locale)
                .find(|locale| locale.eq_ignore_ascii_case(base))
        })
}

#[cfg(target_os = "windows")]
pub(crate) fn name_video_window() {
    zephium_engine::set_video_window_look(video_window_words());
}

/// What the video window says, in the language shown.
#[cfg(target_os = "windows")]
fn video_window_words() -> serde_json::Value {
    let lang = SHOWN
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .map_or("en", |(locale, _)| *locale);
    let mut words = serde_json::json!({ "lang": lang });
    for (name, key, english) in [
        ("window", "video_window", "Video in a window"),
        ("more", "video_window_more", "More"),
        ("close", "video_window_close", "Close and pause"),
        ("back", "video_window_rewind", "Back 10 seconds"),
        ("on", "video_window_forward", "Forward 10 seconds"),
        ("play", "media_play", "Play"),
        ("pause", "media_pause", "Pause"),
        ("mute", "video_window_mute", "Mute"),
        ("unmute", "video_window_unmute", "Unmute"),
        ("return", "video_window_return", "Return to the tab"),
        ("position", "media_position", "Playback position"),
        ("never", "video_window_never", "Don’t show on this site"),
        ("settings", "video_window_settings", "Window settings"),
    ] {
        words[name] = text(key, english).into();
    }
    words
}

/// Follows `ui.language`, resolving "system" the way the frame does: the
/// first of the system's languages Zephium is translated into. Returns
/// whether the language shown changed, so the menus can be rebuilt.
pub(crate) fn set_language(preference: Option<&str>) -> bool {
    let wanted = match preference {
        Some(tag) if tag != "system" => translated(tag),
        _ => zephium_voice::preferred_languages()
            .iter()
            .find_map(|tag| {
                translated(tag)
                    .map(Some)
                    .or(tag.starts_with("en").then_some(None))
            })
            .flatten(),
    };
    let mut shown = SHOWN
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if shown.as_ref().map(|(locale, _)| *locale) == wanted {
        return false;
    }
    *shown = wanted.and_then(|locale| {
        let (_, text) = DICTIONARIES.iter().find(|(known, _)| *known == locale)?;
        Some((locale, serde_json::from_str(text).ok()?))
    });
    #[cfg(target_os = "windows")]
    {
        drop(shown);
        zephium_engine::set_split_drop_hint(&text("tab_split_drop", "Drop to open side by side"));
        zephium_engine::set_download_folder_names(
            [
                ("downloads_folder_pictures", "Pictures"),
                ("downloads_folder_videos", "Videos"),
                ("downloads_folder_music", "Music"),
                ("downloads_folder_documents", "Documents"),
                ("downloads_folder_archives", "Archives"),
                ("downloads_folder_programs", "Programs"),
            ]
            .map(|(key, english)| text(key, english)),
        );
        zephium_engine::set_resume_label(text("resume_continue", "Continue where you left off"));
        name_video_window();
    }
    true
}

#[cfg(target_os = "windows")]
pub(crate) fn shutdown_reason() -> String {
    text("shutdown_saving_session", "Saving your browsing session")
}

/// The menu text for `key`, or `english` while the interface is English or
/// the key has no translation.
fn text(key: &str, english: &str) -> String {
    SHOWN
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|(_, strings)| strings.get(key))
        .filter(|text| !text.is_empty())
        .cloned()
        .unwrap_or_else(|| english.to_owned())
}

/// A longer native text under its own key, or `english` while the interface
/// is English or the key has no translation.
pub(crate) fn message(key: &str, english: &str) -> String {
    text(key, english)
}

/// The text for `count` things: `key_one`, `key_few` or `key_many`, whose
/// `{count}` it fills in. Only Russian and Ukrainian tell the few apart.
pub(crate) fn counted(key: &str, count: u32, english: [&str; 2]) -> String {
    let locale = SHOWN
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .map(|(locale, _)| *locale);
    let form = plural(locale, count);
    let english = english[usize::from(form != "one")];
    text(&format!("{key}_{form}"), english).replace("{count}", &count.to_string())
}

fn plural(locale: Option<&str>, count: u32) -> &'static str {
    let slavic = matches!(locale, Some("ru" | "uk"));
    match (slavic, count % 10, count % 100) {
        (false, ..) if count == 1 => "one",
        (false, ..) => "many",
        (true, _, 11..=14) => "many",
        (true, 1, _) => "one",
        (true, 2..=4, _) => "few",
        _ => "many",
    }
}

/// Every name `key` has had in any language, English first, for finding
/// what was named while the interface showed another one. Reads every
/// dictionary, so not for the main thread.
pub(crate) fn in_every_language(keys: &[(&str, &str)]) -> Vec<Vec<String>> {
    let mut names: Vec<Vec<String>> = keys
        .iter()
        .map(|(_, english)| vec![(*english).to_owned()])
        .collect();
    for (_, text) in DICTIONARIES {
        let Ok(mut strings) = serde_json::from_str::<HashMap<String, String>>(text) else {
            continue;
        };
        for ((key, _), names) in keys.iter().zip(&mut names) {
            if let Some(name) = strings.remove(*key) {
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// A menu label in the interface language, looked up by its English text:
/// "Split View…" is `native_split_view_more` in `frame/messages`.
pub(crate) fn label(english: &str) -> String {
    text(&key(english), english)
}

pub(crate) fn key(english: &str) -> String {
    let mut key = String::from("native");
    for word in english
        .replace('…', " more")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        key.push('_');
        key.push_str(&word.to_ascii_lowercase());
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_takes_the_form_its_language_asks_for() {
        let forms = |locale| [0, 1, 2, 5, 11, 12, 21, 22, 111].map(|count| plural(locale, count));
        assert_eq!(
            forms(Some("ru")),
            ["many", "one", "few", "many", "many", "many", "one", "few", "many"]
        );
        let two = [
            "many", "one", "many", "many", "many", "many", "many", "many", "many",
        ];
        assert_eq!(forms(Some("de")), two);
        assert_eq!(forms(None), two);
        assert_eq!(
            counted("no_such_key", 1, ["{count} tab", "{count} tabs"]),
            "1 tab"
        );
    }

    #[test]
    fn every_shipped_language_is_embedded_and_parses() {
        for (locale, text) in DICTIONARIES {
            let strings: HashMap<String, String> = serde_json::from_str(text).unwrap();
            assert!(strings.len() > 1000, "{locale}");
        }
        assert_eq!(translated("de-AT"), Some("de"));
        assert_eq!(translated("pt-BR"), Some("pt-BR"));
        assert_eq!(translated("zh-Hant-TW"), Some("zh-TW"));
        assert_eq!(translated("zh-Hans-CN"), Some("zh-CN"));
        assert_eq!(translated("nl"), None);
        assert_eq!(key("Split View…"), "native_split_view_more");
        assert_eq!(key("Appearance: System"), "native_appearance_system");
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn the_video_window_has_every_word_in_every_language_and_in_english() {
        let page = include_str!(
            "../../crates/zephium-engine/src/platform/windows/video_window/layer.html"
        );
        let english: HashMap<String, String> =
            serde_json::from_str(include_str!("../../frame/messages/en.json")).unwrap();
        let words = video_window_words();
        for name in words.as_object().unwrap().keys() {
            assert!(
                page.contains(&format!("next.{name}")) || page.contains(&format!("words.{name}")),
                "{name}"
            );
        }
        for key in english.keys().filter(|key| key.starts_with("video_window")) {
            for (locale, text) in DICTIONARIES {
                let strings: HashMap<String, String> = serde_json::from_str(text).unwrap();
                assert!(
                    strings.get(key).is_some_and(|text| !text.is_empty()),
                    "{locale} {key}"
                );
            }
        }
    }

    #[test]
    fn a_chosen_language_translates_and_english_falls_back() {
        assert!(set_language(Some("fr")));
        assert!(!set_language(Some("fr")));
        assert_eq!(text("new_tab", "New Tab"), "Nouvel onglet");
        assert_eq!(text("native_not_a_key", "Fallback"), "Fallback");
        assert!(set_language(Some("en")));
        assert_eq!(text("new_tab", "New Tab"), "New Tab");
    }

    #[test]
    fn the_unsaved_changes_dialog_is_translated_into_every_language() {
        for (locale, text) in DICTIONARIES {
            let strings: HashMap<String, String> = serde_json::from_str(text).unwrap();
            for key in [
                "native_unsaved_changes",
                "native_unsaved_changes_message",
                "native_quit_anyway",
                "native_cancel",
                "native_recently_closed",
            ] {
                assert!(
                    strings.get(key).is_some_and(|text| !text.is_empty()),
                    "{locale} lacks {key}"
                );
            }
        }
    }

    #[test]
    fn every_native_label_has_an_english_message_to_translate() {
        let english: HashMap<String, String> =
            serde_json::from_str(include_str!("../../frame/messages/en.json")).unwrap();
        let sources = [
            include_str!("lib.rs"),
            include_str!("spaces.rs"),
            include_str!("help.rs"),
            include_str!("recently_closed.rs"),
            include_str!("resource_close.rs"),
            include_str!("background.rs"),
        ];
        let labels = sources.iter().flat_map(|source| {
            source
                .split("menu_text::label(\"")
                .skip(1)
                // The tab and bookmark menus: `item(0, "Refresh", …)`.
                .chain(source.split("item(").skip(1).filter_map(|rest| {
                    let (index, rest) = rest.split_once(", \"")?;
                    index.parse::<usize>().is_ok().then_some(rest)
                }))
                .filter_map(|rest| rest.split_once('"').map(|(label, _)| label))
                .filter(|label| label.chars().next().is_some_and(char::is_uppercase))
        });
        for label in labels.chain(
            zephium_core::commands::REGISTRY
                .iter()
                .map(|command| command.title),
        ) {
            assert_eq!(
                english.get(&key(label)).map(String::as_str),
                Some(label),
                "{label}"
            );
        }
    }
}
