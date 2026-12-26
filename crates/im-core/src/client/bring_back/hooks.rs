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

impl Client {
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
                GroupKind::Group => join_group_chat(
                    conn, &state, arrival, gid, welcome, gateway,
                )?,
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
