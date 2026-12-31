//! Pages follow the browser's appearance, not only the system's. WebView2 keeps
//! the preferred color scheme on the profile, so a page learns it through
//! `prefers-color-scheme` without being recolored and without a reload.

use std::sync::atomic::{AtomicU8, Ordering};

/// What pages are told the person prefers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageColorScheme {
    /// Follow the operating system.
    #[default]
    System,
    Light,
    Dark,
}

impl PageColorScheme {
    /// The stored appearance setting; anything unknown follows the system.
    pub fn from_appearance(mode: &str) -> Self {
        match mode {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }

    /// The same choice as a page's own `color-scheme`.
    #[cfg(target_os = "windows")]
    pub(crate) const fn css(self) -> &'static str {
        match self {
            Self::System => "light dark",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::System,
        }
    }
}

static CHOSEN: AtomicU8 = AtomicU8::new(0);

/// Records the choice for every profile opened from now on.
pub fn choose(scheme: PageColorScheme) {
    CHOSEN.store(scheme.code(), Ordering::Release);
}

pub(crate) fn chosen() -> PageColorScheme {
    PageColorScheme::from_code(CHOSEN.load(Ordering::Acquire))
}

/// Gives every open page the recorded choice. Runs on the host's thread.
pub fn apply_to_open_pages() {
    crate::host::best_effort_with(|host| host.apply_color_scheme());
}

#[cfg(target_os = "windows")]
mod windows_profile {
    use super::{chosen, PageColorScheme};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2_13, COREWEBVIEW2_PREFERRED_COLOR_SCHEME,
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
    };
    use windows_core::Interface;

    pub(super) fn native(scheme: PageColorScheme) -> COREWEBVIEW2_PREFERRED_COLOR_SCHEME {
        match scheme {
            PageColorScheme::System => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
            PageColorScheme::Light => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
            PageColorScheme::Dark => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        }
    }

    /// A page opens with the wrong scheme rather than not at all.
    pub(crate) fn apply(core: &ICoreWebView2) {
        // SAFETY: `core` is live, and both calls only use its own profile.
        let applied = core
            .cast::<ICoreWebView2_13>()
            .and_then(|core| unsafe { core.Profile()?.SetPreferredColorScheme(native(chosen())) });
        if let Err(error) = applied {
            eprintln!(
                "engine: page color scheme was not applied: 0x{:08x}",
                error.code().0
            );
        }
    }

    /// What every page's controller gets before its first navigation.
    pub(crate) fn prepare_controller(core: &ICoreWebView2) -> windows_core::Result<()> {
        apply(core);
        crate::reputation::configure(core)
    }
}

#[cfg(target_os = "windows")]
pub(crate) use windows_profile::{apply, prepare_controller};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_appearances_reach_webview2_as_they_are() {
        for (mode, scheme) in [
            ("light", PageColorScheme::Light),
            ("dark", PageColorScheme::Dark),
            ("system", PageColorScheme::System),
            ("", PageColorScheme::System),
            ("sepia", PageColorScheme::System),
        ] {
            assert_eq!(PageColorScheme::from_appearance(mode), scheme, "{mode}");
            assert_eq!(PageColorScheme::from_code(scheme.code()), scheme);
        }
        #[cfg(target_os = "windows")]
        {
            assert_eq!(PageColorScheme::Light.css(), "light");
            assert_eq!(PageColorScheme::Dark.css(), "dark");
            assert_eq!(PageColorScheme::System.css(), "light dark");
            use webview2_com::Microsoft::Web::WebView2::Win32::*;
            for (scheme, native) in [
                (
                    PageColorScheme::System,
                    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
                ),
                (
                    PageColorScheme::Light,
                    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
                ),
                (
                    PageColorScheme::Dark,
                    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
                ),
            ] {
                assert_eq!(windows_profile::native(scheme), native);
            }
        }
    }

    #[test]
    fn every_page_learns_the_scheme_before_its_first_navigation() {
        // The initialization hook runs inside controller construction, before
        // Wry or the host can navigate; no page may be built around it.
        for (source, controllers) in [
            (include_str!("host/construction.rs"), 2),
            (include_str!("host/webext_windows.rs"), 2),
        ] {
            assert_eq!(
                source
                    .matches("with_controller_initialization_hook(")
                    .count(),
                controllers
            );
            assert_eq!(
                source
                    .matches("crate::color_scheme::prepare_controller(core)")
                    .count(),
                controllers
            );
        }
        // An agent's page keeps its own reviewed hook and learns the scheme
        // once it is built, because it is built on about:blank.
        let agent = include_str!("platform/windows/agent_context.rs");
        let built = agent.find(".build_as_child(parent)").expect("one build");
        let scheme = agent
            .find("crate::color_scheme::apply(&view.webview())")
            .expect("the scheme is set");
        assert!(built < scheme);
        assert_eq!(agent.matches(".with_url(").count(), 1);
        assert!(agent.contains(".with_url(\"about:blank\")"));
        let wry = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vendor/wry/src/webview2/mod.rs"
        ));
        let hook = wry
            .find("pl_attrs.controller_initialization_hook.as_deref()")
            .expect("Wry runs the hook");
        let navigation = wry
            .find("webview.Navigate(&url)?")
            .expect("Wry's first navigation");
        assert!(hook < navigation);
    }
}
