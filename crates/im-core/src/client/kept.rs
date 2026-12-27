//! The chats that only a copy of the keys has. They do not live on this
//! device, so nothing else would bring their root keys and tokens into
//! the next copy (docs/storage.md, "the kept chats").

use super::key_copy::{
    copied_chats, is_lost, CopiedChat, CopiedServer, KeyCopy,
};
use super::state::{Chat, Stage, State};
use super::transfer::transferable;
use crate::backup::FileError;
use crate::chat_crypto::{keep_signer, root_signer};
use crate::group::{
    forget_signer, load_signer, GroupKind, LogRef, MemberId,
};
use anyhow::Result;
use im_wire::{Blob, Token};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// A chat for the next copies of the keys. Its root key is in the vault
/// as the one of a live chat. It has no `Debug`: it holds tokens.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Kept {
    pub gid: Blob,
    pub kind: GroupKind,
    pub root: MemberId,
    /// The profile can have no such server.
    pub server: CopiedServer,
    pub log: LogRef,
    pub manage: Option<Token>,
    pub peer: Option<MemberId>,
    pub creator: Option<MemberId>,
    /// The highest link number of the leaves of the person.
    pub number: u64,
    /// The chat ended here before its group had a proof: the person that
    /// made the welcome.
    #[serde(default)]
    pub maker: Option<MemberId>,
    /// The other members that the archive knew then.
    #[serde(default)]
    pub known: Vec<MemberId>,
}

/// What the words of the recovery key gave to a new primary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Roots {
    /// The chats of this device whose root keys are here now.
    pub chats: usize,
    /// The chats that do not live here, or are lost here: only a restore
    /// of a later file brings the person back into them.
    pub kept: usize,
}

impl Kept {
    fn of(chat: CopiedChat, server: CopiedServer) -> Self {
        Self {
            root: chat.public_root(),
            gid: chat.gid,
            kind: chat.kind,
            server,
            log: chat.log,
            manage: chat.manage,
            peer: chat.peer,
            creator: chat.creator,
            number: chat.number,
            maker: None,
            known: Vec::new(),
        }
    }
}

/// Whether the chat of `gid` lives here and goes into a copy by itself.
fn lives(conn: &Connection, state: &State, gid: &Blob) -> bool {
    let mut chats = copied_chats(state);
    chats.any(|chat| {
        chat.group.as_deref() == Some(gid.data())
            && load_signer(conn, &chat.own).is_ok()
    })
}

/// Whether a chat of `gid` is here that no return may bring back: the
/// person leaves it, or came back into it on another device.
pub(super) fn is_over(state: &State, gid: &Blob) -> bool {
    state.chats.iter().any(|chat| {
        chat.group.as_deref() == Some(gid.data())
            && (chat.departing || chat.replaced)
    })
}

/// Whether `drop_live` has work.
pub(super) fn any_live(conn: &Connection, state: &State) -> bool {
    state.kept.iter().any(|one| lives(conn, state, &one.gid))
}

/// A chat that is live again goes into the copies by itself.
pub(super) fn drop_live(
    conn: &Connection,
    state: &mut State,
) -> Result<()> {
    let live = |one: &Kept| lives(conn, state, &one.gid);
    let gids: Vec<_> = state
        .kept
        .iter()
        .filter(|one| live(one))
        .map(|one| one.gid.clone())
        .collect();
    gids.iter().try_for_each(|gid| forget(conn, state, gid.data()))
}

/// The person deleted the chat, or it is live again.
pub(super) fn forget(
    conn: &Connection,
    state: &mut State,
    gid: &[u8],
) -> Result<()> {
    let gone = |one: &mut Kept| one.gid.data() == gid;
    let ended: Vec<_> = state.kept.extract_if(.., gone).collect();
    for one in ended {
        forget_root(conn, state, &one.root)?;
    }
    Ok(())
}

/// Erases a root key that no chat, no return, and no kept chat has.
pub(super) fn forget_root(
    conn: &Connection,
    state: &State,
    root: &MemberId,
) -> Result<()> {
    let used = state.chats.iter().any(|chat| chat.own == *root)
        || state.returning.iter().any(|one| one.root == *root)
        || state.kept.iter().any(|one| one.root == *root);
    if used {
        return Ok(());
    }
    forget_signer(conn, root)
}

/// Puts an entry in the place of an older one. A copy does not know the
/// maker.
fn keep(state: &mut State, mut one: Kept) {
    let same = |old: &mut Kept| old.gid == one.gid;
    let old: Vec<_> = state.kept.extract_if(.., same).collect();
    if let (Some(old), None) = (old.into_iter().next(), &one.maker) {
        one.maker = old.maker;
        one.known = old.known;
    }
    state.kept.push(one);
}

/// Keeps a chat that ends here before its group had a proof. The maker
/// of a false group can take the person out of it, and then the real
/// chat would go out of the next copy. The tokens are the ones that the
/// log took from the last request, not the ones of the maker.
pub(super) fn note_unproved(
    state: &mut State,
    index: usize,
) -> Result<()> {
    let chat = &state.chats[index];
    let gid = chat.group.as_deref();
    let mut all = state.returning.iter();
    let one = all.find(|one| {
        one.joined
            && one.maker.is_some()
            && gid == Some(one.gid.data())
            && !chat.departing
    });
    let Some(one) = one else { return Ok(()) };
    let kept = Kept {
        gid: one.gid.clone(),
        kind: one.kind,
        root: one.root.clone(),
        server: CopiedServer::of(state.gateway(one.gateway)?),
        log: one.log.clone(),
        manage: one.manage.clone(),
        peer: one.peer.clone(),
        creator: one.creator.clone(),
        number: one.number.max(chat.link_number),
        maker: one.maker.clone(),
        known: one.known.clone(),
    };
    keep(state, kept);
    Ok(())
}

/// The entry of a chat that ended here with no proof.
pub(super) fn ended<'a>(
    state: &'a State,
    gid: Option<&[u8]>,
) -> Option<&'a Kept> {
    let over = |chat: &Chat| {
        chat.group.as_deref() == gid
            && (chat.lost || matches!(chat.stage, Stage::Closed))
    };
    let mut all = state.kept.iter();
    let one = all
        .find(|one| one.maker.is_some() && gid == Some(one.gid.data()))?;
    state.chats.iter().any(over).then_some(one)
}

impl KeyCopy {
    /// Stores the root of each chat of this profile that the copy has,
    /// and keeps the other chats of the copy for the next ones. The
    /// tokens of a chat that is lost here can be old, so the entry of
    /// the copy stays too. A chat that ended here does not come back.
    pub fn keep_roots(
        self,
        conn: &Connection,
        state: &mut State,
    ) -> Result<Roots> {
        let mut roots = Roots::default();
        for one in self.chats {
            let root = one.public_root();
            // the client comes back into this one by itself
            if super::comeback::waiting(state, one.gid.data()).is_some() {
                continue;
            }
            let gid = Some(one.gid.data());
            let mut here = state
                .chats
                .iter()
                .filter(|chat| chat.group.as_deref() == gid)
                .peekable();
            let absent = here.peek().is_none();
            let ours: Vec<_> =
                here.filter(|chat| chat.own == root).collect();
            let live = ours.iter().any(|chat| transferable(chat));
            let lost = ours.iter().any(|chat| is_lost(chat));
            if !(absent || live || lost) {
                continue;
            }
            let signer = root_signer(one.root.bytes(), &root)?;
            keep_signer(conn, &signer)?;
            if live {
                roots.chats += 1;
                continue;
            }
            let server = self.servers.get(usize::from(one.server));
            let server = server.ok_or(FileError::Damaged)?.clone();
            keep(state, Kept::of(one, server));
            roots.kept += 1;
        }
        Ok(roots)
    }
}

#[cfg(test)]
mod tests {
    use super::super::comeback::tests::{id, joined};
    use super::super::comeback::{hidden, maker};
    use super::super::group::delete_chat;
    use super::super::transfer::lost;
    use super::*;
    use crate::group::{new_identity, GroupState};
    use crate::vault::Vault;
    use im_wire::Fixed;

    const OLD: Fixed<32> = Fixed([4; 32]);

    /// A group of the person, whose return ended or has no proof yet.
    fn with_state(
        maker: Option<MemberId>,
        test: impl FnOnce(&Connection, &mut State) -> Result<()>,
    ) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a");
        let mut vault = Vault::create(&path, b"long enough password")?;
        vault.transaction(|conn| {
            let (_, _, root) = new_identity(conn)?;
            let mut state = joined(&root);
            let one = &mut state.returning[0];
            one.kind = GroupKind::Group;
            one.manage = Some(OLD);
            one.known = vec![id(3)];
            let LogRef { log, read, .. } = one.log.clone();
            let proved = maker.is_none();
            one.maker = maker;
            let chat = &mut state.chats[0];
            chat.kind = GroupKind::Group;
            chat.group_state =
                Some(GroupState::group(log, read, "Team", id(2))?);
            if proved {
                state.returning.clear();
            }
            test(conn, &mut state)
        })
    }

    fn copy(conn: &Connection, state: &State) -> Result<KeyCopy> {
        KeyCopy::of(conn, state)
    }

    #[test]
    fn a_lost_chat_stays_in_the_copies() -> Result<()> {
        with_state(None, |conn, state| {
            let root = state.chats[0].own.clone();
            lost(state, 0)?;
            assert_eq!(copy(conn, state)?.chats.len(), 1);
            // the entry of an opened copy goes before the lost chat
            let mut opened = copy(conn, state)?;
            opened.chats[0].log.write = Fixed([8; 32]);
            let roots = opened.keep_roots(conn, state)?;
            assert_eq!(roots, Roots { chats: 0, kept: 1 });
            let next = copy(conn, state)?;
            assert_eq!(next.chats.len(), 1);
            assert!(next.chats[0].log.write == Fixed([8; 32]));
            // the chat is back
            state.chats[0].lost = false;
            assert!(any_live(conn, state));
            drop_live(conn, state)?;
            assert!(state.kept.is_empty());
            assert!(load_signer(conn, &root).is_ok());
            assert_eq!(copy(conn, state)?.chats.len(), 1);
            Ok(())
        })
    }

    #[test]
    fn a_deleted_chat_leaves_the_copies() -> Result<()> {
        with_state(None, |conn, state| {
            let root = state.chats[0].own.clone();
            lost(state, 0)?;
            copy(conn, state)?.keep_roots(conn, state)?;
            assert_eq!(state.kept.len(), 1);
            let chat = state.chats[0].id.clone();
            delete_chat(conn, state, &chat)?;
            assert!(state.kept.is_empty());
            assert!(load_signer(conn, &root).is_err());
            assert!(copy(conn, state)?.chats.is_empty());
            Ok(())
        })
    }

    #[test]
    fn a_left_or_replaced_chat_is_in_no_copy() -> Result<()> {
        with_state(None, |conn, state| {
            lost(state, 0)?;
            copy(conn, state)?.keep_roots(conn, state)?;
            state.chats[0].departing = true;
            assert!(copy(conn, state)?.chats.is_empty());
            state.chats[0].departing = false;
            state.chats[0].replaced = true;
            assert!(copy(conn, state)?.chats.is_empty());
            Ok(())
        })
    }

    #[test]
    fn an_end_with_no_proof_keeps_the_good_tokens() -> Result<()> {
        for closed in [true, false] {
            with_state(Some(id(2)), |conn, state| {
                // the maker gave these
                let chat = &mut state.chats[0];
                chat.manage = None;
                chat.log.as_mut().unwrap().write = Fixed([9; 32]);
                let good = state.returning[0].log.write.clone();
                if closed {
                    state.chats[0].stage = Stage::Closed;
                    note_unproved(state, 0)?;
                } else {
                    lost(state, 0)?;
                }
                let gid = state.returning[0].gid.clone();
                // the return ends, and the marks stay
                super::super::comeback::give_up(conn, state, gid.data())?;
                assert!(state.returning.is_empty());
                assert_eq!(maker(state, &state.chats[0]), Some(&id(2)));
                assert_eq!(hidden(state, &gid), [id(3)]);
                let next = copy(conn, state)?;
                assert_eq!(next.chats.len(), 1);
                assert!(next.chats[0].log.write == good);
                assert!(next.chats[0].manage == Some(OLD));
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn a_kept_chat_brings_its_server() -> Result<()> {
        with_state(None, |conn, state| {
            let mut opened = copy(conn, state)?;
            opened.servers.push(CopiedServer {
                endpoint: "far.test:7443".to_owned(),
                pin: Fixed([77; 32]),
                name: "Far".to_owned(),
                registration: None,
            });
            opened.chats[0].server =
                (opened.servers.len() - 1).try_into()?;
            opened.chats[0].gid = Blob::new(vec![99; 32])?;
            let roots = opened.keep_roots(conn, state)?;
            assert_eq!(roots, Roots { chats: 0, kept: 1 });
            let next = copy(conn, state)?;
            assert_eq!(next.chats.len(), 2);
            let server = usize::from(next.chats[1].server);
            assert_eq!(next.servers[server].name, "Far");
            assert_eq!(next.servers.len(), state.gateways.len() + 1);
            Ok(())
        })
    }

    #[test]
    fn a_stored_state_of_before_has_no_kept_chat() -> Result<()> {
        with_state(None, |conn, state| {
            copy(conn, state)?.keep_roots(conn, state)?;
            lost(state, 0)?;
            copy(conn, state)?.keep_roots(conn, state)?;
            let mut stored = serde_json::to_value(&*state)?;
            let again: State = serde_json::from_value(stored.clone())?;
            assert_eq!(again.kept.len(), 1);
            let fields = stored.as_object_mut().unwrap();
            assert!(fields.remove("kept").is_some());
            let old: State = serde_json::from_value(stored)?;
            assert!(old.kept.is_empty());
            assert_eq!(old.chats.len(), 1);
            Ok(())
        })
    }
}
