//! The members of a group, the info sections that the own rights
//! allow, and the menu of a member.
use im_app::text::{clean_text, member_hint};
use im_core::client::{ChatView, MemberView};
use im_core::group::{MemberId, Rights, Role};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberRow {
    pub id: MemberId,
    /// The alias, else the local name.
    pub title: String,
    /// The own name that the member set, as a grey hint.
    pub hint: Option<String>,
    pub role: Role,
    pub verified: bool,
    pub own: bool,
    pub has_alias: bool,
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
            Some("(you)".to_owned())
        } else {
            member_hint(member.own_name.as_deref(), member.name_clash)
        },
        role: member.role,
        verified: member.verified,
        own: member.own,
        has_alias: member.alias.is_some(),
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
        assert_eq!(row.hint.as_deref(), Some("(Bob!)"));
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
            [Verify, SetAlias, More]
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
            [Verify, SetAlias, RemoveAlias, More]
        );
        assert_eq!(RemoveAlias.label(), "Remove Alias");
    }

    #[test]
    fn the_own_member_is_marked() {
        let chat = team(super::Role::Owner, Rights::ALL);
        let rows = member_rows(&chat);
        assert_eq!(rows[0].hint.as_deref(), Some("(you)"));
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
}
