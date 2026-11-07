//! Own names, aliases, and group titles. An own name is in the own leaf
//! of a group; an alias stays in this vault.

use super::group::{group_chat, start_commit, GroupProblem};
use super::state::*;
use super::{ChatId, Client};
use crate::chat_crypto::Plan;
use crate::group::extension::valid_own_name;
use crate::group::{valid_title, MemberId, Rights};
use anyhow::{ensure, Result};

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

/// The name that the client shows: the alias, else the local name.
pub(super) fn shown(chat: &Chat, member: &MemberId) -> String {
    alias(chat, member).map_or_else(|| chat.name_of(member), str::to_owned)
}

/// True when another member of the group uses the same own name.
pub(super) fn clash(chat: &Chat, member: &MemberId) -> bool {
    own_name(chat, member).is_some_and(|name| {
        chat.own_names
            .iter()
            .any(|(other, value)| other != member && value == name)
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
            if current.as_deref() == name {
                return Ok(links);
            }
            let plan = Plan {
                adds: Vec::new(),
                removes: Vec::new(),
                state: None,
                own_name: Some(name.map(str::to_owned)),
            };
            start_commit(conn, chat, plan, Vec::new(), Vec::new(), true)?;
            state.save(conn)?;
            Ok(links)
        })
    }

    /// Sets or removes a local alias. It never leaves this device.
    pub fn set_alias(
        &mut self,
        id: ChatId,
        member: &MemberId,
        alias: Option<&str>,
    ) -> Result<()> {
        if let Some(alias) = alias {
            ensure!(valid_own_name(alias), "invalid name");
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, &id)?;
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
