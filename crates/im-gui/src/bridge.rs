use anyhow::Result;
use im_app::session::Session;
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
    pub fn new(path: PathBuf, debug: bool) -> Result<Self> {
        Ok(Self {
            session: Session::new(path, debug)?,
            #[cfg(test)]
            performed: Vec::new(),
        })
    }

    pub fn pump(&mut self) -> bool {
        self.session.tick()
    }
}
