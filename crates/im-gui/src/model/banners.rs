//! The banners above the feed.
use im_app::recovery::{closed_text, return_line};
use im_app::text::clean_text;
use im_core::client::{AskEnd, ChatView, Setup, Verification};
use im_core::group::{GroupKind, Rights};

pub const WAITING_FOR_PEER: &str =
    "Waiting for the other person to open the app";

/// What a bar of an ask offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskBar {
    /// Someone asks this person: [Accept] [Refuse].
    Asked,
    /// Someone offers this person access: [Accept] [No].
    Offered,
    /// This person asked and waits: [Cancel].
    Waiting,
    /// The grant came, but its right could not be used. No button.
    Unusable,
}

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
    /// The chat came from a backup.
    Restored,
    /// A person comes back into this chat, or cannot; the text needs the
    /// chat, see `recovery::return_line`.
    Return,
    /// The request code of a waiting group join; the joiner and the
    /// approver compare it. The view adds the symbols to the text.
    RequestCode([usize; 12]),
    /// A bar for the ask at this place of `ChatView.asks`; the text
    /// needs the chat, see `ask_line`.
    Ask(usize, AskBar),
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
            Self::SetupPending => WAITING_FOR_PEER,
            Self::WaitingForApproval => {
                "Waiting to join; a link needs approval by an owner or admin"
            }
            Self::ReadOnly => "Read only",
            Self::Restored => im_app::state::ONLY_TO_READ,
            Self::RequestCode(_) => "Your request code:",
            Self::Ask(..) => "Access",
            Self::Return => "Return",
        }
    }

    /// True for a banner that a person must act on.
    pub fn is_error(self) -> bool {
        matches!(self, Self::KeyChanged | Self::Problem(_))
    }
}

/// The text of the bar of the ask at `index`.
pub fn ask_line(chat: &ChatView, index: usize, bar: AskBar) -> String {
    let Some(ask) = chat.asks.get(index) else {
        return String::new();
    };
    let from = clean_text(&ask.from_name);
    let to = clean_text(&ask.to_name);
    match bar {
        AskBar::Asked => format!("{from} asks for access to the server"),
        AskBar::Offered => format!("{from} offers access"),
        AskBar::Waiting => format!("Waiting for {to}"),
        AskBar::Unusable => {
            format!("The access from {to} could not be used")
        }
    }
}

/// The bars of the asks of a chat: each open ask or offer to this
/// person, the open own ask, and an own ask whose grant was lost.
fn ask_banners(chat: &ChatView) -> Vec<Banner> {
    let mut out = Vec::new();
    for (index, ask) in chat.asks.iter().enumerate() {
        let bar = match (ask.end, ask.offer, ask.mine) {
            (None, false, false) => AskBar::Asked,
            (None, true, true) => AskBar::Offered,
            (None, false, true) => AskBar::Waiting,
            _ => continue,
        };
        out.push(Banner::Ask(index, bar));
    }
    // The last own ask shows its lost grant, until a new ask follows.
    let last = chat.asks.iter().rposition(|ask| !ask.offer && ask.mine);
    if let Some(index) = last {
        if chat.asks[index].end == Some(AskEnd::Unusable) {
            out.push(Banner::Ask(index, AskBar::Unusable));
        }
    }
    out
}

/// The banners of a chat, the most important first. A profile with no
/// access gets no bar: the no-access text shows only at the actions
/// that are off.
pub fn banners(chat: &ChatView) -> Vec<Banner> {
    let mut out = Vec::new();
    if return_line(chat).is_some() {
        out.push(Banner::Return);
    }
    if chat.restored {
        out.extend([Banner::Restored, Banner::ReadOnly]);
        return out;
    }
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
        if let Some(code) = chat.request_code {
            out.push(Banner::RequestCode(code));
        }
    } else if chat.setup == Setup::Pending {
        out.push(Banner::SetupPending);
    } else if direct
        && chat.setup == Setup::Ready
        && chat.verification == Verification::Unverified
    {
        out.push(Banner::Unverified);
    }
    if closed_text(chat).is_some()
        || (direct && chat.setup == Setup::Expired)
        || (!direct
            && chat.setup == Setup::Ready
            && !chat.rights.has(Rights::SEND))
    {
        out.push(Banner::ReadOnly);
    }
    out.extend(ask_banners(chat));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, group};
    use im_core::client::{Problem, Setup, Verification};
    use im_core::group::Rights;

    #[test]
    fn a_closed_direct_chat_is_read_only() {
        let mut closed = chat("d", "Peer");
        closed.setup = Setup::Expired;
        closed.problem = Some(Problem::PeerLeft);
        assert_eq!(
            banners(&closed),
            [
                Banner::Problem(Problem::PeerLeft.description()),
                Banner::ReadOnly,
            ]
        );
    }

    #[test]
    fn a_pending_direct_chat_is_not_read_only() {
        let mut pending = chat("d", "Peer");
        pending.setup = Setup::Pending;
        assert_eq!(banners(&pending), [Banner::SetupPending]);
    }

    #[test]
    fn a_restored_chat_has_no_composer() {
        let mut chat = group("g", "Team", 0);
        chat.restored = true;
        chat.history_differs = true;
        let shown = [Banner::Restored, Banner::ReadOnly];
        assert_eq!(banners(&chat), shown);
    }

    #[test]
    fn a_reader_sees_read_only() {
        assert_eq!(banners(&group("g", "Team", 0)), [Banner::ReadOnly]);
        let member = group("g", "Team", Rights::SEND);
        assert!(banners(&member).is_empty());
    }

    #[test]
    fn no_access_shows_no_banner() {
        let mut team = group("g", "Team", Rights::SEND);
        team.can_create = false;
        assert!(banners(&team).is_empty());
        let text =
            "You have no access to this server. Ask a member for access.";
        assert!(!banners(&team).iter().any(|b| b.text() == text));
        // a chat problem with the same text still shows once
        team.problem = Some(Problem::NoAccess);
        assert_eq!(banners(&team).len(), 1);
    }

    fn ask(
        id: u8,
        from: &str,
        to: &str,
        offer: bool,
        mine: bool,
    ) -> im_core::client::AskView {
        im_core::client::AskView {
            id: im_wire::Fixed([id; 32]),
            from: im_core::group::MemberId(im_wire::Fixed([1; 32])),
            to: im_core::group::MemberId(im_wire::Fixed([2; 32])),
            from_name: from.into(),
            to_name: to.into(),
            pin: None,
            end: None,
            mine,
            offer,
            made_at: 1,
        }
    }

    #[test]
    fn an_open_ask_shows_a_bar_for_the_asked() {
        let mut team = group("g", "Team", Rights::SEND);
        team.asks = vec![ask(1, "Ann", "Me", false, false)];
        let found = banners(&team);
        assert_eq!(found, [Banner::Ask(0, AskBar::Asked)]);
        assert_eq!(
            ask_line(&team, 0, AskBar::Asked),
            "Ann asks for access to the server"
        );
        // an ended ask shows no bar
        team.asks[0].end = Some(AskEnd::Refused);
        assert!(banners(&team).is_empty());
    }

    #[test]
    fn an_offer_and_an_own_ask_show_their_bars() {
        let mut team = group("g", "Team", Rights::SEND);
        team.asks = vec![
            ask(1, "Ann", "Me", true, true),
            ask(2, "Me", "Bob", false, true),
        ];
        assert_eq!(
            banners(&team),
            [
                Banner::Ask(0, AskBar::Offered),
                Banner::Ask(1, AskBar::Waiting)
            ]
        );
        assert_eq!(
            ask_line(&team, 0, AskBar::Offered),
            "Ann offers access"
        );
        assert_eq!(ask_line(&team, 1, AskBar::Waiting), "Waiting for Bob");
    }

    #[test]
    fn a_lost_grant_shows_to_the_asker_until_a_new_ask() {
        let mut team = group("g", "Team", Rights::SEND);
        team.asks = vec![ask(1, "Me", "Bob", false, true)];
        team.asks[0].end = Some(AskEnd::Unusable);
        assert_eq!(banners(&team), [Banner::Ask(0, AskBar::Unusable)]);
        assert_eq!(
            ask_line(&team, 0, AskBar::Unusable),
            "The access from Bob could not be used"
        );
        team.asks.push(ask(2, "Me", "Bob", false, true));
        assert_eq!(banners(&team), [Banner::Ask(1, AskBar::Waiting)]);
    }

    #[test]
    fn a_normal_profile_shows_no_banner_on_a_foreign_gateway() {
        let mut team = group("g", "Team", Rights::SEND);
        team.can_create = false;
        assert!(banners(&team).is_empty());
    }

    #[test]
    fn history_differs_shows_a_banner() {
        let mut team = group("g", "Team", Rights::SEND);
        team.history_differs = true;
        assert_eq!(banners(&team), [Banner::HistoryDiffers]);
    }

    #[test]
    fn a_problem_uses_its_description() {
        let mut alpha = chat("a", "Alpha");
        alpha.problem = Some(Problem::Quota);
        assert_eq!(
            banners(&alpha),
            [Banner::Problem("Service quota reached")]
        );
    }

    #[test]
    fn a_direct_chat_shows_its_verification_and_setup() {
        let mut alpha = chat("a", "Alpha");
        alpha.verification = Verification::Unverified;
        assert_eq!(banners(&alpha), [Banner::Unverified]);
        alpha.verification = Verification::KeyChanged;
        assert_eq!(banners(&alpha), [Banner::KeyChanged]);
        let mut bob = chat("b", "Bob");
        bob.setup = Setup::Pending;
        bob.verification = Verification::Unverified;
        assert_eq!(banners(&bob), [Banner::SetupPending]);
    }

    #[test]
    fn a_pending_group_waits_for_approval() {
        let mut team = crate::model::fixtures::group("g", "Team", 0);
        team.setup = Setup::Pending;
        assert_eq!(banners(&team), [Banner::WaitingForApproval]);
        assert_eq!(
            Banner::WaitingForApproval.text(),
            "Waiting to join; a link needs approval by an owner or admin"
        );
    }

    #[test]
    fn a_waiting_join_shows_its_request_code_and_a_refusal() {
        let mut team = crate::model::fixtures::group("g", "Team", 0);
        team.setup = Setup::Pending;
        team.request_code = Some([3; 12]);
        assert_eq!(
            banners(&team),
            [Banner::WaitingForApproval, Banner::RequestCode([3; 12])]
        );
        assert_eq!(
            Banner::RequestCode([3; 12]).text(),
            "Your request code:"
        );
        team.problem = Some(Problem::RequestRefused);
        assert_eq!(
            banners(&team)[0],
            Banner::Problem("Your request to join was refused")
        );
    }
}
