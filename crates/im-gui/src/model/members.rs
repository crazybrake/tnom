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

fn row(member: &MemberView) -> MemberRow {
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
    pub requests: bool,
    pub title: bool,
    pub admin_rights: bool,
}

pub fn sections(chat: &ChatView) -> Sections {
    let invite = chat.rights.has(Rights::INVITE);
    Sections {
        invite,
        requests: invite,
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
    items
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
                requests: false,
                title: false,
                admin_rights: false
            }
        );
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
                Remove
            ]
        );
        let plain = team(super::Role::Member, Rights::SEND);
        let rows = member_rows(&plain);
        assert_eq!(member_menu(&plain, &rows[1]), [Verify, SetAlias]);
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
            [Verify, SetAlias, RemoveAlias]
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
}
