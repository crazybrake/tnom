use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::Path;

const FILE: &str = "gui.json";

/// GUI choices that live next to the profile. No secret goes here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GuiSettings {
    pub touch_id: bool,
    pub show_text: bool,
}

impl GuiSettings {
    /// A missing or bad file gives the default.
    pub fn load(profile: &Path) -> GuiSettings {
        std::fs::read(profile.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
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
        let settings = GuiSettings { touch_id: true, show_text: true };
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
    fn settings_hold_no_other_fields() {
        let text = serde_json::to_string(&GuiSettings::default()).unwrap();
        assert_eq!(text, r#"{"touch_id":false,"show_text":false}"#);
    }
}
