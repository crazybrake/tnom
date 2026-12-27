use anyhow::Result;
use im_app::action::Action;
use im_app::session::Session;
use im_app::state::Phase;
use im_app::view::ViewId;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Holds the app session. The root view calls `pump` from a timer task
/// each 16 ms and redraws when it returns true.
pub struct Bridge {
    pub preferences: Option<crate::model::preferences::PreferenceWriter>,
    pub native_settings_visible: bool,
    /// The phone opens Settings at the page "Backup".
    pub backup_requested: bool,
    pub session: Session,
    pub platform: Option<std::sync::Arc<dyn crate::platform::Platform>>,
    /// The names of the actions that the views performed.
    #[cfg(test)]
    pub performed: Vec<String>,
}

impl Bridge {
    /// The main view opens no chat by itself: with no open chat the
    /// window shows the list.
    pub fn new(path: PathBuf, debug: bool) -> Result<Self> {
        let preferences = if cfg!(target_os = "ios") {
            Some(crate::model::preferences::PreferenceWriter::new(
                path.clone(),
            )?)
        } else {
            None
        };
        let mut session = Session::new(path, debug)?;
        session.state.set_auto_select(ViewId::MAIN, false);
        Ok(Self {
            native_settings_visible: false,
            backup_requested: false,
            preferences,
            session,
            platform: None,
            #[cfg(test)]
            performed: Vec::new(),
        })
    }

    pub fn pump(&mut self) -> bool {
        self.session.tick()
    }

    /// Stops the worker at the quit of the app, so that the drafts and
    /// the waiting read markers go out. It waits at most `limit`.
    pub fn stop(&mut self, limit: Duration) -> bool {
        let stopped =
            |b: &Self| matches!(b.session.state.phase, Phase::Stopped);
        if !stopped(self) {
            self.session.perform(Action::Quit);
        }
        let start = Instant::now();
        while !stopped(self) && start.elapsed() < limit {
            self.session.tick();
            std::thread::sleep(Duration::from_millis(10));
        }
        stopped(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_waits_for_the_worker() {
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        assert!(bridge.stop(Duration::from_secs(5)));
        assert!(matches!(bridge.session.state.phase, Phase::Stopped));
    }
}
