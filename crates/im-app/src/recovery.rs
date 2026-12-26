//! The recovery key while a person writes it down, and the texts of the
//! backups that the clients share.

use anyhow::Result;
use im_core::backup::RecoveryKey;
use im_core::client::{BackupProblem, BackupView};
use zeroize::Zeroizing;

/// A new recovery key that does not work yet: it starts to work after
/// the person typed three of its words from the paper.
pub struct KeyForm {
    key: RecoveryKey,
    /// The places of the asked words, from 1, in order.
    asked: [usize; 3],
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
        Ok(Self { key, asked })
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
pub const NOT_THE_KEY: &str =
    "These are not 24 recovery words. Look for a wrong or missing word";
pub const KEY_WORKS: &str = "The recovery key works now";
pub const KEY_OFFER: &str =
    "Make a recovery key: without a backup, a lost device is a lost \
     profile";
pub const STALE_OFFER: &str =
    "A removed device knows your recovery key. Make a new one";
pub const REMIND: &str =
    "Your last backup is old, or a new chat is not in it";
/// Above the 24 words.
pub const WRITE_DOWN: &str =
    "Write these 24 words on paper, in this order. They show only once. \
     Who has them and a backup file can read all your messages. Keep \
     them apart from the file.";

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
    match (view.key, &view.primary) {
        (true, _) if view.stale => STALE_OFFER.to_owned(),
        (true, _) => "Recovery key: made".to_owned(),
        (false, Some(name)) => format!(
            "Recovery key: none. Make it on {}, your main device",
            crate::text::clean_text(name)
        ),
        (false, None) => "Recovery key: none".to_owned(),
    }
}

/// All lines of the state of the backups.
pub fn lines(view: &BackupView, now: u64) -> Vec<String> {
    let folder = view.folder.as_ref().map_or_else(
        || "Folder: none".to_owned(),
        |path| {
            let path = path.display().to_string();
            format!("Folder: {}", crate::text::clean_text(&path))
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
    }
}
