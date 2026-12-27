//! The recovery key while a person writes it down, and the texts of the
//! backups that the clients share.

use crate::text::clean_text;
use anyhow::Result;
use im_core::backup::RecoveryKey;
use im_core::client::{
    BackupProblem, BackupView, ChatView, Problem, ReturnState, ReturnWait,
    Roots, Snapshot,
};
use zeroize::Zeroizing;

/// A new recovery key that does not work yet: it starts to work after
/// the person typed three of its words from the paper.
pub struct KeyForm {
    key: RecoveryKey,
    /// The places of the asked words, from 1, in order.
    asked: [usize; 3],
    /// The person accepted that new files cannot bring back some chats.
    loss: bool,
}

impl KeyForm {
    pub fn new() -> Result<Self> {
        let key = RecoveryKey::generate()?;
        let mut left: Vec<usize> = (1..=24).collect();
        let mut asked = [0; 3];
        for place in &mut asked {
            let random =
                u64::from_be_bytes(im_core::vault::random_bytes()?);
            let at = random % left.len() as u64;
            *place = left.remove(at as usize);
        }
        asked.sort_unstable();
        Ok(Self { key, asked, loss: false })
    }

    pub(crate) fn with_loss(self, loss: bool) -> Self {
        Self { loss, ..self }
    }

    pub(crate) fn loses_chats(&self) -> bool {
        self.loss
    }

    /// The 24 words with one space between them.
    pub fn words(&self) -> Zeroizing<String> {
        self.key.words()
    }

    pub fn asked(&self) -> [usize; 3] {
        self.asked
    }

    /// True when `text` has the asked words in their order.
    pub fn check(&self, text: &str) -> bool {
        let words = self.words();
        let all: Vec<&str> = words.split(' ').collect();
        let typed = Zeroizing::new(text.to_lowercase());
        typed
            .split_whitespace()
            .eq(self.asked.iter().map(|place| all[place - 1]))
    }

    pub fn into_key(self) -> RecoveryKey {
        self.key
    }
}

pub const WRONG_WORDS: &str =
    "These are not the asked words. Look at your paper";
pub const NOT_NEEDED: &str =
    "This device has the keys of its chats. It needs no words";
pub const NOT_THE_KEY: &str =
    "These are not 24 recovery words. Look for a wrong or missing word";
/// After a file went into the folder.
pub const WRITTEN: &str = "The backup is written";
pub const KEY_WORKS: &str = "The recovery key works now";
pub const KEY_OFFER: &str =
    "Make a recovery key: without a backup, a lost device is a lost \
     profile";
pub const STALE_OFFER: &str =
    "A removed device knows your recovery key. Make a new one";
pub const REMIND: &str =
    "Your last backup is old, or a new chat is not in it";
/// After a restore, until a file has the new keys of the chats.
pub const RENEW: &str =
    "Save a new backup now. The old file cannot bring you back a second \
     time";
/// Above the 24 words.
pub const WRITE_DOWN: &str =
    "Write these 24 words on paper, in this order. They show only once. \
     The file and these words together give full access to your chats. \
     Keep them apart from the file.";
/// The two notes of a restore, before the words are typed.
pub const OTHER_DEVICES: &str =
    "All your other devices leave the chats. If one still works, link a \
     new device from it instead";
pub const RETURN_SOON: &str =
    "Your old messages show at once. Then tnom returns to your chats by \
     itself; this can take from minutes to days.";
/// In place of the guide, after the restore of a file with no keys.
pub const OLD_MESSAGES_ONLY: &str =
    "This file has the old messages only. Ask a member of each chat for \
     a new invitation.";
/// After the first file with a key that took the place of an old one.
pub const DESTROY_OLD: &str = "Destroy the old files and the old words";
/// In its place after a key that lost chats, for good.
pub const KEEP_OLD: &str =
    "Keep the old files and words: they can hold more chats";
/// What a backup cannot do, where a person sets it up.
pub const LIMITS: &str =
    "A chat comes back when another member who can write is online; a \
     chat newer than the last file needs a new invitation";
/// It stays on the screen until the words were typed.
pub const WORDS_NEEDED: &str =
    "Type your 24 recovery words now. Until then new backup files cannot \
     bring your chats back";

pub const OLD_WORDS_TITLE: &str = "Keys of your chats";
/// The buttons of the old words, of their loss, and of a removal in a
/// group with no proof.
pub const TYPE_WORDS: &str = "Type the 24 words";
pub const WORDS_LOST: &str = "I lost the words";
pub const LOSE_CHATS: &str = "Make a new key";
pub const REMOVE_ANYWAY: &str = "Remove anyway";

/// A text that a person reads one time.
pub struct Guide {
    pub title: &'static str,
    pub lines: &'static [&'static str],
}

/// What a person sees after a restore, and why.
pub const RETURN_GUIDE: Guide = Guide {
    title: "What happens now",
    lines: &[
        "Your old messages are here. You can read them without a network.",
        "tnom asks each chat to let you back in. Nobody has to approve \
         it, but one member who can write has to be online. This can \
         take from minutes to days.",
        "Until then you can read a chat, but not write in it. You can \
         close tnom; it goes on at the next start.",
        "Your other devices leave the chats. Link them again from this \
         one.",
        "Messages between the last backup and your return do not come \
         back.",
        "In a group, wait until a second member writes before you remove \
         somebody. Then you know that the group is the real one. A \
         device that you link gets the group after that, too.",
        "If a chat says \"Ask a member for a new invitation\", its keys \
         changed after the backup. The old messages stay here. A chat \
         that is newer than the backup is not here.",
        "When your chats are back, make a new recovery key and save a new \
         backup. The lost device knows the old key, and the old file \
         cannot bring you back a second time.",
    ],
};

/// The state of all returns of this client, while some of them wait.
pub fn return_status(snapshot: &Snapshot) -> Option<String> {
    match snapshot.returning {
        0 => None,
        1 => Some("Coming back to 1 chat".to_owned()),
        count => Some(format!("Coming back to {count} chats")),
    }
}

/// What the person must know about the return into this chat: the own
/// one, or the one of another member.
pub fn return_line(chat: &ChatView) -> Option<String> {
    if let Some(state) = chat.returning {
        let text = match state {
            ReturnState::Waiting => "Waiting for a member to come online",
            ReturnState::NeedsInvitation => {
                "Ask a member for a new invitation"
            }
            ReturnState::Gone => "This chat is no longer on the server",
        };
        return Some(text.to_owned());
    }
    if chat.problem == Some(Problem::Removed) {
        let maker = clean_text(chat.unproved.as_ref()?);
        return Some(format!(
            "Removed by {maker}, in a group that was not confirmed"
        ));
    }
    let (first, more) = chat.return_waits.split_first()?;
    let line = wait_text(first);
    Some(match more.len() {
        0 => line,
        count => format!("{line} (and {count} more)"),
    })
}

/// Why nobody can write in this chat, if the person came back into it on
/// another device.
pub fn closed_text(chat: &ChatView) -> Option<&'static str> {
    let gone = chat.problem == Some(Problem::Replaced);
    gone.then(|| Problem::Replaced.description())
}

/// Why a person cannot come back yet.
fn wait_text(wait: &ReturnWait) -> String {
    let name = clean_text(&wait.name);
    let late: Vec<_> =
        wait.late.iter().map(|one| clean_text(one)).collect();
    let others = match late.as_slice() {
        _ if wait.never => {
            return format!(
                "{name} cannot come back here. Send a new invitation"
            );
        }
        [] => return format!("{name} waits to come back"),
        [one] => format!("{one} updates"),
        [one, two] => format!("{one} and {two} update"),
        [first @ .., last] => {
            format!("{}, and {last} update", first.join(", "))
        }
    };
    format!("{name} can come back after {others} tnom")
}

/// What a new key loses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loss {
    /// The live chats that new files cannot bring back.
    pub chats: usize,
    /// This device holds a copy of the keys that nobody opened: it can
    /// have more chats.
    pub copy: bool,
}

/// The question before a new key that loses chats.
pub fn loss_text(loss: Loss) -> String {
    let count = match loss.chats {
        // the chats of the copy that do not live here
        0 => {
            return "New files cannot bring back the chats that are only \
                    in the old backup"
                .to_owned();
        }
        1 => "1 chat".to_owned(),
        count => format!("{count} chats"),
    };
    let text = format!(
        "New files cannot bring back {count} that began on the lost device"
    );
    if loss.copy {
        format!("{text}. More chats can be only in the old backup")
    } else {
        text
    }
}

/// The answer to good words on a device that lives.
pub fn roots_text(roots: Roots) -> String {
    let chats = |count, more: &str| match count {
        1 => format!("1 {more}chat"),
        count => format!("{count} {more}chats"),
    };
    let mut text = format!("Keys of {} are back", chats(roots.chats, ""));
    if roots.kept > 0 {
        let be = if roots.kept == 1 { "is" } else { "are" };
        let more = chats(roots.kept, "more ");
        text.push_str(&format!(". {more} {be} only in the backup"));
    }
    text
}

/// The question before a removal in a group that `maker` can have
/// invented.
pub fn unproved_text(maker: &str) -> String {
    format!(
        "This group is not confirmed yet. Wait for a message from someone \
         other than {}, or the others may lose access",
        clean_text(maker)
    )
}

pub fn problem_text(problem: BackupProblem) -> &'static str {
    match problem {
        BackupProblem::NoFolder => {
            "The backup folder is not there. Is the disk connected?"
        }
        BackupProblem::NoSpace => "There is no space for the backup",
        BackupProblem::Failed => "The backup could not be written",
    }
}

/// What the client asks of the person now, if it asks anything.
pub fn request(view: &BackupView) -> Option<&'static str> {
    if view.words_needed {
        return Some(WORDS_NEEDED);
    }
    // the file goes before the new key: no backup works until then
    if view.renew {
        return Some(RENEW);
    }
    match (view.offer || view.remind, view.key) {
        (false, _) => None,
        (true, false) => Some(KEY_OFFER),
        (true, true) if view.stale && !view.late => Some(STALE_OFFER),
        (true, true) => Some(REMIND),
    }
}

/// The age of the last backup of any own device.
pub fn last_text(last: Option<u64>, now: u64) -> String {
    let Some(at) = last else {
        return "Last backup: none".to_owned();
    };
    match now.saturating_sub(at) / (24 * 3600) {
        0 => "Last backup: less than a day ago".to_owned(),
        1 => "Last backup: 1 day ago".to_owned(),
        days => format!("Last backup: {days} days ago"),
    }
}

/// The state of the recovery key in one line.
pub fn key_text(view: &BackupView) -> String {
    if view.words_needed {
        return WORDS_NEEDED.to_owned();
    }
    match (view.key, &view.primary) {
        (true, _) if view.stale => STALE_OFFER.to_owned(),
        (true, _) => "Recovery key: made".to_owned(),
        (false, Some(name)) => format!(
            "Recovery key: none. Make it on {}, your main device",
            clean_text(name)
        ),
        (false, None) => "Recovery key: none".to_owned(),
    }
}

/// The request for a new file after a restore, what to do with the old
/// files, and what a backup cannot do.
pub fn notes(view: &BackupView) -> Vec<&'static str> {
    let old = match (view.keep_old, view.destroy_old) {
        (true, _) => Some(KEEP_OLD),
        (false, true) => Some(DESTROY_OLD),
        (false, false) => None,
    };
    let renew = view.renew.then_some(RENEW);
    renew.into_iter().chain(old).chain([LIMITS]).collect()
}

/// The page of the backups: their state, what the client asks, and what
/// a backup cannot do.
pub fn page(view: &BackupView, now: u64) -> Vec<String> {
    let mut page = lines(view, now);
    page.extend(notes(view).into_iter().map(str::to_owned));
    page
}

/// All lines of the state of the backups.
pub fn lines(view: &BackupView, now: u64) -> Vec<String> {
    let folder = view.folder.as_ref().map_or_else(
        || "Folder: none".to_owned(),
        |path| {
            let path = path.display().to_string();
            format!("Folder: {}", clean_text(&path))
        },
    );
    let mut lines = vec![key_text(view), folder];
    lines.push(last_text(view.last, now));
    if let Some(problem) = view.problem {
        lines.push(problem_text(problem).to_owned());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(form: &KeyForm) -> String {
        let words = form.words();
        let all: Vec<&str> = words.split(' ').collect();
        form.asked().map(|place| all[place - 1]).join(" ")
    }

    #[test]
    fn the_check_takes_the_three_asked_words_only() {
        let form = KeyForm::new().unwrap();
        let [a, b, c] = form.asked();
        assert!(1 <= a && a < b && b < c && c <= 24);
        let right = asked(&form);
        assert!(form.check(&right));
        assert!(form.check(&format!(" {}\n", right.to_uppercase())));
        assert!(!form.check(""));
        assert!(!form.check(&form.words()));
        let (first, _) = right.rsplit_once(' ').unwrap();
        assert!(!form.check(first));
        assert!(!form.check(&format!("{first} zzz")));
    }

    #[test]
    fn the_state_has_an_age_and_a_problem() {
        const DAY: u64 = 24 * 3600;
        let mut view = BackupView {
            key: true,
            folder: Some("/backups".into()),
            last: Some(100),
            ..BackupView::default()
        };
        assert_eq!(
            lines(&view, 100 + 3 * DAY),
            [
                "Recovery key: made",
                "Folder: /backups",
                "Last backup: 3 days ago"
            ]
        );
        view.problem = Some(BackupProblem::NoSpace);
        assert_eq!(
            lines(&view, 100).last().unwrap(),
            "There is no space for the backup"
        );
        let other = BackupView {
            primary: Some("Mac".into()),
            ..BackupView::default()
        };
        assert_eq!(
            lines(&other, 0)[0],
            "Recovery key: none. Make it on Mac, your main device"
        );
    }

    #[test]
    fn each_request_has_its_text() {
        let view = |offer, remind, key, stale| BackupView {
            offer,
            remind,
            key,
            stale,
            ..BackupView::default()
        };
        assert_eq!(request(&view(false, false, true, false)), None);
        let text = |offer, remind, key, stale| {
            request(&view(offer, remind, key, stale)).unwrap()
        };
        assert_eq!(text(true, false, false, false), KEY_OFFER);
        assert_eq!(text(false, true, false, false), KEY_OFFER);
        assert_eq!(text(true, false, true, true), STALE_OFFER);
        assert_eq!(text(false, true, true, false), REMIND);
        // after a restore the file goes first, also before the new key
        for offer in [false, true] {
            let new = BackupView {
                renew: true,
                ..view(offer, true, true, true)
            };
            assert_eq!(request(&new), Some(RENEW));
            assert_eq!(key_text(&new), STALE_OFFER);
            assert_eq!(notes(&new), [RENEW, LIMITS]);
        }
    }
}
