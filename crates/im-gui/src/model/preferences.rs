//! Serialized device-local preference writes away from the UI thread.
use super::settings::{GuiSettings, ThemePreference};
use std::{
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
};

pub enum PreferenceChange {
    Theme(ThemePreference),
    TouchId(bool),
    Identity { touch_id: bool, show_text: bool },
}

type Reply = Result<(), &'static str>;
type Write = (PreferenceChange, mpsc::Sender<Reply>);

#[derive(Clone)]
pub struct PreferenceWriter {
    requests: SyncSender<Write>,
}
impl PreferenceWriter {
    pub fn new(profile: PathBuf) -> io::Result<Self> {
        let (requests, incoming) = mpsc::sync_channel::<Write>(16);
        std::thread::Builder::new().name("im-preferences".into()).spawn(
            move || {
                for (change, reply) in incoming {
                    let saved =
                        GuiSettings::update(&profile, |settings| {
                            match change {
                                PreferenceChange::Theme(choice) => {
                                    settings.theme = choice
                                }
                                PreferenceChange::TouchId(on) => {
                                    settings.touch_id = on
                                }
                                PreferenceChange::Identity {
                                    touch_id,
                                    show_text,
                                } => {
                                    settings.touch_id = touch_id;
                                    settings.show_text = show_text;
                                }
                            }
                        })
                        .map_err(|_| {
                            "Could not save the preference. Try again."
                        });
                    let _ = reply.send(saved);
                }
            },
        )?;
        Ok(Self { requests })
    }
    /// Enqueue only. The UI polls the returned receiver without waiting.
    pub fn write(
        &self,
        change: PreferenceChange,
    ) -> Result<Receiver<Reply>, &'static str> {
        let (reply, result) = mpsc::channel();
        self.requests
            .try_send((change, reply))
            .map_err(|_| "Preference changes are busy. Try again.")?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::settings::{GuiSettings, ThemePreference};
    use std::time::Duration;

    #[test]
    fn native_theme_changes_persist_all_three_choices() {
        let dir = tempfile::tempdir().unwrap();
        let writer = PreferenceWriter::new(dir.path().to_owned()).unwrap();
        for choice in [
            ThemePreference::Dark,
            ThemePreference::Light,
            ThemePreference::System,
        ] {
            let done =
                writer.write(PreferenceChange::Theme(choice)).unwrap();
            assert!(done
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .is_ok());
            assert_eq!(GuiSettings::load(dir.path()).theme, choice);
        }
    }

    #[test]
    fn native_theme_write_reports_disk_failure() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-a-directory");
        std::fs::write(&file, b"fixture").unwrap();
        let writer = PreferenceWriter::new(file.clone()).unwrap();
        let done = writer
            .write(PreferenceChange::Theme(ThemePreference::Dark))
            .unwrap();
        assert!(done
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .is_err());
        assert_eq!(std::fs::read(file).unwrap(), b"fixture");
    }

    #[test]
    fn native_theme_keeps_a_concurrent_identity_preference() {
        let dir = tempfile::tempdir().unwrap();
        let writer = PreferenceWriter::new(dir.path().to_owned()).unwrap();
        let other = writer.clone();
        let identity = std::thread::spawn(move || {
            other
                .write(PreferenceChange::Identity {
                    touch_id: true,
                    show_text: true,
                })
                .unwrap()
        });
        let theme = writer
            .write(PreferenceChange::Theme(ThemePreference::Dark))
            .unwrap();
        assert!(theme
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .is_ok());
        assert!(identity
            .join()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .is_ok());
        let saved = GuiSettings::load(dir.path());
        assert_eq!(saved.theme, ThemePreference::Dark);
        assert!(saved.touch_id && saved.show_text);
    }
}
