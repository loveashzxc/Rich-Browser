//! Native material is an installed, per-window capability, never a UA guess.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    #[default]
    None,
    Vibrancy,
    LiquidGlass,
    Acrylic,
    Mica,
    MicaAlt,
}

/// The person's choice of material. The system still decides what it can
/// install: a choice it cannot honour falls back down the same ladder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preference {
    /// The system's best glass.
    #[default]
    Auto,
    LiquidGlass,
    Vibrancy,
    Acrylic,
    Mica,
    MicaAlt,
    None,
}

impl Preference {
    pub fn parse(value: &str) -> Self {
        match value {
            "liquid_glass" => Self::LiquidGlass,
            "vibrancy" => Self::Vibrancy,
            "acrylic" => Self::Acrylic,
            "mica" => Self::Mica,
            "mica_alt" => Self::MicaAlt,
            "none" => Self::None,
            _ => Self::Auto,
        }
    }
}

#[cfg(any(target_os = "windows", test))]
pub fn windows_material(
    preference: Preference,
    high_contrast: bool,
    launcher: bool,
    build: u32,
) -> Material {
    if high_contrast || preference == Preference::None {
        Material::None
    } else if !launcher && preference == Preference::Auto && build == 22000 {
        // Acrylic uses the slow legacy composition API on Windows 11 21H2.
        Material::Mica
    } else if launcher || matches!(preference, Preference::Auto | Preference::Acrylic) {
        Material::Acrylic
    } else if preference == Preference::MicaAlt {
        Material::MicaAlt
    } else {
        Material::Mica
    }
}

static CHOSEN: std::sync::Mutex<Option<Preference>> = std::sync::Mutex::new(None);

/// A change arrives as a projection, possibly ahead of the store's write.
pub fn choose(value: &str) {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Preference::parse(value));
}

#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub fn preference() -> Preference {
    if let Some(chosen) = *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) {
        return chosen;
    }
    crate::app_setting("ui.material")
        .map(|value| Preference::parse(&value))
        .unwrap_or_default()
}

/// The stored theme as native paints it. Each projected change replaces the
/// stored value it shadows, as `CHOSEN` does for the material.
struct Theme {
    id: Option<String>,
    custom: Option<String>,
    level: Option<u8>,
    contrast: Option<bool>,
    tint: Option<u8>,
}

static THEME: std::sync::Mutex<Theme> = std::sync::Mutex::new(Theme {
    id: None,
    custom: None,
    level: None,
    contrast: None,
    tint: None,
});

/// Takes a projected preference. True when it changes what native paints.
pub fn theme_changed(key: &str, value: &str) -> bool {
    let mut theme = THEME.lock().unwrap_or_else(|e| e.into_inner());
    match key {
        "ui.theme" => theme.id = Some(value.to_owned()),
        "ui.theme-custom" => theme.custom = Some(value.to_owned()),
        "ui.theme-contrast" => theme.level = value.parse().ok(),
        "ui.contrast" => theme.contrast = Some(value == "true"),
        "ui.window-tint" => theme.tint = Some(value.parse().unwrap_or(0)),
        _ => return false,
    }
    true
}

/// The theme's chrome rung, which is the window's ground when it is solid,
/// or nothing while the theme is the graphite default.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub fn themed_ground(light: bool) -> Option<[u8; 3]> {
    let theme = THEME.lock().unwrap_or_else(|e| e.into_inner());
    // A themed space paints its own ground while it is active.
    let space = crate::spaces::theme();
    let id = space
        .as_ref()
        .map(|(id, _)| id.clone())
        .or_else(|| theme.id.clone())
        .or_else(|| crate::app_setting("ui.theme"))
        .unwrap_or_else(|| zephium_core::theme::DEFAULT.into());
    let custom = match space {
        Some((_, custom)) => custom,
        None => theme
            .custom
            .clone()
            .or_else(|| crate::app_setting("ui.theme-custom")),
    };
    let level = theme
        .level
        .or_else(|| crate::app_setting("ui.theme-contrast").and_then(|value| value.parse().ok()))
        .unwrap_or(zephium_core::theme::DEFAULT_CONTRAST);
    let contrast = theme
        .contrast
        .unwrap_or_else(|| crate::app_setting("ui.contrast").as_deref() == Some("true"));
    (!zephium_core::theme::is_default(&id, custom.as_deref(), level, contrast))
        .then(|| zephium_core::theme::chrome(&id, custom.as_deref(), level, contrast, light))
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub fn ground(light: bool) -> [u8; 3] {
    themed_ground(light).unwrap_or(if light { [236, 234, 231] } else { [36, 36, 40] })
}

/// The ground laid over the material, as RGBA, or nothing at the untinted
/// default. Full tint stops short of opaque so the material still reads.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn tint(light: bool) -> Option<(u8, u8, u8, u8)> {
    let amount = {
        let theme = THEME.lock().unwrap_or_else(|e| e.into_inner());
        theme.tint.unwrap_or_else(|| {
            crate::app_setting("ui.window-tint")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0)
        })
    };
    (amount > 0).then(|| {
        let [r, g, b] = ground(light);
        (r, g, b, tint_alpha(amount))
    })
}

fn tint_alpha(amount: u8) -> u8 {
    (f64::from(amount.min(100)) * 0.85 * 2.55).round() as u8
}

#[cfg(any(target_os = "macos", test))]
fn select_material(
    reduce_transparency: bool,
    preference: Preference,
    glass: impl FnOnce() -> bool,
    vibrancy: impl FnOnce() -> bool,
) -> Material {
    if reduce_transparency || preference == Preference::None {
        Material::None
    } else if preference != Preference::Vibrancy && glass() {
        Material::LiquidGlass
    } else if vibrancy() {
        Material::Vibrancy
    } else {
        Material::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_projected_theme_shadows_the_store_and_tints_only_when_asked() {
        assert!(theme_changed("ui.theme", "zephium"));
        assert!(theme_changed("ui.contrast", "false"));
        assert!(theme_changed("ui.window-tint", "0"));
        assert!(theme_changed("ui.theme-contrast", "50"));
        assert!(!theme_changed("ui.accent", "sky"));
        assert_eq!(ground(false), [36, 36, 40]);
        assert_eq!(tint(false), None);
        assert!(theme_changed("ui.theme", "nord"));
        assert!(theme_changed("ui.window-tint", "100"));
        let [r, g, b] = ground(false);
        assert_eq!(tint(false), Some((r, g, b, 217)));
        assert_eq!(tint_alpha(40), 87);
        assert!(theme_changed("ui.theme", "zephium"));
        assert!(theme_changed("ui.window-tint", "0"));
    }

    #[test]
    fn material_preferences_parse_and_unknown_values_use_auto() {
        for (value, expected) in [
            ("auto", Preference::Auto),
            ("mica", Preference::Mica),
            ("mica_alt", Preference::MicaAlt),
            ("acrylic", Preference::Acrylic),
            ("none", Preference::None),
            ("vibrancy", Preference::Vibrancy),
            ("liquid_glass", Preference::LiquidGlass),
            ("MicaAlt", Preference::Auto),
            ("", Preference::Auto),
        ] {
            assert_eq!(Preference::parse(value), expected);
        }
        assert_eq!(
            serde_json::to_string(&Material::MicaAlt).unwrap(),
            "\"mica_alt\""
        );
    }

    #[test]
    fn windows_22000_auto_keeps_mica() {
        for build in [19045, 22000, 22621, 26100] {
            assert_eq!(
                windows_material(Preference::Auto, false, false, build),
                if build == 22000 {
                    Material::Mica
                } else {
                    Material::Acrylic
                }
            );
            assert_eq!(
                windows_material(Preference::Acrylic, false, false, build),
                Material::Acrylic
            );
            assert_eq!(
                windows_material(Preference::Auto, false, true, build),
                Material::Acrylic
            );
            assert_eq!(
                windows_material(Preference::Auto, true, false, build),
                Material::None
            );
            assert_eq!(
                windows_material(Preference::None, false, false, build),
                Material::None
            );
        }
    }

    #[test]
    fn windows_choices_select_the_requested_backdrop() {
        for (preference, expected) in [
            (Preference::Auto, Material::Acrylic),
            (Preference::Mica, Material::Mica),
            (Preference::MicaAlt, Material::MicaAlt),
            (Preference::Acrylic, Material::Acrylic),
            (Preference::None, Material::None),
            (Preference::Vibrancy, Material::Mica),
            (Preference::LiquidGlass, Material::Mica),
        ] {
            assert_eq!(windows_material(preference, false, false, 22621), expected);
            assert_eq!(
                windows_material(preference, true, false, 22621),
                Material::None
            );
            assert_eq!(
                windows_material(preference, true, true, 22621),
                Material::None
            );
            assert_eq!(
                windows_material(preference, false, true, 22621),
                if preference == Preference::None {
                    Material::None
                } else {
                    Material::Acrylic
                }
            );
        }
    }

    #[test]
    fn macos_uses_its_auto_ladder_for_windows_materials() {
        for preference in [Preference::Mica, Preference::MicaAlt] {
            assert_eq!(
                select_material(false, preference, || true, || false),
                Material::LiquidGlass
            );
            assert_eq!(
                select_material(false, preference, || false, || true),
                Material::Vibrancy
            );
        }
    }

    #[test]
    fn accessibility_avoids_effect_installation() {
        assert_eq!(
            select_material(
                true,
                Preference::Auto,
                || panic!("glass must not run"),
                || panic!("vibrancy must not run")
            ),
            Material::None
        );
    }
    #[test]
    fn material_fallback_reports_only_installed_effects() {
        assert_eq!(
            select_material(
                false,
                Preference::Auto,
                || true,
                || panic!("fallback must not run")
            ),
            Material::LiquidGlass
        );
        assert_eq!(
            select_material(false, Preference::Auto, || false, || true),
            Material::Vibrancy
        );
        assert_eq!(
            select_material(false, Preference::Auto, || false, || false),
            Material::None
        );
    }
    #[test]
    fn the_chosen_material_is_installed_or_falls_back() {
        assert_eq!(
            select_material(
                false,
                Preference::Vibrancy,
                || panic!("glass is not chosen"),
                || true
            ),
            Material::Vibrancy
        );
        assert_eq!(
            select_material(
                false,
                Preference::None,
                || panic!("no material is chosen"),
                || panic!("no material is chosen")
            ),
            Material::None
        );
        assert_eq!(
            select_material(false, Preference::LiquidGlass, || false, || true),
            Material::Vibrancy
        );
    }
}
