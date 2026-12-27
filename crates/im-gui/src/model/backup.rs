//! What the chat list says about the backups.
use im_app::recovery;
use im_app::state::{AppState, Phase};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// The setup of a server, from the restored chats.
    Setup,
    MakeKey,
    /// The words of a lost primary.
    Words,
    ChooseFolder,
}

/// One bar above the chats: its text and its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub text: &'static str,
    pub next: Next,
    /// The person can put it off.
    pub later: bool,
}

const READING: &str =
    "These chats are from a backup. Set up a server to write to people.";

impl Next {
    pub fn label(self) -> &'static str {
        match self {
            Self::Setup => "Set up a server",
            Self::MakeKey => "Make a recovery key",
            Self::Words => recovery::TYPE_WORDS,
            Self::ChooseFolder => "Choose a folder",
        }
    }
}

pub fn bar(state: &AppState) -> Option<Bar> {
    let view = &state.backup;
    match state.phase {
        Phase::Reading => {
            let next = Next::Setup;
            return Some(Bar { text: READING, next, later: false });
        }
        Phase::Open => {}
        _ => return None,
    }
    if let Some(problem) = view.problem {
        let text = recovery::problem_text(problem);
        return Some(Bar { text, next: Next::ChooseFolder, later: false });
    }
    let text = recovery::request(view)?;
    let next = match text {
        recovery::WORDS_NEEDED => Next::Words,
        recovery::REMIND | recovery::RENEW => Next::ChooseFolder,
        _ => Next::MakeKey,
    };
    // new files miss the old chats until the words come
    Some(Bar { text, next, later: next != Next::Words })
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_core::client::BackupProblem;

    #[test]
    fn the_bar_asks_for_one_thing() {
        let mut state = AppState::new(false, "/p".into(), false);
        state.backup.offer = true;
        assert_eq!(bar(&state), None);
        state.phase = Phase::Open;
        let shown = bar(&state).unwrap();
        assert_eq!((shown.next, shown.later), (Next::MakeKey, true));
        state.backup.offer = false;
        assert_eq!(bar(&state), None);
        state.backup.key = true;
        state.backup.remind = true;
        assert_eq!(bar(&state).unwrap().next, Next::ChooseFolder);
        // after a restore the new file goes before the new key
        state.backup.stale = true;
        state.backup.offer = true;
        state.backup.renew = true;
        let shown = bar(&state).unwrap();
        assert_eq!(shown.text, recovery::RENEW);
        assert_eq!((shown.next, shown.later), (Next::ChooseFolder, true));
        state.backup.problem = Some(BackupProblem::NoFolder);
        assert!(!bar(&state).unwrap().later);
        state.phase = Phase::Reading;
        assert_eq!(bar(&state).unwrap().next, Next::Setup);
    }

    /// The words of a lost primary have no "Later": new files cannot
    /// bring the chats back before they come.
    #[test]
    fn the_old_words_are_a_standing_request() {
        let mut state = AppState::new(false, "/p".into(), false);
        state.phase = Phase::Open;
        state.backup.words_needed = true;
        let shown = bar(&state).unwrap();
        assert_eq!(shown.text, recovery::WORDS_NEEDED);
        assert!(!shown.later);
        assert_eq!(shown.next.label(), recovery::TYPE_WORDS);
    }
}
