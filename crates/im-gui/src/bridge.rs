use anyhow::Result;
use im_app::session::Session;
use im_app::view::ViewId;
use std::path::PathBuf;

/// Holds the app session. The root view calls `pump` from a timer task
/// each 16 ms and redraws when it returns true.
pub struct Bridge {
    pub session: Session,
    /// The names of the actions that the views performed.
    #[cfg(test)]
    pub performed: Vec<String>,
}

impl Bridge {
    /// The main view opens no chat by itself: with no open chat the
    /// window shows the list.
    pub fn new(path: PathBuf, debug: bool) -> Result<Self> {
        let mut session = Session::new(path, debug)?;
        session.state.set_auto_select(ViewId::MAIN, false);
        Ok(Self {
            session,
            #[cfg(test)]
            performed: Vec::new(),
        })
    }

    pub fn pump(&mut self) -> bool {
        self.session.tick()
    }
}
