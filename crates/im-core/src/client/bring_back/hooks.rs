//! Test calls: a stand-in for the restored client, which writes a
//! request and joins with the answer, and the switches of the wait.

use super::*;
use crate::client::return_record::{open_answer, request_record};
use crate::client::transfer::{
    chat_offer, join_direct, join_group_chat, known_caps, ChatOffer,
};
use crate::client::ChatId;
use crate::group::device::{sign_numbered, LinkKind, Numbered};
use crate::group::{extension, new_identity};
use anyhow::{anyhow, ensure};
use im_wire::{Operation, Reply};
use std::time::Duration;

/// A leaf that asks for a return. Its key is in the vault of the new
/// client.
#[derive(Clone)]
pub struct LostLeaf {
    offer: ChatOffer,
    leaf: MemberId,
}

/// What is wrong with the answer of a bad member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FalseAnswer {
    /// The seal does not open.
    Sealed,
    /// The welcome is of a group with another ID.
    OtherGroup,
    /// The group has the right ID and an unknown person.
    UnknownPeer,
    /// The roles of the group do not have the lost person.
    NoRoot,
    /// A second group of the right persons, with the right ID.
    Fork,
    /// The same with no person but the bad member and the lost one.
    Pair,
    /// The same, and the lost person has no right in it.
    Demoted,
}

impl Client {
    /// An answer of a bad member to a request record. It does not
    /// change this client.
    pub fn false_answer(
        &mut self,
        id: &str,
        request: &[u8],
        kind: FalseAnswer,
    ) -> Result<Blob> {
        let mut made = None;
        let undone = self.vault.transaction(|conn| {
            let state = State::load(conn)?;
            let chat = &state.chats[state.chat_index(id)?];
            made = Some(false_answer(conn, chat, request, kind)?);
            Err::<(), _>(anyhow!("undone"))
        });
        made.ok_or_else(|| undone.unwrap_err())
    }

    /// The same with a second group, and this client goes on in it: its
    /// next records in the log are of the false group.
    pub fn go_into_false_group(
        &mut self,
        id: &str,
        request: &[u8],
        kind: FalseAnswer,
    ) -> Result<Blob> {
        self.vault.transaction(|conn| {
            let state = State::load(conn)?;
            let chat = &state.chats[state.chat_index(id)?];
            false_answer(conn, chat, request, kind)
        })
    }

    /// The commit that takes a person out of the false group of this
    /// client. A bad member changes no token on the server.
    pub fn removal_in_false_group(
        &mut self,
        id: &str,
        member: &MemberId,
    ) -> Result<Blob> {
        self.vault.transaction(|conn| {
            let state = State::load(conn)?;
            let chat = &state.chats[state.chat_index(id)?];
            let gid = chat.group.as_ref().ok_or_else(invalid)?;
            let mut next = chat_crypto::state(conn, gid)?;
            next.roles.remove(member);
            let plan = chat_crypto::Plan {
                adds: Vec::new(),
                removes: vec![member.clone()],
                remove_leaves: Vec::new(),
                state: Some(next),
                own_name: None,
            };
            let signer = load_signer(conn, chat.own_leaf())?;
            let made =
                chat_crypto::commit(conn, gid, &signer, plan, usize::MAX)?;
            Blob::new(made.commit)
        })
    }

    /// Notes a member as a person whose welcome found its answer slot
    /// answered: the next sync removes it.
    pub fn note_refused_joiner(
        &mut self,
        id: &str,
        member: &MemberId,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            state.chats[index].refused_joiners.push(member.clone());
            state.save(conn)
        })
    }

    /// Another own device left the chat as a person, and this device did
    /// not leave it yet.
    pub fn note_departing(&mut self, id: &str) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            state.chats[index].departing = true;
            state.save(conn)
        })
    }

    /// Fixes the wait before a member of this thread brings a person
    /// back; none is the random wait.
    pub fn set_return_wait(wait: Option<Duration>) {
        WAIT.with(|cell| cell.set(wait.map(|wait| wait.as_secs())));
    }

    /// The numbers of the requests that a chat keeps.
    pub fn kept_returns(&self, id: &str) -> Result<Vec<u64>> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        Ok(chat.returns.iter().map(|ask| ask.request.number).collect())
    }

    /// Whether the commit of a return waits for the log.
    pub fn return_pending(&self, id: &str) -> Result<bool> {
        let state = self.state()?;
        let pending = &state.chats[state.chat_index(id)?].pending_commit;
        Ok(pending.as_ref().is_some_and(|p| p.returned.is_some()))
    }

    /// The commit that waits for the log.
    pub fn waiting_commit(&self, id: &str) -> Result<Blob> {
        let state = self.state()?;
        let pending = &state.chats[state.chat_index(id)?].pending_commit;
        let pending = pending.as_ref().ok_or_else(invalid)?;
        Ok(pending.commit.clone())
    }

    /// Writes a request with the root key and the tokens of `lost`, for
    /// a new leaf of this client.
    pub fn ask_back(
        &mut self,
        lost: &Client,
        id: &str,
        number: u64,
    ) -> Result<LostLeaf> {
        let (root, offer) = lost.vault.read(|conn| {
            let state = State::load(conn)?;
            let chat = &state.chats[state.chat_index(id)?];
            let root = load_signer(conn, &chat.own)?;
            Ok((root, chat_offer(conn, &state, chat)?))
        })?;
        let numbered = Numbered { number, kind: LinkKind::Return };
        let gid = offer.gid.data();
        let (package, leaf) = self.vault.transaction(|conn| {
            let (signer, credential, leaf) = new_identity(conn)?;
            let link = sign_numbered(&root, gid, &leaf, numbered)?;
            let extensions =
                extension::member_extensions(None, Some(&link))?;
            let package = chat_crypto::key_package(
                conn, &signer, credential, extensions,
            )?;
            Ok((package, leaf))
        })?;
        let state = self.state()?;
        let gateway = state.first_gateway()?.id;
        self.mailboxes.get(&state, gateway)?.request(
            Operation::Append {
                log: offer.log.log.clone(),
                write: offer.log.write.clone(),
                record: request_record(&package)?,
                record_hash: None,
            },
        )?;
        Ok(LostLeaf { offer, leaf })
    }

    /// Reads the log for the answer to `lost` and joins the chat with
    /// it; none when there is no answer.
    pub fn come_back(
        &mut self,
        lost: &LostLeaf,
    ) -> Result<Option<ChatId>> {
        let gid = lost.offer.gid.data();
        let gateway = self.state()?.first_gateway()?.id;
        let mut after = 0;
        let answer = loop {
            let state = self.state()?;
            let reply = self.mailboxes.get(&state, gateway)?.request(
                Operation::Fetch {
                    log: lost.offer.log.log.clone(),
                    read: lost.offer.log.read.clone(),
                    after,
                    limit: im_wire::MAX_FETCH,
                },
            )?;
            let Reply::Records { records, .. } = reply else {
                return Err(anyhow!("unexpected service response"));
            };
            let Some(last) = records.last() else { return Ok(None) };
            after = last.seq;
            let found = self.vault.read(|conn| {
                for payload in
                    records.iter().filter_map(|r| r.payload.as_ref())
                {
                    let answer = open_answer(
                        conn,
                        gid,
                        &lost.leaf,
                        payload.data(),
                    )?;
                    if answer.is_some() {
                        return Ok(answer);
                    }
                }
                Ok(None)
            })?;
            if let Some(answer) = found {
                break answer;
            }
        };
        let welcome = answer.welcome.data();
        let secret = &tree_object::SELF_SECRET;
        if let Some(tree) = tree_object::tree_ref(welcome, secret) {
            self.fetch_tree(gateway, &tree)?;
        }
        let mut offer = lost.offer.clone();
        offer.log.write = answer.access.write;
        // the copy of the lost person has the manage token too
        offer.manage = answer.access.manage.or(offer.manage);
        let arrival = Arrival {
            offer,
            leaf: lost.leaf.clone(),
            step: super::super::state::Step::Linked,
            maker: None,
        };
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let mut chat = match arrival.offer.kind {
                GroupKind::Direct => {
                    join_direct(conn, arrival, gid, welcome, gateway)?
                }
                GroupKind::Group => {
                    join_group_chat(
                        conn, &state, arrival, gid, welcome, gateway,
                    )?
                    .0
                }
            };
            known_caps(&mut chat, &answer.caps);
            ensure!(chat.link_number > 0, "no return link");
            let id = chat.id.clone();
            state.chats.push(chat);
            state.save(conn)?;
            Ok(Some(id))
        })
    }

    /// The welcome record of an answer, to look at its form.
    pub fn answer_form(
        &self,
        lost: &LostLeaf,
        record: &[u8],
    ) -> Result<Option<[u8; 4]>> {
        let gid = lost.offer.gid.data();
        self.vault.read(|conn| {
            let answer = open_answer(conn, gid, &lost.leaf, record)?;
            let form = |answer: Answer| {
                answer.welcome.data()[..4].try_into().ok()
            };
            Ok(answer.and_then(form))
        })
    }
}

fn false_answer(
    conn: &Connection,
    chat: &Chat,
    request: &[u8],
    kind: FalseAnswer,
) -> Result<Blob> {
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let request = read_request(gid, request).ok_or_else(invalid)?;
    let real = chat.own_leaf();
    let (signer, credential) = if kind == FalseAnswer::UnknownPeer {
        let (signer, credential, _) = new_identity(conn)?;
        (signer, credential)
    } else {
        let key = real.0 .0.to_vec();
        let credential = openmls::prelude::CredentialWithKey {
            credential: openmls::prelude::BasicCredential::new(
                key.clone(),
            )
            .into(),
            signature_key: key.into(),
        };
        (load_signer(conn, real)?, credential)
    };
    let mut group = chat_crypto::state(conn, gid)?;
    if kind == FalseAnswer::NoRoot {
        group.roles.remove(&request.root);
        group.roles.insert(chat.own.clone(), crate::group::Role::Owner);
    }
    if matches!(kind, FalseAnswer::Pair | FalseAnswer::Demoted) {
        let two = [&request.root, &chat.own];
        group.roles.retain(|root, _| two.contains(&root));
    }
    if kind == FalseAnswer::Demoted {
        use crate::group::Role;
        group.roles.insert(request.root.clone(), Role::Member);
        group.roles.insert(chat.own.clone(), Role::Owner);
    }
    let false_gid = if kind == FalseAnswer::OtherGroup {
        vec![7; 32]
    } else {
        gid.clone()
    };
    chat_crypto::forget(conn, gid)?;
    let made = chat_crypto::create_group_as(
        conn, &false_gid, &signer, credential, &group,
    )?;
    let package = valid_package(request.package.data())?;
    let (_, welcome) =
        chat_crypto::add_member(conn, &made, &signer, &package)?;
    chat_crypto::merge_pending(conn, &made)?;
    let welcome = welcome_record(chat, chat.cursor, &Blob::new(welcome)?);
    let log = chat.log.clone().ok_or_else(invalid)?;
    let answer = Answer {
        welcome: Blob::new(welcome)?,
        access: WelcomeAccess { write: log.write, manage: None },
        caps: told_caps(chat, &request.root),
    };
    let plain = serde_json::to_vec(&answer)?;
    let leaf = &request.leaf;
    let leaves = [(leaf.clone(), leaf.clone())].into_iter().collect();
    let aad: &[u8] = if kind == FalseAnswer::Sealed { b"" } else { gid };
    let sealed =
        chat_crypto::seal_to_leaf(conn, aad, &leaves, leaf, &plain)?;
    let head = [b"IMRA".as_slice(), leaf.0 .0.as_slice()].concat();
    Blob::new([head, sealed].concat())
}
