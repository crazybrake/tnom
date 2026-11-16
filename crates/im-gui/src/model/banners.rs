//! The banners above the feed.
use im_core::client::{AccessProblem, ChatView, Setup, Verification};
use im_core::group::{GroupKind, Rights};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Banner {
    Unverified,
    KeyChanged,
    HistoryDiffers,
    Problem(&'static str),
    SetupPending,
    /// A group join that waits for an owner or admin, or for the
    /// welcome of a one-time code.
    WaitingForApproval,
    ReadOnly,
    /// The profile has no access on the gateway of the chat.
    NoAccess,
}

impl Banner {
    /// The text for a person. `ReadOnly` shows in place of the composer.
    pub fn text(self) -> &'static str {
        match self {
            Self::Unverified => {
                "Not verified; compare the codes in Info > Verify"
            }
            Self::KeyChanged => "Identity changed; sending is blocked",
            Self::HistoryDiffers => {
                "The group history differs between members"
            }
            Self::Problem(text) => text,
            Self::SetupPending => "Setup pending; waiting for the person",
            Self::WaitingForApproval => {
                "Waiting to join; a link needs approval by an owner or admin"
            }
            Self::ReadOnly => "Read only",
            Self::NoAccess => AccessProblem::NoAccess.description(),
        }
    }

    /// True for a banner that a person must act on.
    pub fn is_error(self) -> bool {
        matches!(self, Self::KeyChanged | Self::Problem(_))
    }
}

/// The banners of a chat, the most important first.
pub fn banners(chat: &ChatView, has_self: bool) -> Vec<Banner> {
    let mut out = Vec::new();
    let direct = chat.kind == GroupKind::Direct;
    if chat.verification == Verification::KeyChanged {
        out.push(Banner::KeyChanged);
    }
    if let Some(problem) = chat.problem {
        out.push(Banner::Problem(problem.description()));
    }
    if chat.history_differs {
        out.push(Banner::HistoryDiffers);
    }
    if chat.setup == Setup::Pending && !direct {
        out.push(Banner::WaitingForApproval);
    } else if chat.setup == Setup::Pending {
        out.push(Banner::SetupPending);
    } else if direct
        && chat.setup == Setup::Ready
        && chat.verification == Verification::Unverified
    {
        out.push(Banner::Unverified);
    }
    if !direct
        && chat.setup == Setup::Ready
        && !chat.rights.has(Rights::SEND)
    {
        out.push(Banner::ReadOnly);
    }
    // Only a profile with no self group has no access as its state. A
    // chat on a foreign gateway of a normal profile shows the text
    // where an action would be. The text shows once: a chat problem
    // with the same text is it.
    let text = AccessProblem::NoAccess.description();
    if !has_self
        && !chat.can_create
        && !out.iter().any(|b| b.text() == text)
    {
        out.push(Banner::NoAccess);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, group};
    use im_core::client::{Problem, Setup, Verification};
    use im_core::group::Rights;

    #[test]
    fn a_reader_sees_read_only() {
        assert_eq!(banners(&group("g", "Team", 0), true), [Banner::ReadOnly]);
        let member = group("g", "Team", Rights::SEND);
        assert!(banners(&member, true).is_empty());
    }

    #[test]
    fn the_no_access_banner_shows_once() {
        let mut team = group("g", "Team", Rights::SEND);
        team.can_create = false;
        assert_eq!(banners(&team, false), [Banner::NoAccess]);
        assert_eq!(
            Banner::NoAccess.text(),
            "You have no access to this server. Ask a member for access."
        );
        // The same text as a chat problem is not repeated.
        team.problem = Some(Problem::NoAccess);
        assert_eq!(banners(&team, false).len(), 1);
        assert!(!banners(&team, false).contains(&Banner::NoAccess));
        assert!(banners(&group("g", "Team", Rights::SEND), false)
            .is_empty());
    }

    #[test]
    fn a_normal_profile_shows_no_banner_on_a_foreign_gateway() {
        let mut team = group("g", "Team", Rights::SEND);
        team.can_create = false;
        assert!(banners(&team, true).is_empty());
    }

    #[test]
    fn history_differs_shows_a_banner() {
        let mut team = group("g", "Team", Rights::SEND);
        team.history_differs = true;
        assert_eq!(banners(&team, true), [Banner::HistoryDiffers]);
    }

    #[test]
    fn a_problem_uses_its_description() {
        let mut alpha = chat("a", "Alpha");
        alpha.problem = Some(Problem::Quota);
        assert_eq!(
            banners(&alpha, true),
            [Banner::Problem("Service quota reached")]
        );
    }

    #[test]
    fn a_direct_chat_shows_its_verification_and_setup() {
        let mut alpha = chat("a", "Alpha");
        alpha.verification = Verification::Unverified;
        assert_eq!(banners(&alpha, true), [Banner::Unverified]);
        alpha.verification = Verification::KeyChanged;
        assert_eq!(banners(&alpha, true), [Banner::KeyChanged]);
        let mut bob = chat("b", "Bob");
        bob.setup = Setup::Pending;
        bob.verification = Verification::Unverified;
        assert_eq!(banners(&bob, true), [Banner::SetupPending]);
    }

    #[test]
    fn a_pending_group_waits_for_approval() {
        let mut team = crate::model::fixtures::group("g", "Team", 0);
        team.setup = Setup::Pending;
        assert_eq!(banners(&team, true), [Banner::WaitingForApproval]);
        assert_eq!(
            Banner::WaitingForApproval.text(),
            "Waiting to join; a link needs approval by an owner or admin"
        );
    }
}
