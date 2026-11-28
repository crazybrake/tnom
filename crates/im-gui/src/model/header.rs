//! The two lines of the chat header.
use im_app::text::clean_text;
use im_core::client::{ChatView, Verification};
use im_core::group::{GroupKind, Rights};

/// The grey line under the title. A link problem comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subtitle {
    None,
    /// The member count, the own name in the group, which the other
    /// members see, and the join requests that wait for the own answer.
    Members(usize, Option<String>, usize),
    NotVerified,
    KeyChanged,
    Offline,
    Connecting,
}

impl Subtitle {
    pub fn text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Members(count, own, requests) => {
                let count = match count {
                    1 => "1 member".to_owned(),
                    n => format!("{n} members"),
                };
                let own = own.as_deref().unwrap_or("no name");
                let waiting = match requests {
                    0 => String::new(),
                    1 => " · 1 request".to_owned(),
                    n => format!(" · {n} requests"),
                };
                format!("{count} · you: {own}{waiting}")
            }
            Self::NotVerified => "not verified".to_owned(),
            Self::KeyChanged => "identity changed".to_owned(),
            Self::Offline => "offline".to_owned(),
            Self::Connecting => "connecting".to_owned(),
        }
    }

    pub fn phone_text(&self) -> String {
        match self {
            Self::Members(1, _, _) => "1 member".into(),
            Self::Members(count, _, _) => format!("{count} members"),
            _ => self.text(),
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
            if chat.rights.has(Rights::INVITE) {
                chat.requests.len()
            } else {
                0
            },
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
    use crate::model::fixtures::{chat, group, request};

    #[test]
    fn a_group_shows_the_member_count() {
        let team = group("g", "Team", 1);
        let (title, subtitle) = header_lines(&team, Some(true));
        assert_eq!(title, "Team");
        assert_eq!(subtitle.text(), "0 members · you: no name");
        let one = Subtitle::Members(1, Some("Ann".into()), 0);
        assert_eq!(one.text(), "1 member · you: Ann");
    }

    #[test]
    fn a_group_shows_the_own_name_that_others_see() {
        let mut team = group("g", "Team", 1);
        team.own_name = Some("Al\u{202e}ice".into());
        let (_, subtitle) = header_lines(&team, Some(true));
        assert_eq!(
            subtitle,
            Subtitle::Members(0, Some("Al ice".into()), 0)
        );
    }

    #[test]
    fn the_header_counts_the_requests() {
        let mut team = group("g", "Team", im_core::group::Rights::INVITE);
        team.requests = vec![request("ann"), request("bob")];
        let (_, subtitle) = header_lines(&team, Some(true));
        assert_eq!(
            subtitle.text(),
            "0 members · you: no name · 2 requests"
        );
        let mut plain = team.clone();
        plain.rights = im_core::group::Rights(0);
        let (_, subtitle) = header_lines(&plain, Some(true));
        assert_eq!(subtitle.text(), "0 members · you: no name");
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

#[cfg(test)]
mod phone_subtitle_tests {
    use super::*;
    #[test]
    fn phone_header_keeps_member_count_without_own_name() {
        let subtitle =
            Subtitle::Members(3, Some("A long own name".into()), 4);
        assert_eq!(subtitle.phone_text(), "3 members");
        assert!(subtitle.text().contains("A long own name"));
        assert_eq!(Subtitle::Offline.phone_text(), "offline");
    }
}
