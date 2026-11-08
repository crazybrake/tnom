//! The two lines of the chat header.
use im_app::text::clean_text;
use im_core::client::{ChatView, Verification};
use im_core::group::GroupKind;

/// The grey line under the title. A link problem comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subtitle {
    None,
    /// The member count and the own name in the group, which the other
    /// members see.
    Members(usize, Option<String>),
    NotVerified,
    KeyChanged,
    Offline,
    Connecting,
}

impl Subtitle {
    pub fn text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Members(count, own) => {
                let count = match count {
                    1 => "1 member".to_owned(),
                    n => format!("{n} members"),
                };
                let own = own.as_deref().unwrap_or("no name");
                format!("{count} · you: {own}")
            }
            Self::NotVerified => "not verified".to_owned(),
            Self::KeyChanged => "identity changed".to_owned(),
            Self::Offline => "offline".to_owned(),
            Self::Connecting => "connecting".to_owned(),
        }
    }

    /// True for a line in the warning color.
    pub fn warns(&self) -> bool {
        matches!(
            self,
            Self::NotVerified | Self::KeyChanged | Self::Offline
        )
    }
}

pub fn header_lines(
    chat: &ChatView,
    online: Option<bool>,
) -> (String, Subtitle) {
    let title = clean_text(&chat.label);
    let subtitle = match (online, chat.kind, chat.verification) {
        (Some(false), _, _) => Subtitle::Offline,
        (None, _, _) => Subtitle::Connecting,
        (_, GroupKind::Group, _) => Subtitle::Members(
            chat.members.len(),
            chat.own_name.as_deref().map(clean_text),
        ),
        (_, _, Verification::Unverified) => Subtitle::NotVerified,
        (_, _, Verification::KeyChanged) => Subtitle::KeyChanged,
        (_, _, Verification::Verified) => Subtitle::None,
    };
    (title, subtitle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, group};

    #[test]
    fn a_group_shows_the_member_count() {
        let team = group("g", "Team", 1);
        let (title, subtitle) = header_lines(&team, Some(true));
        assert_eq!(title, "Team");
        assert_eq!(subtitle.text(), "0 members · you: no name");
        let one = Subtitle::Members(1, Some("Ann".into()));
        assert_eq!(one.text(), "1 member · you: Ann");
    }

    #[test]
    fn a_group_shows_the_own_name_that_others_see() {
        let mut team = group("g", "Team", 1);
        team.own_name = Some("Al\u{202e}ice".into());
        let (_, subtitle) = header_lines(&team, Some(true));
        assert_eq!(subtitle, Subtitle::Members(0, Some("Al ice".into())));
    }

    #[test]
    fn a_direct_chat_shows_its_verification() {
        let mut bob = chat("b", "Bob");
        assert_eq!(header_lines(&bob, Some(true)).1, Subtitle::None);
        bob.verification = Verification::Unverified;
        assert_eq!(
            header_lines(&bob, Some(true)).1,
            Subtitle::NotVerified
        );
        bob.verification = Verification::KeyChanged;
        assert_eq!(header_lines(&bob, Some(true)).1, Subtitle::KeyChanged);
    }

    #[test]
    fn offline_comes_first() {
        let team = group("g", "Team", 1);
        assert_eq!(header_lines(&team, Some(false)).1, Subtitle::Offline);
        assert_eq!(header_lines(&team, None).1, Subtitle::Connecting);
    }
}
