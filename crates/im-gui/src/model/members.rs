//! The members of a group, the info sections that the own rights
//! allow, and the menu of a member.
use im_app::text::{clean_text, own_name_beside};
use im_core::client::{ChatView, MemberView};
use im_core::group::{MemberId, Rights, Role};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberRow {
    pub id: MemberId,
    /// The alias, else the local name.
    pub title: String,
    /// The own name that the member set, as a grey hint.
    pub hint: Option<NameHint>,
    pub role: Role,
    pub verified: bool,
    pub own: bool,
    pub has_alias: bool,
    /// The member named `access-v1`.
    pub access: bool,
}

/// The text after a shown name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameHint {
    /// The person of this device.
    You,
    /// The own name that the member chose. It is a claim: the view must
    /// keep it apart from the shown name. `clash`: another member uses
    /// the same one.
    Own { name: String, clash: bool },
}

pub fn own_hint(
    shown: &str,
    own: Option<&str>,
    clash: bool,
) -> Option<NameHint> {
    own_name_beside(shown, own, clash)
        .map(|own| NameHint::Own { name: clean_text(own), clash })
}

fn rank(role: Role) -> u8 {
    match role {
        Role::Owner => 0,
        Role::Admin => 1,
        Role::Member => 2,
        Role::Reader => 3,
    }
}

pub fn row(member: &MemberView) -> MemberRow {
    let title = member.alias.as_deref().unwrap_or(&member.name);
    MemberRow {
        id: member.id.clone(),
        title: clean_text(title),
        hint: if member.own {
            Some(NameHint::You)
        } else {
            own_hint(title, member.own_name.as_deref(), member.name_clash)
        },
        role: member.role,
        verified: member.verified,
        own: member.own,
        has_alias: member.alias.is_some(),
        access: member.access,
    }
}

/// The own member first, then by role, then by title.
pub fn member_rows(chat: &ChatView) -> Vec<MemberRow> {
    let mut rows: Vec<MemberRow> = chat.members.iter().map(row).collect();
    rows.sort_by(|a, b| {
        (!a.own, rank(a.role), a.title.to_lowercase()).cmp(&(
            !b.own,
            rank(b.role),
            b.title.to_lowercase(),
        ))
    });
    rows
}

/// The sections of the group info that the own rights allow. Members,
/// my name, and leave show for each role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sections {
    pub invite: bool,
    /// The invite actions are off for lack of access: the view shows
    /// the no-access text in their place.
    pub no_access: bool,
    pub requests: bool,
    pub title: bool,
    pub admin_rights: bool,
}

pub fn sections(chat: &ChatView) -> Sections {
    let right = chat.rights.has(Rights::INVITE);
    // An invitation makes a log, so it needs access. A request in an
    // existing box is decided with no access.
    Sections {
        invite: right && chat.can_create,
        no_access: right && !chat.can_create,
        requests: right,
        title: chat.rights.has(Rights::EDIT),
        admin_rights: chat.role == Some(Role::Owner),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberAction {
    Verify,
    SetAlias,
    RemoveAlias,
    Role(Role),
    Remove,
    /// Asks the member for access to the server of the chat.
    AskAccess,
    /// Gives the member access on a server of this person.
    OfferAccess,
    /// Opens the member sheet; only the feed menu has it.
    More,
}

impl MemberAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verify => "Verify",
            Self::SetAlias => "Set Alias",
            Self::RemoveAlias => "Remove Alias",
            Self::Role(Role::Owner) => "Make Owner",
            Self::Role(Role::Admin) => "Make Admin",
            Self::Role(Role::Member) => "Make Member",
            Self::Role(Role::Reader) => "Make Reader",
            Self::Remove => "Remove",
            Self::AskAccess => "Ask for access",
            Self::OfferAccess => "Invite to my server",
            Self::More => "More…",
        }
    }
}

pub fn role_label(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
        Role::Reader => "reader",
    }
}

/// The menu of a member. The own member has none: the own name is in
/// "my name", and nothing else applies to it.
pub fn member_menu(chat: &ChatView, row: &MemberRow) -> Vec<MemberAction> {
    if row.own {
        return Vec::new();
    }
    let mut items = vec![MemberAction::Verify, MemberAction::SetAlias];
    if row.has_alias {
        items.push(MemberAction::RemoveAlias);
    }
    // A person with no access on the server of the chat asks; a person
    // with access can give it. One ask is open in a chat at most.
    if chat.can_create {
        items.push(MemberAction::OfferAccess);
    } else if !chat
        .asks
        .iter()
        .any(|ask| !ask.offer && ask.mine && ask.end.is_none())
    {
        items.push(MemberAction::AskAccess);
    }
    if chat.rights.has(Rights::GRANT) {
        let roles = [Role::Owner, Role::Admin, Role::Member, Role::Reader];
        // giving the owner role is a transfer: only the owner can, and
        // the owner becomes an admin.
        let owner = chat.role == Some(Role::Owner);
        items.extend(
            roles
                .into_iter()
                .filter(|role| *role != row.role)
                .filter(|role| owner || *role != Role::Owner)
                .map(MemberAction::Role),
        );
    }
    if chat.rights.has(Rights::REMOVE) {
        items.push(MemberAction::Remove);
    }
    items.push(MemberAction::More);
    items
}

/// The invitation balance of the gateway of a chat, as the last read
/// of the worker showed it.
pub fn chat_balance(
    gateways: &[im_core::client::GatewayView],
    chat: &ChatView,
) -> Option<(u32, u64)> {
    gateways
        .iter()
        .find(|gateway| gateway.name == chat.gateway)
        .and_then(|gateway| gateway.invite_balance)
}

/// Whether the gateway of the chat holds a registration of this
/// profile. An unknown gateway counts as registered, so that nothing
/// is blocked by a missing row.
pub fn chat_registered(
    gateways: &[im_core::client::GatewayView],
    chat: &ChatView,
) -> bool {
    registered_on(gateways, &chat.gateway)
}

fn registered_on(
    gateways: &[im_core::client::GatewayView],
    name: &str,
) -> bool {
    gateways
        .iter()
        .find(|gateway| gateway.name == name)
        .is_none_or(|gateway| gateway.registered)
}

/// " on SERVER" only when there is one eligible creation server.
pub fn on_server(gateways: &[im_core::client::GatewayView]) -> String {
    im_app::text::only_creation_server(gateways)
        .map(|name| format!(" on {name}"))
        .unwrap_or_default()
}

/// The label of the "Contact code" choice of the New menu.
pub fn contact_label(gateways: &[im_core::client::GatewayView]) -> String {
    format!("Contact code (the chat only){}", on_server(gateways))
}

/// The "Invitation with access" choice of the New menu: on with its
/// label, or off with the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessInvitation {
    On(String),
    Off(String, String),
}

/// The state of the "Invitation with access" choice. The invitation
/// is made on the only eligible server. It needs a registration there (the
/// rule of `chat_registered`) and an invitation left. In the delay of
/// an invited person, or at 0, the choice is off. An unknown balance
/// blocks nothing: the core checks again.
pub fn access_invitation(
    gateways: &[im_core::client::GatewayView],
) -> AccessInvitation {
    use im_core::client::AccessProblem;
    const LABEL: &str = "Invitation with access";
    let eligible: Vec<_> =
        gateways.iter().filter(|g| g.can_create).collect();
    if eligible.len() > 1 {
        if eligible.iter().any(|g| {
            g.registered
                && g.invite_balance.is_some_and(|(left, _)| left > 0)
        }) {
            return AccessInvitation::On(LABEL.into());
        }
        let reason = if eligible.iter().any(|g| g.registered) {
            "No server has invitations available now"
        } else {
            AccessProblem::NoRegistration.description()
        };
        return AccessInvitation::Off(LABEL.into(), reason.into());
    }
    if let Some(server) = eligible.first() {
        if !server.registered {
            return AccessInvitation::Off(
                format!("{LABEL}{}", on_server(gateways)),
                AccessProblem::NoRegistration.description().to_owned(),
            );
        }
        if let Some((0, next_at)) = server.invite_balance {
            let day = im_app::time::day(next_at);
            let reason = if server.invite_delayed && next_at > 0 {
                format!("A new member can invite from {day}")
            } else if next_at > 0 {
                format!(
                    "{}; the next one comes on {day}",
                    AccessProblem::NoBudget.description()
                )
            } else {
                AccessProblem::NoBudget.description().to_owned()
            };
            return AccessInvitation::Off(
                format!("{LABEL}{}", on_server(gateways)),
                reason,
            );
        }
        let Some((left, _)) = server.invite_balance else {
            // the worker reads the balance after the profile opens; until
            // then the item waits, so that it does not go on and then off.
            return AccessInvitation::Off(
                format!("{LABEL}{}", on_server(gateways)),
                "Checking the invitations left…".to_owned(),
            );
        };
        return AccessInvitation::On(format!(
            "{LABEL} (uses 1 of {left}){}",
            on_server(gateways)
        ));
    }
    AccessInvitation::On(format!(
        "{LABEL} (uses 1){}",
        on_server(gateways)
    ))
}

/// The reason why the Accept button of an ask is off: an ask to this
/// person needs an invitation, and a profile with no registration has
/// none. An offer to this person needs nothing of the kind.
pub fn ask_block(asked: bool, registered: bool) -> Option<&'static str> {
    (asked && !registered).then(|| {
        im_core::client::AccessProblem::NoRegistration.description()
    })
}

/// The reason why an access item is off: the member's app is too old,
/// or (for an offer) no invitation is left. None for each other item
/// and for an item that works.
pub fn access_block(
    row: &MemberRow,
    action: MemberAction,
    balance: Option<(u32, u64)>,
    registered: bool,
) -> Option<&'static str> {
    block(row.access, action, balance, registered)
}

/// The access item for the other person of a direct chat, with the
/// reason when it is off. None when the chat has no such person or an
/// own ask is open already.
pub fn direct_access(
    chat: &ChatView,
    balance: Option<(u32, u64)>,
    registered: bool,
) -> Option<(MemberAction, Option<&'static str>)> {
    let peer = chat.peer_access.as_ref()?;
    let action = if chat.can_create {
        MemberAction::OfferAccess
    } else if chat
        .asks
        .iter()
        .any(|ask| !ask.offer && ask.mine && ask.end.is_none())
    {
        return None;
    } else {
        MemberAction::AskAccess
    };
    Some((action, block(peer.access, action, balance, registered)))
}

fn block(
    access: bool,
    action: MemberAction,
    balance: Option<(u32, u64)>,
    registered: bool,
) -> Option<&'static str> {
    use im_core::client::AccessProblem;
    match action {
        MemberAction::OfferAccess if !registered => {
            Some(AccessProblem::NoRegistration.description())
        }
        MemberAction::AskAccess | MemberAction::OfferAccess if !access => {
            Some(AccessProblem::OldPeer.description())
        }
        MemberAction::OfferAccess if matches!(balance, Some((0, _))) => {
            Some(AccessProblem::NoBudget.description())
        }
        _ => None,
    }
}

/// The current member with the ID of a sender, not the own member. A
/// former member gives `None`, so that a menu never opens on another
/// member with the same shown name.
pub fn sender_member<'a>(
    chat: &'a ChatView,
    sender: &MemberId,
) -> Option<&'a MemberView> {
    chat.members.iter().find(|m| &m.id == sender && !m.own)
}

/// The header lines of a member menu and sheet: the local name, the own
/// name (with `!` on a clash), and the alias.
pub fn member_header(member: &MemberView) -> Vec<String> {
    let mut lines = vec![clean_text(&member.name)];
    if let Some(own) = &member.own_name {
        let mark = if member.name_clash { "!" } else { "" };
        lines.push(format!("own name: {}{mark}", clean_text(own)));
    }
    if let Some(alias) = &member.alias {
        lines.push(format!("alias: {}", clean_text(alias)));
    }
    lines
}

/// One row of the request list in the group info: the shown name, the
/// note, and the request code that the joiner sees too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestRow {
    pub name: String,
    pub note: Option<String>,
    pub code: String,
}

pub fn request_rows(chat: &ChatView) -> Vec<RequestRow> {
    chat.requests
        .iter()
        .map(|request| RequestRow {
            name: clean_text(&request.name),
            note: request
                .note
                .as_deref()
                .map(|note| format!("note: {}", clean_text(note))),
            code: format!(
                "code: {}",
                im_app::text::request_symbols(&request.code)
            ),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::group;
    use im_wire::Fixed;

    fn member(n: u8, name: &str, role: Role, own: bool) -> MemberView {
        MemberView {
            id: MemberId(Fixed([n; 32])),
            name: name.into(),
            own_name: None,
            alias: None,
            name_clash: false,
            role,
            verified: false,
            own,
            code: String::new(),
            devices: 1,
            access: true,
        }
    }

    fn team(role: Role, rights: u8) -> ChatView {
        let mut chat = group("g", "Team", rights);
        chat.role = Some(role);
        chat.members = vec![
            member(2, "zed", Role::Member, false),
            member(3, "amy", Role::Admin, false),
            member(1, "me", role, true),
            member(4, "rob", Role::Reader, false),
        ];
        chat
    }

    #[test]
    fn a_second_server_with_the_same_name_uses_its_own_registration() {
        let mut first = gateway(false, None);
        first.id = 1;
        first.can_create = false;
        first.endpoint = "host.test:7443".into();
        let mut second = gateway(true, Some((3, 0)));
        second.id = 7;
        second.self_group = false;
        second.endpoint = "host.test:8443".into();
        assert!(matches!(
            access_invitation(&[first, second]),
            AccessInvitation::On(_)
        ));
    }

    #[test]
    fn a_request_row_has_the_note_and_the_code() {
        let mut chat = team(Role::Owner, Rights::ALL);
        let mut ann = crate::model::fixtures::request("ann");
        ann.note = Some("from work".into());
        chat.requests = vec![ann, crate::model::fixtures::request("bob")];
        let rows = request_rows(&chat);
        assert_eq!(rows[0].name, "ann");
        assert_eq!(rows[0].note.as_deref(), Some("note: from work"));
        assert!(rows[0].code.starts_with("code: "));
        assert_eq!(rows[1].note, None);
    }

    #[test]
    fn a_reader_sees_only_members_and_leave() {
        let shown = sections(&team(Role::Reader, 0));
        assert_eq!(
            shown,
            Sections {
                invite: false,
                no_access: false,
                requests: false,
                title: false,
                admin_rights: false
            }
        );
    }

    #[test]
    fn a_chat_with_no_access_has_no_invite_action() {
        let mut chat = team(Role::Owner, Rights::ALL);
        chat.can_create = false;
        let shown = sections(&chat);
        assert!(!shown.invite && shown.no_access);
        // Approvals in an existing box still work.
        assert!(shown.requests && shown.title && shown.admin_rights);
        let mut reader = team(Role::Reader, 0);
        reader.can_create = false;
        assert!(!sections(&reader).no_access);
    }

    #[test]
    fn an_owner_sees_each_section() {
        let shown = sections(&team(Role::Owner, Rights::ALL));
        assert!(shown.invite && shown.requests && shown.title);
        assert!(shown.admin_rights);
    }

    #[test]
    fn an_admin_with_invite_sees_invites_but_not_admin_rights() {
        let rights = Rights::SEND | Rights::INVITE;
        let shown = sections(&team(Role::Admin, rights));
        assert!(shown.invite && shown.requests);
        assert!(!shown.title && !shown.admin_rights);
    }

    #[test]
    fn a_member_row_uses_the_alias_and_the_hint() {
        let mut chat = team(Role::Owner, Rights::ALL);
        let bob = &mut chat.members[0];
        bob.alias = Some("Bo".into());
        bob.name = "koala-giraffe".into();
        bob.own_name = Some("Bob".into());
        bob.name_clash = true;
        let rows = member_rows(&chat);
        let row =
            rows.iter().find(|r| r.id == chat.members[0].id).unwrap();
        assert_eq!(row.title, "Bo");
        assert_eq!(row.hint, super::own_hint("Bo", Some("Bob"), true));
    }

    #[test]
    fn a_member_row_cleans_its_names() {
        let mut chat = team(Role::Owner, Rights::ALL);
        chat.members[0].alias = Some("B\u{202e}o".into());
        let rows = member_rows(&chat);
        assert!(rows.iter().any(|r| r.title == "B o"));
    }

    #[test]
    fn the_own_member_comes_first_and_has_no_menu() {
        let chat = team(Role::Owner, Rights::ALL);
        let rows = member_rows(&chat);
        let titles: Vec<&str> =
            rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["me", "amy", "zed", "rob"]);
        assert!(rows[0].own);
        assert!(member_menu(&chat, &rows[0]).is_empty());
    }

    #[test]
    fn the_menu_follows_the_rights() {
        use MemberAction::*;
        let chat = team(super::Role::Owner, Rights::ALL);
        let rows = member_rows(&chat);
        let amy = &rows[1];
        assert_eq!(
            member_menu(&chat, amy),
            [
                Verify,
                SetAlias,
                OfferAccess,
                Role(super::Role::Owner),
                Role(super::Role::Member),
                Role(super::Role::Reader),
                Remove,
                More
            ]
        );
        let plain = team(super::Role::Member, Rights::SEND);
        let rows = member_rows(&plain);
        assert_eq!(
            member_menu(&plain, &rows[1]),
            [Verify, SetAlias, OfferAccess, More]
        );
        assert_eq!(
            MemberAction::Role(super::Role::Admin).label(),
            "Make Admin"
        );
        assert_eq!(role_label(super::Role::Reader), "reader");
    }

    #[test]
    fn a_member_with_an_alias_can_lose_it() {
        use MemberAction::*;
        let mut chat = team(super::Role::Member, Rights::SEND);
        chat.members[0].alias = Some("Zee".into());
        let rows = member_rows(&chat);
        let zed = rows.iter().find(|r| r.title == "Zee").unwrap();
        assert_eq!(
            member_menu(&chat, zed),
            [Verify, SetAlias, RemoveAlias, OfferAccess, More]
        );
        assert_eq!(RemoveAlias.label(), "Remove Alias");
    }

    #[test]
    fn the_member_menu_offers_access_with_a_budget() {
        use MemberAction::*;
        let mut chat = team(super::Role::Member, Rights::SEND);
        let rows = member_rows(&chat);
        let zed = rows.iter().find(|r| r.title == "zed").unwrap();
        // a person with access can give it, and a person with no access
        // asks
        assert!(member_menu(&chat, zed).contains(&OfferAccess));
        assert!(!member_menu(&chat, zed).contains(&AskAccess));
        assert_eq!(OfferAccess.label(), "Invite to my server");
        assert_eq!(AskAccess.label(), "Ask for access");
        assert_eq!(
            access_block(zed, OfferAccess, Some((2, 0)), true),
            None
        );
        assert_eq!(access_block(zed, OfferAccess, None, true), None);
        // no invitation left: the item is off with the reason
        assert_eq!(
            access_block(zed, OfferAccess, Some((0, 99)), true),
            Some("You have no invitations left on this server now")
        );
        chat.can_create = false;
        assert!(member_menu(&chat, zed).contains(&AskAccess));
        assert!(!member_menu(&chat, zed).contains(&OfferAccess));
        // the budget does not stop an ask
        assert_eq!(
            access_block(zed, AskAccess, Some((0, 99)), true),
            None
        );
    }

    #[test]
    fn a_peer_with_no_access_v1_has_the_access_items_off() {
        use MemberAction::*;
        let mut chat = team(super::Role::Member, Rights::SEND);
        chat.members[0].access = false;
        let rows = member_rows(&chat);
        let zed = rows.iter().find(|r| r.title == "zed").unwrap();
        let reason = Some("This member's app cannot give access yet");
        assert_eq!(
            access_block(zed, OfferAccess, Some((2, 0)), true),
            reason
        );
        assert_eq!(access_block(zed, AskAccess, None, true), reason);
        assert_eq!(access_block(zed, Verify, None, true), None);
    }

    #[test]
    fn an_open_own_ask_hides_the_ask_item() {
        let mut chat = team(super::Role::Member, Rights::SEND);
        chat.can_create = false;
        let rows = member_rows(&chat);
        let zed = rows.iter().find(|r| r.title == "zed").unwrap();
        chat.asks = vec![im_core::client::AskView {
            id: Fixed([1; 32]),
            from: chat.members[2].id.clone(),
            to: chat.members[0].id.clone(),
            from_name: "me".into(),
            to_name: "zed".into(),
            pin: None,
            end: None,
            mine: true,
            offer: false,
            made_at: 1,
        }];
        assert!(
            !member_menu(&chat, zed).contains(&MemberAction::AskAccess)
        );
    }

    #[test]
    fn a_direct_chat_offers_or_asks_for_access_with_its_peer() {
        use im_core::client::PeerAccess;
        let mut chat = crate::model::fixtures::chat("d", "Ann");
        // no peer yet: no item
        assert_eq!(direct_access(&chat, None, true), None);
        chat.peer_access = Some(PeerAccess {
            id: MemberId(Fixed([9; 32])),
            access: true,
        });
        assert_eq!(
            direct_access(&chat, Some((2, 0)), true),
            Some((MemberAction::OfferAccess, None))
        );
        assert_eq!(
            direct_access(&chat, Some((0, 5)), true),
            Some((
                MemberAction::OfferAccess,
                Some("You have no invitations left on this server now")
            ))
        );
        chat.can_create = false;
        assert_eq!(
            direct_access(&chat, None, true),
            Some((MemberAction::AskAccess, None))
        );
        chat.peer_access.as_mut().unwrap().access = false;
        assert_eq!(
            direct_access(&chat, None, true),
            Some((
                MemberAction::AskAccess,
                Some("This member's app cannot give access yet")
            ))
        );
    }

    #[test]
    fn the_own_member_is_marked() {
        let chat = team(super::Role::Owner, Rights::ALL);
        let rows = member_rows(&chat);
        assert_eq!(rows[0].hint, Some(super::NameHint::You));
    }

    #[test]
    fn only_the_owner_sees_make_owner() {
        use MemberAction::*;
        let admin = team(super::Role::Admin, Rights::ALL);
        let rows = member_rows(&admin);
        let zed = rows.iter().find(|r| r.title == "zed").unwrap();
        assert!(
            !member_menu(&admin, zed).contains(&Role(super::Role::Owner))
        );
        let owner = team(super::Role::Owner, Rights::ALL);
        let rows = member_rows(&owner);
        let zed = rows.iter().find(|r| r.title == "zed").unwrap();
        assert!(
            member_menu(&owner, zed).contains(&Role(super::Role::Owner))
        );
    }

    #[test]
    fn a_sender_id_finds_its_member() {
        let chat = team(Role::Owner, Rights::ALL);
        let zed = &chat.members[0];
        let found = sender_member(&chat, &zed.id).map(|m| m.name.as_str());
        assert_eq!(found, Some("zed"));
    }

    #[test]
    fn the_same_shown_name_finds_the_right_member() {
        let mut chat = team(Role::Owner, Rights::ALL);
        chat.members[1].alias = Some("zed".into());
        let amy = chat.members[1].id.clone();
        let found = sender_member(&chat, &amy).map(|m| m.name.as_str());
        assert_eq!(found, Some("amy"));
    }

    #[test]
    fn a_former_member_is_not_found() {
        let chat = team(Role::Owner, Rights::ALL);
        let gone = member(9, "zed", Role::Member, false);
        assert!(sender_member(&chat, &gone.id).is_none());
    }

    #[test]
    fn the_own_member_is_not_found() {
        let chat = team(Role::Owner, Rights::ALL);
        let me = chat.members.iter().find(|m| m.own).unwrap();
        assert!(sender_member(&chat, &me.id).is_none());
    }

    #[test]
    fn the_header_has_names_and_alias() {
        let mut bob = member(5, "koala", Role::Member, false);
        assert_eq!(member_header(&bob), ["koala"]);
        bob.own_name = Some("Bob".into());
        bob.name_clash = true;
        bob.alias = Some("Bo".into());
        assert_eq!(
            member_header(&bob),
            ["koala", "own name: Bob!", "alias: Bo"]
        );
    }

    #[test]
    fn more_is_the_last_item() {
        let chat = team(Role::Owner, Rights::ALL);
        let zed = member_rows(&chat)
            .into_iter()
            .find(|r| r.title == "zed")
            .unwrap();
        let items = member_menu(&chat, &zed);
        assert_eq!(items.last(), Some(&MemberAction::More));
        assert_eq!(MemberAction::More.label(), "More…");
        let me = member_rows(&chat).into_iter().find(|r| r.own).unwrap();
        assert!(member_menu(&chat, &me).is_empty());
    }

    #[test]
    fn an_unregistered_profile_cannot_invite_or_accept_an_ask() {
        let text = "Invitations need a registration on this server; \
                    redeem a voucher";
        use MemberAction::*;
        let chat = team(super::Role::Member, Rights::SEND);
        let rows = member_rows(&chat);
        let zed = rows.iter().find(|r| r.title == "zed").unwrap();
        assert_eq!(
            access_block(zed, OfferAccess, Some((2, 0)), false),
            Some(text)
        );
        assert_eq!(access_block(zed, AskAccess, None, false), None);
        assert_eq!(ask_block(true, false), Some(text));
        assert_eq!(ask_block(true, true), None);
        // an offer to this person needs no registration
        assert_eq!(ask_block(false, false), None);
    }

    fn gateway(
        registered: bool,
        balance: Option<(u32, u64)>,
    ) -> im_core::client::GatewayView {
        im_core::client::GatewayView {
            confirmed: true,
            key: im_core::client::ServerKey([0; 32]),
            alias: None,
            remove_problem: None,
            id: 0,
            name: "home".into(),
            endpoint: String::new(),
            registered,
            can_create: true,
            chat_tokens: 0,
            problem: None,
            halted: None,
            halted_chat: None,
            invite_balance: balance,
            invite_delayed: false,
            self_group: true,
        }
    }

    #[test]
    fn the_off_reason_names_the_delay() {
        use super::{access_invitation, AccessInvitation::*};
        let mut home = gateway(true, Some((0, 1_800_000_000)));
        home.invite_delayed = true;
        let Off(_, text) = access_invitation(&[home]) else {
            panic!("the choice is on in the delay");
        };
        let day = im_app::time::day(1_800_000_000);
        assert_eq!(text, format!("A new member can invite from {day}"));
    }

    #[test]
    fn the_access_choice_is_off_at_zero_balance() {
        use super::{access_invitation, AccessInvitation::*};
        let reason = "You have no invitations left on this server now";
        assert_eq!(
            access_invitation(&[gateway(true, Some((0, 0)))]),
            Off("Invitation with access on home".into(), reason.into())
        );
        // in the delay the reason names the day of the next one
        let Off(_, text) =
            access_invitation(&[gateway(true, Some((0, 1_800_000_000)))])
        else {
            panic!("the choice is on in the delay");
        };
        assert!(text.starts_with(reason));
        assert!(text.contains("the next one comes on 20"), "{text}");
        // a balance leaves it on
        assert_eq!(
            access_invitation(&[gateway(true, Some((3, 0)))]),
            On("Invitation with access (uses 1 of 3) on home".into())
        );
        // before the first read of the balance the item waits
        assert_eq!(
            access_invitation(&[gateway(true, None)]),
            Off(
                "Invitation with access on home".into(),
                "Checking the invitations left…".into()
            )
        );
        assert_eq!(
            access_invitation(&[]),
            On("Invitation with access (uses 1)".into())
        );
    }

    #[test]
    fn the_new_menu_names_the_server() {
        use super::{contact_label, on_server};
        let gateways = [gateway(true, Some((3, 0)))];
        assert_eq!(on_server(&gateways), " on home");
        assert_eq!(
            contact_label(&gateways),
            "Contact code (the chat only) on home"
        );
        assert_eq!(on_server(&[]), "");
        assert_eq!(contact_label(&[]), "Contact code (the chat only)");
    }

    #[test]
    fn the_access_choice_is_off_with_no_registration() {
        use super::{access_invitation, AccessInvitation::*};
        assert_eq!(
            access_invitation(&[gateway(false, Some((3, 0)))]),
            Off(
                "Invitation with access on home".into(),
                "Invitations need a registration on this server; \
                 redeem a voucher"
                    .into()
            )
        );
    }
}
