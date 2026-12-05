//! Device-only display preferences. Never store workspace content here.
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
impl Theme {
    pub fn dark(self, system: Option<eframe::egui::Theme>) -> bool {
        match self {
            Self::System => {
                system.unwrap_or(eframe::egui::Theme::Dark) == eframe::egui::Theme::Dark
            }
            Self::Light => false,
            Self::Dark => true,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Hell",
            Self::Dark => "Dunkel",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Density {
    #[default]
    Comfortable,
    Compact,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Preferences {
    pub theme: Theme,
    pub density: Density,
    pub reduce_motion: bool,
}
impl Preferences {
    pub fn load(directory: &Path) -> Self {
        if let Ok(bytes) = std::fs::read(directory.join("preferences.json")) {
            if let Ok(preferences) = serde_json::from_slice(&bytes) {
                return preferences;
            }
        }
        // Migrate the existing explicit light/dark choice without modifying it.
        let theme = match std::fs::read_to_string(directory.join("appearance"))
            .unwrap_or_default()
            .trim()
        {
            "dark" => Theme::Dark,
            "light" => Theme::Light,
            _ => Theme::System,
        };
        Self {
            theme,
            ..Self::default()
        }
    }
    pub fn save(&self, directory: &Path) -> io::Result<()> {
        std::fs::create_dir_all(directory)?;
        let pending = directory.join(format!("preferences-{}.tmp", std::process::id()));
        let result = (|| {
            std::fs::write(&pending, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(&pending, directory.join("preferences.json"))
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(pending);
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_round_trip_migrate_and_recover() {
        let dir = std::env::temp_dir().join(format!("itop-preferences-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("appearance"), "light\n").unwrap();
        assert_eq!(Preferences::load(&dir).theme, Theme::Light);
        let preferences = Preferences {
            theme: Theme::System,
            density: Density::Compact,
            reduce_motion: true,
        };
        preferences.save(&dir).unwrap();
        assert_eq!(Preferences::load(&dir), preferences);
        let mut second = preferences.clone();
        second.theme = Theme::Dark;
        second.save(&dir).unwrap();
        assert_eq!(Preferences::load(&dir), second);
        std::fs::write(dir.join("preferences.json"), "broken write").unwrap();
        assert_eq!(Preferences::load(&dir).theme, Theme::Light);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn system_theme_and_missing_fields_have_stable_defaults() {
        assert!(Theme::System.dark(Some(eframe::egui::Theme::Dark)));
        assert!(!Theme::System.dark(Some(eframe::egui::Theme::Light)));
        assert!(Theme::System.dark(None));
        let preferences: Preferences = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert!(!preferences.theme.dark(None));
        assert_eq!(preferences.density, Density::Comfortable);
        assert!(!preferences.reduce_motion);
    }
}
