use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::Path;

const FILE: &str = "gui.json";

/// GUI choices that live next to the profile. No secret goes here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GuiSettings {
    pub touch_id: bool,
    pub theme: ThemePreference,
    pub show_text: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_width: Option<f32>,
    /// The place of the main window, in points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPlace>,
    /// A chat ID that an older im-gui wrote here as plain text. It is
    /// read only to remove it: the encrypted profile keeps it now.
    #[serde(rename = "last_chat", skip_serializing)]
    pub(crate) old_last_chat: Option<String>,
}

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlace {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The minimum window size, in points.
pub const MIN_WIDTH: f32 = 360.0;
pub const MIN_HEIGHT: f32 = 480.0;

/// The saved place when its center is on a screen and it has the
/// minimum size; else none, and the window opens centered.
pub fn place_on_screen(
    place: WindowPlace,
    screens: &[WindowPlace],
) -> Option<WindowPlace> {
    if place.width < MIN_WIDTH || place.height < MIN_HEIGHT {
        return None;
    }
    let (cx, cy) =
        (place.x + place.width / 2.0, place.y + place.height / 2.0);
    let on = screens.iter().any(|s| {
        cx >= s.x && cx < s.x + s.width && cy >= s.y && cy < s.y + s.height
    });
    on.then_some(place)
}

impl GuiSettings {
    /// A missing or bad file gives the default.
    /// A file with a plain chat ID from an older im-gui is written
    /// again at once, with no ID.
    pub fn load(profile: &Path) -> GuiSettings {
        let mut settings: GuiSettings = std::fs::read(profile.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if settings.old_last_chat.take().is_some()
            && settings.save(profile).is_err()
        {
            tracing::warn!("gui.json not cleaned");
        }
        settings
    }

    /// Loads the file, changes it, and saves it. Each writer uses this,
    /// so that no writer puts back an old value of another field.
    pub fn update(
        profile: &Path,
        change: impl FnOnce(&mut GuiSettings),
    ) -> io::Result<()> {
        let mut settings = GuiSettings::load(profile);
        change(&mut settings);
        settings.save(profile)
    }

    /// Writes a temp file with mode 0600, then renames it.
    pub fn save(&self, profile: &Path) -> io::Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        let temp = profile.join(format!("{FILE}.tmp"));
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, profile.join(FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn missing_settings_are_the_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(GuiSettings::load(dir.path()), GuiSettings::default());
        std::fs::write(dir.path().join(FILE), b"{bad").unwrap();
        assert_eq!(GuiSettings::load(dir.path()), GuiSettings::default());
    }

    #[test]
    fn settings_round_trip_with_mode_0600() {
        let dir = tempfile::tempdir().unwrap();
        let settings = GuiSettings {
            touch_id: true,
            show_text: true,
            ..GuiSettings::default()
        };
        settings.save(dir.path()).unwrap();
        assert_eq!(GuiSettings::load(dir.path()), settings);
        let mode = std::fs::metadata(dir.path().join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!dir.path().join("gui.json.tmp").exists());
    }

    #[test]
    fn an_old_settings_file_loads() {
        let dir = tempfile::tempdir().unwrap();
        let old = br#"{"touch_id":true,"show_text":false}"#;
        std::fs::write(dir.path().join(FILE), old).unwrap();
        let settings = GuiSettings::load(dir.path());
        assert!(settings.touch_id);
        assert_eq!(settings.list_width, None);
        assert_eq!(settings.window, None);
    }

    #[test]
    fn an_old_last_chat_is_dropped_from_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let old =
            br#"{"touch_id":true,"show_text":false,"last_chat":"c1d2"}"#;
        std::fs::write(dir.path().join(FILE), old).unwrap();
        let settings = GuiSettings::load(dir.path());
        assert!(settings.touch_id);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains("last_chat") && !text.contains("c1d2"));
    }

    #[test]
    fn theme_preference_survives_other_settings_updates() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            br#"{"touch_id":true,"theme":"dark"}"#,
        )
        .unwrap();
        GuiSettings::update(dir.path(), |s| s.show_text = true).unwrap();
        let value: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.path().join(FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["touch_id"], true);
        assert_eq!(value["show_text"], true);
    }

    #[test]
    fn update_keeps_the_other_fields() {
        let dir = tempfile::tempdir().unwrap();
        GuiSettings::update(dir.path(), |s| s.list_width = Some(260.0))
            .unwrap();
        GuiSettings::update(dir.path(), |s| s.touch_id = true).unwrap();
        let settings = GuiSettings::load(dir.path());
        assert_eq!(settings.list_width, Some(260.0));
        assert!(settings.touch_id);
    }

    fn screen() -> WindowPlace {
        WindowPlace { x: 0.0, y: 0.0, width: 1440.0, height: 900.0 }
    }

    #[test]
    fn a_place_on_a_screen_stays() {
        let place =
            WindowPlace { x: 100.0, y: 80.0, width: 900.0, height: 600.0 };
        assert_eq!(place_on_screen(place, &[screen()]), Some(place));
    }

    #[test]
    fn a_place_off_screen_is_centered() {
        let place = WindowPlace {
            x: 3000.0,
            y: 80.0,
            width: 900.0,
            height: 600.0,
        };
        assert_eq!(place_on_screen(place, &[screen()]), None);
        assert_eq!(place_on_screen(place, &[]), None);
    }

    #[test]
    fn a_small_place_is_not_used() {
        let place =
            WindowPlace { x: 10.0, y: 10.0, width: 100.0, height: 600.0 };
        assert_eq!(place_on_screen(place, &[screen()]), None);
    }
}
