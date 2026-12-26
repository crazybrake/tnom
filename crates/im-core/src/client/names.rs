//! Own names, aliases, and group titles. An own name is in the own leaf
//! of a group; an alias stays in this vault.

use super::group::{group_chat, ready_group, start_commit, GroupProblem};
use super::own_data;
use super::state::*;
use super::{unsafe_display_char, ChatId, Client};
use crate::chat_crypto::Plan;
use crate::group::extension::valid_own_name;
use crate::group::{valid_title, GroupKind, MemberId, Rights, Role};
use anyhow::{ensure, Result};

/// Refresh derived hints when a profile written by an old reader opens.
pub(super) fn refresh_cached_names(
    conn: &rusqlite::Connection,
    state: &mut State,
) -> Result<()> {
    if conn.is_readonly("main")? {
        return Ok(());
    }
    let mut changed = false;
    for chat in &mut state.chats {
        if !matches!(chat.stage, Stage::Ready) {
            continue;
        }
        let Some(gid) = chat.group.as_deref() else { continue };
        let Ok(names) = crate::chat_crypto::own_names(conn, gid) else {
            continue;
        };
        if names != chat.own_names {
            chat.own_names = names;
            changed = true;
        }
    }
    if changed {
        state.save(conn)?;
    }
    Ok(())
}

/// The own name that a member set in this group.
pub(super) fn own_name<'a>(
    chat: &'a Chat,
    member: &MemberId,
) -> Option<&'a str> {
    chat.own_names
        .iter()
        .find(|(known, _)| known == member)
        .map(|(_, name)| name.as_str())
}

pub(super) fn alias<'a>(
    chat: &'a Chat,
    member: &MemberId,
) -> Option<&'a str> {
    chat.aliases
        .iter()
        .find(|(known, _)| known == member)
        .map(|(_, name)| name.as_str())
}

/// The name that the client shows: the alias, else the local name. The
/// peer of a direct chat has the name of the chat, as in its header.
pub(super) fn shown(chat: &Chat, member: &MemberId) -> String {
    if chat.kind == GroupKind::Direct && chat.peer.as_ref() == Some(member)
    {
        return chat.label.clone().unwrap_or_else(|| unnamed(member));
    }
    alias(chat, member).map_or_else(|| chat.name_of(member), str::to_owned)
}

/// The text of a system line. The own member is "You"; a title loses
/// each character that could change how nearby text shows.
/// The moved line while the older messages come from `device`.
pub(super) fn coming_line(device: &str) -> String {
    format!("Older messages are coming from {device}")
}

pub(super) fn event_line(chat: &Chat, event: &GroupEvent) -> String {
    line(event, |member| {
        (*member != chat.own).then(|| shown(chat, member))
    })
}

fn line(
    event: &GroupEvent,
    name: impl Fn(&MemberId) -> Option<String>,
) -> String {
    let who = |member: &MemberId| {
        name(member).map_or(("You".to_owned(), true), |n| (n, false))
    };
    match event {
        GroupEvent::Joined(member) => format!("{} joined", who(member).0),
        GroupEvent::Left(member) => format!("{} left", who(member).0),
        GroupEvent::Removed(member) => {
            let (name, own) = who(member);
            let verb = if own { "were" } else { "was" };
            format!("{name} {verb} removed")
        }
        GroupEvent::Role(member, role) => {
            let (name, own) = who(member);
            let verb = if own { "are" } else { "is" };
            let role = match role {
                Role::Owner => "owner",
                Role::Admin => "admin",
                Role::Member => "member",
                Role::Reader => "reader",
            };
            format!("{name} {verb} now {role}")
        }
        GroupEvent::Title(title) => {
            let clean: String = title
                .chars()
                .map(|c| if unsafe_display_char(c) { ' ' } else { c })
                .collect();
            format!("title changed to {clean}")
        }
        GroupEvent::AdminRights => "admin rights changed".to_owned(),
        GroupEvent::PeerLeft => {
            "The other person left the chat".to_owned()
        }
        GroupEvent::Newer { sender } => format!(
            "{} sent a message from a newer version; update the app",
            who(sender).0
        ),
        GroupEvent::Device { root, added } => {
            let (name, own) = who(root);
            match (own, added) {
                (true, true) => "you have a new device".to_owned(),
                (true, false) => "you removed a device".to_owned(),
                (false, true) => format!("{name} has a new device"),
                (false, false) => format!("{name} removed a device"),
            }
        }
        GroupEvent::Returned { root } => format!(
            "{} came back with a recovery key. \
             The old devices are removed",
            who(root).0
        ),
        GroupEvent::CameBack => "Messages between the last backup and \
             your return are not here"
            .to_owned(),
        GroupEvent::MovedHere => {
            "Earlier messages are on your other devices".to_owned()
        }
        GroupEvent::MoveFailed => {
            "Older messages could not be moved".to_owned()
        }
        GroupEvent::Access { server, invite_from } => {
            let server: String = server
                .chars()
                .map(|c| if unsafe_display_char(c) { ' ' } else { c })
                .collect();
            match invite_from {
                Some(at) => format!(
                    "You have access to {server} now. You can invite from {}.",
                    crate::time::day(*at)
                ),
                None => format!("You have access to {server} now."),
            }
        }
    }
}

/// True when another member of the group uses the same own name.
pub(super) fn clash(chat: &Chat, member: &MemberId) -> bool {
    own_name(chat, member).is_some_and(|name| {
        chat.own_names
            .iter()
            .any(|(other, value)| other != member && value == name)
    })
}

/// The title of a group, also one that waits in an own commit.
pub(super) fn title(chat: &Chat) -> Option<String> {
    let group = chat.group_state.as_ref()?;
    (group.kind == GroupKind::Group).then(|| {
        chat.pending_commit
            .as_ref()
            .and_then(|pending| pending.title.as_ref())
            .unwrap_or(&group.title)
            .clone()
    })
}

/// Starts the commit of an own name; `user` when the person asked for
/// it now.
pub(super) fn start_rename(
    conn: &rusqlite::Connection,
    chat: &mut Chat,
    name: Option<&str>,
    user: bool,
) -> Result<()> {
    let plan = Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: None,
        own_name: Some(name.map(str::to_owned)),
    };
    start_commit(conn, chat, plan, Vec::new(), Vec::new(), user)
}

/// The name of a direct chat with no label.
pub(super) fn unnamed(peer: &MemberId) -> String {
    format!("peer {}", hex::encode(&peer.0 .0[..4]))
}

/// The name of a chat in the list and in its header.
pub(super) fn shown_label(chat: &Chat) -> String {
    if chat.saved {
        return super::saved::SAVED_LABEL.to_owned();
    }
    chat.label.clone().or_else(|| title(chat)).unwrap_or_else(|| {
        chat.peer.as_ref().map_or_else(|| "new chat".to_owned(), unnamed)
    })
}

/// The person compared the code of the present peer.
pub(super) fn compared(chat: &Chat) -> bool {
    chat.verified.as_ref().is_some_and(|record| {
        Some(&record.peer) == chat.peer.as_ref() && record.own == chat.own
    })
}

fn label(chat: &Chat) -> String {
    chat.label.clone().unwrap_or_else(|| {
        chat.group_state
            .as_ref()
            .map_or_else(String::new, |group| group.title.clone())
    })
}

impl Client {
    /// Sets or removes the own name in a group. The result names the
    /// other own groups with the same own name, because the name links
    /// them for members of both.
    pub fn set_own_name(
        &mut self,
        id: ChatId,
        name: Option<&str>,
    ) -> Result<Vec<String>> {
        if let Some(name) = name {
            ensure!(valid_own_name(name), "invalid name");
        }
        self.rename_self(id, name)
    }

    /// Sets an own name with no check, as a modified client would.
    #[cfg(feature = "test-hooks")]
    pub fn set_own_name_unchecked(
        &mut self,
        id: ChatId,
        name: Option<&str>,
    ) -> Result<Vec<String>> {
        self.rename_self(id, name)
    }

    fn rename_self(
        &mut self,
        id: ChatId,
        name: Option<&str>,
    ) -> Result<Vec<String>> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, &id)?;
            let links: Vec<String> = name
                .map(|name| {
                    state
                        .chats
                        .iter()
                        .filter(|other| {
                            other.id != id
                                && own_name(other, &other.own)
                                    == Some(name)
                        })
                        .map(label)
                        .collect()
                })
                .unwrap_or_default();
            let chat = &mut state.chats[index];
            ensure!(chat.writable, GroupProblem::NotAllowed);
            ensure!(chat.pending_commit.is_none(), GroupProblem::Busy);
            ensure!(chat.rotation.is_none(), GroupProblem::Busy);
            let current = own_name(chat, &chat.own).map(str::to_owned);
            if current.as_deref() == name
                && crate::chat_crypto::own_name_legacy_matches(
                    conn,
                    chat.group.as_deref().ok_or_else(invalid)?,
                    name,
                )?
            {
                return Ok(links);
            }
            start_rename(conn, chat, name, true)?;
            state.save(conn)?;
            Ok(links)
        })
    }

    /// Sets or removes a local alias. It goes only to the own devices.
    pub fn set_alias(
        &mut self,
        id: ChatId,
        member: &MemberId,
        alias: Option<&str>,
    ) -> Result<()> {
        if let Some(alias) = alias {
            ensure!(valid_own_name(alias), "invalid name");
        }
        // An alias is local, so a lost chat takes it too.
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = ready_group(&state, &id)?;
            let chat = &mut state.chats[index];
            let known = chat
                .group_state
                .as_ref()
                .is_some_and(|group| group.roles.contains_key(member));
            ensure!(known, "member missing");
            chat.aliases.retain(|(known, _)| known != member);
            if let Some(alias) = alias {
                chat.aliases.push((member.clone(), alias.to_owned()));
            }
            let change = (member.clone(), alias.map(str::to_owned));
            own_data::queue(&mut state, index, |data| {
                data.aliases = vec![change];
            });
            state.save(conn)
        })
    }

    /// Sets the group title for all members. It needs `edit`.
    pub fn set_title(&mut self, id: ChatId, title: &str) -> Result<()> {
        ensure!(valid_title(title), "invalid title");
        self.change(&id, |chat, current| {
            let allowed = current.rights_of(&chat.own).has(Rights::EDIT);
            ensure!(allowed, GroupProblem::NotAllowed);
            let mut next = current.clone();
            next.title = title.to_owned();
            Ok((next, Vec::new()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::Fixed;

    fn member(byte: u8) -> MemberId {
        MemberId(Fixed([byte; 32]))
    }

    fn named(event: &GroupEvent) -> String {
        line(event, |m| (*m != member(0)).then(|| "ann".to_owned()))
    }

    #[test]
    fn a_title_line_is_clean() {
        let event = GroupEvent::Title("a\u{202e}b\u{7}c\u{2066}".into());
        let text = named(&event);
        assert_eq!(text, "title changed to a b c ");
        assert!(!text.chars().any(unsafe_display_char));
    }

    #[test]
    fn the_own_member_is_you() {
        assert_eq!(
            named(&GroupEvent::Role(member(0), Role::Admin)),
            "You are now admin"
        );
        assert_eq!(
            named(&GroupEvent::Role(member(1), Role::Owner)),
            "ann is now owner"
        );
        assert_eq!(named(&GroupEvent::Joined(member(0))), "You joined");
        assert_eq!(
            named(&GroupEvent::Removed(member(1))),
            "ann was removed"
        );
        assert_eq!(named(&GroupEvent::Left(member(1))), "ann left");
    }

    #[test]
    fn the_access_line_has_its_text() {
        let event = GroupEvent::Access {
            server: "gw.test".into(),
            invite_from: None,
        };
        assert_eq!(named(&event), "You have access to gw.test now.");
        let event = GroupEvent::Access {
            server: "gw.test".into(),
            invite_from: Some(1_700_000_000),
        };
        let day = crate::time::day(1_700_000_000);
        assert_eq!(
            named(&event),
            format!("You have access to gw.test now. You can invite from {day}.")
        );
    }

    #[test]
    fn the_return_line_has_its_text() {
        let back =
            |who| named(&GroupEvent::Returned { root: member(who) });
        let rest =
            "came back with a recovery key. The old devices are removed";
        assert_eq!(back(1), format!("ann {rest}"));
        assert_eq!(back(0), format!("You {rest}"));
    }

    #[test]
    fn the_coming_line_names_the_device() {
        assert_eq!(
            coming_line("Laptop"),
            "Older messages are coming from Laptop"
        );
    }

    #[test]
    fn the_failed_line_has_its_text() {
        assert_eq!(
            line(&GroupEvent::MoveFailed, |_| None),
            "Older messages could not be moved"
        );
    }

    #[test]
    fn the_moved_line_has_its_text() {
        assert_eq!(
            named(&GroupEvent::MovedHere),
            "Earlier messages are on your other devices"
        );
    }
}
