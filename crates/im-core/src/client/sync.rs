use super::state::*;
use super::{gateway::GatewayId, gateways::is_down};
use super::{Client, Delivery, Problem};
use crate::{
    chat_crypto::{self, KeyChange, OpenedDirect},
    group::{
        contact::{open_refusal, open_request, RefusalReason},
        load_signer, LogRef, MemberId,
    },
    mailbox::ServiceError,
};
use anyhow::{anyhow, Result};
use im_wire::{
    Blob, Code, Fixed, Operation, Reply, SignedKeyList, Token, MAX_FETCH,
    MAX_TEXT,
};
use openmls::prelude::*;
use openmls_rust_crypto::RustCrypto;
use tls_codec::Deserialize as TlsDeserialize;

/// The result of one `Answer`; see `give_answer`.
pub(super) enum Given {
    Done,
    /// The server does not name the feature `answers`.
    Upgrade,
    /// The server refused for good.
    Final(anyhow::Error),
    /// A later sync sends it again.
    Retry(anyhow::Error),
}

pub(super) fn member(key: &[u8]) -> Result<MemberId> {
    Ok(MemberId(Fixed(key.try_into().map_err(|_| invalid())?)))
}

// Checks a key package from a join request with the MLS rules.
pub(super) fn valid_package(bytes: &[u8]) -> Result<KeyPackage> {
    let package = KeyPackageIn::tls_deserialize_exact(bytes)
        .map_err(|_| invalid())?;
    package
        .validate(&RustCrypto::default(), ProtocolVersion::Mls10)
        .map_err(|_| invalid())
}

impl Client {
    /// Sends the waiting records in order. A network failure stops the
    /// flush on that gateway and leaves its records for the next call;
    /// the first such error is the result.
    pub(super) fn flush(&mut self) -> Result<()> {
        // Group chats that wait for new tokens in this flush.
        let mut blocked: Vec<String> = Vec::new();
        let mut down: Vec<GatewayId> = Vec::new();
        let mut first: Option<anyhow::Error> = None;
        // Grants whose right cannot be made in this flush; the other
        // records of their chat still go.
        let mut held: Vec<Token> = Vec::new();
        loop {
            let state = self.state()?;
            // Lost or key-changed chats send nothing. Group texts wait
            // for the write token; other chats and records can proceed.
            let position = state.outbox.iter().position(|item| {
                let waits = matches!(&item.purpose,
                    Purpose::AccessGrant { ask, .. } if held.contains(ask));
                !waits
                    && !blocked.contains(&item.chat)
                    && state.chat_index(&item.chat).is_ok_and(|index| {
                        let chat = &state.chats[index];
                        let text =
                            matches!(item.purpose, Purpose::Text { .. });
                        let needs_access = chat.kind
                            == crate::group::GroupKind::Group
                            && !chat.writable
                            && text;
                        chat.candidate.is_none()
                            && !chat.lost
                            && !down.contains(&chat.gateway)
                            && !needs_access
                    })
            });
            let Some(position) = position else {
                return first.map_or(Ok(()), Err);
            };
            let mut next = state.outbox[position].clone();
            let index = state.chat_index(&next.chat)?;
            if let Purpose::Access { to } = &next.purpose {
                let sealed = self.vault.transaction(|conn| {
                    super::group::seal_access(
                        conn,
                        state.own.as_ref(),
                        &state.chats[index],
                        to,
                    )
                })?;
                let Some(payload) = sealed else {
                    self.vault.transaction(|conn| {
                        let mut state = State::load(conn)?;
                        state.outbox.remove(position);
                        state.save(conn)
                    })?;
                    continue;
                };
                next.payload = payload;
            }
            // The person can be gone before its answer goes out.
            if matches!(next.purpose, Purpose::Answer) {
                let waited = self.vault.transaction(|conn| {
                    let chat = &state.chats[index];
                    super::bring_back::is_waited(conn, chat, &next.payload)
                })?;
                if !waited {
                    self.drop_item(position)?;
                    continue;
                }
            }
            // A grant goes out only after the server holds its right,
            // and its record is sealed once.
            if let Purpose::AccessGrant { ask, gateway, .. } =
                &next.purpose
            {
                match self.settle_grant(*gateway, ask) {
                    Ok(true) => {}
                    Ok(false) => {
                        self.drop_item(position)?;
                        continue;
                    }
                    // A later sync tries again; this is no error of the
                    // flush, so that it stops no other record.
                    Err(error) if super::asks::transient(&error) => {
                        held.push(ask.clone());
                        continue;
                    }
                    Err(error) => {
                        self.fail_grant(&next.chat, ask, &error)?;
                        continue;
                    }
                }
                if next.payload.data().is_empty() {
                    let sealed = self.vault.transaction(|conn| {
                        super::asks::seal_grant_item(conn, position)
                    })?;
                    if !sealed {
                        held.push(ask.clone());
                    }
                    continue;
                }
            }
            let gateway = state.chats[index].gateway;
            // A welcome or a refusal for an answer slot goes with
            // `Answer`. A slot with an answer already gives `conflict`,
            // and the item goes with no problem; a welcome then removes
            // the person that its commit added.
            if let Some(Target::Answer { join_box, number }) = &next.to {
                let sent = self.send_answer(
                    &state, position, &next, join_box, *number,
                );
                let Err(error) = sent else { continue };
                if error
                    .downcast_ref::<super::ClientProblem>()
                    .is_some_and(|p| p.0 == Problem::Upgrade)
                {
                    // The server lost the feature: the welcome cannot
                    // go. The person sees the problem.
                    self.drop_item(position)?;
                    self.set_problem(index, Problem::Upgrade)?;
                } else if matches!(
                    error.downcast_ref::<ServiceError>(),
                    Some(ServiceError(Code::Quota))
                ) {
                    blocked.push(next.chat.clone());
                } else {
                    // A network error or `Unavailable`: the other
                    // gateways go on.
                    down.push(gateway);
                    first.get_or_insert(error);
                }
                continue;
            }
            let log = match &next.to {
                Some(Target::Log(log)) => log.clone(),
                _ => state.chats[index].log.clone().ok_or_else(invalid)?,
            };
            if let Purpose::Erase { seq, token } = &next.purpose {
                let erased =
                    self.erase(&state, position, &log.log, *seq, token);
                match erased {
                    Err(error) if is_down(&error) => {
                        down.push(gateway);
                        first.get_or_insert(error);
                    }
                    erased => erased?,
                }
                continue;
            }
            if !next.attempted {
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    state.outbox[position].attempted = true;
                    state.save(conn)
                })?;
            }
            let result =
                self.mailboxes.get(&state, gateway).and_then(|mailbox| {
                    mailbox.request(Operation::Append {
                        log: log.log,
                        write: log.write,
                        record: next.payload.clone(),
                        record_hash: next.record_hash.clone(),
                    })
                });
            let seq = match result {
                Ok(Reply::Appended { seq }) => Some(seq),
                Ok(_) => {
                    return Err(anyhow!("unexpected service response"))
                }
                Err(error) => {
                    let Some(problem) = Problem::from_error(&error)
                        .filter(|_| error.is::<ServiceError>())
                    else {
                        // A network error: the other gateways go on.
                        down.push(gateway);
                        first.get_or_insert(error);
                        continue;
                    };
                    // New tokens can come in an access record after a
                    // rotation, so a refusal waits for them.
                    let waits = next.to.is_none()
                        && matches!(
                            error.downcast_ref::<ServiceError>(),
                            Some(ServiceError(Code::Unauthorized))
                        );
                    let permanent = !waits
                        && !matches!(
                            error.downcast_ref::<ServiceError>(),
                            Some(ServiceError(
                                Code::Unavailable | Code::Quota
                            ))
                        );
                    // Only a final refusal drops a record. A temporary one
                    // keeps it for the next sync.
                    self.vault.transaction(|conn| {
                        let mut state = State::load(conn)?;
                        let chat = &mut state.chats[index];
                        chat.problem = Some(problem);
                        if permanent {
                            let rejected = state.outbox.remove(position);
                            if let Purpose::Text { message } =
                                rejected.purpose
                            {
                                if let Some(at) = chat
                                    .messages
                                    .iter()
                                    .position(|entry| {
                                        entry.id == message
                                            && entry.delivery
                                                == Delivery::Queued
                                    })
                                {
                                    chat.messages.entry_mut(at).delivery =
                                        Delivery::Failed;
                                }
                            }
                        }
                        state.save(conn)
                    })?;
                    if waits {
                        blocked.push(next.chat.clone());
                        continue;
                    }
                    if is_down(&error) {
                        down.push(gateway);
                        first.get_or_insert(error);
                        continue;
                    }
                    if !permanent {
                        return Err(error);
                    }
                    None
                }
            };
            let Some(seq) = seq else { continue };
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let sent = state.outbox.remove(position);
                let chat = &mut state.chats[index];
                // A send clears delivery problems, not missed history.
                if !matches!(
                    chat.problem,
                    Some(
                        Problem::RetentionExpired | Problem::MissedHistory
                    )
                ) {
                    chat.problem = None;
                }
                chat.note_own_record(seq);
                // The grant is in the log: its right is given out.
                if let Purpose::AccessGrant { ask, gateway, .. } =
                    &sent.purpose
                {
                    if let Ok(entry) = state.gateway_mut(*gateway) {
                        entry
                            .rights
                            .retain(|made| made.ask.as_ref() != Some(ask));
                    }
                }
                let chat = &mut state.chats[index];
                if let Purpose::AccessAsk { ask: Some(ask) } =
                    &sent.purpose
                {
                    super::asks::sent(chat, ask, seq);
                }
                if let Purpose::Text { message } = sent.purpose {
                    let at =
                        chat.messages.iter().position(|m| m.id == message);
                    if let Some(at) = at {
                        let entry = chat.messages.entry_mut(at);
                        if entry.delivery == Delivery::Queued {
                            entry.delivery = Delivery::ServerAccepted;
                        }
                        entry.seq = Some(seq);
                    }
                }
                state.save(conn)
            })?;
        }
    }

    /// Gives the welcome of an approved request to its answer slot and
    /// takes the item out of the outbox. A refused answer is final
    /// (`conflict`: answered before; `invalid`: the request is gone;
    /// `unauthorized`: no manage token). A refused first try of a
    /// welcome marks its person for removal. A network failure keeps
    /// the item for the next sync.
    fn send_answer(
        &mut self,
        state: &State,
        position: usize,
        item: &Outgoing,
        join_box: &im_wire::LogId,
        number: u64,
    ) -> Result<()> {
        let index = state.chat_index(&item.chat)?;
        let chat = &state.chats[index];
        let (Some(log), Some(manage)) = (&chat.log, &chat.manage) else {
            // This member lost the manage token: nobody here can answer.
            return self.drop_item(position);
        };
        // A welcome is marked before its first try: after a lost reply,
        // a `conflict` can be its own answer.
        if item.joiner.is_some() && !item.attempted {
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                state.outbox[position].attempted = true;
                state.save(conn)
            })?;
        }
        let given = self.give_answer(
            state,
            chat.gateway,
            &log.log,
            manage,
            join_box,
            number,
            &item.payload,
        )?;
        match given {
            Given::Done => self.drop_item(position),
            Given::Final(error) => {
                // The slot has another answer (a refusal of another
                // device) or the request is gone: the add merged, but
                // the person cannot join, so its leaf goes again.
                let lost = !item.attempted
                    && matches!(
                        error.downcast_ref::<ServiceError>(),
                        Some(ServiceError(Code::Conflict | Code::Invalid))
                    );
                let joiner = item.joiner.clone().filter(|_| lost);
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    state.outbox.remove(position);
                    let chat = &mut state.chats[index];
                    if let Some(joiner) = joiner {
                        if !chat.refused_joiners.contains(&joiner) {
                            chat.refused_joiners.push(joiner);
                        }
                    }
                    state.save(conn)
                })
            }
            Given::Upgrade => {
                Err(super::ClientProblem(Problem::Upgrade).into())
            }
            Given::Retry(error) => Err(error),
        }
    }

    /// The one place that sends an `Answer` and sorts its result. A
    /// refusal of the server is final (`conflict`: answered before;
    /// `unauthorized`: the request is gone), a missing feature is
    /// `Upgrade`, and `Unavailable`, `Quota`, or a network error is
    /// a retry for the next sync.
    // The three logs of the join box are separate values in each
    // caller; a struct only for this call would hide them.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn give_answer(
        &mut self,
        state: &State,
        gateway: GatewayId,
        log: &im_wire::LogId,
        manage: &Token,
        join_box: &im_wire::LogId,
        number: u64,
        answer: &Blob,
    ) -> Result<Given> {
        if let Err(error) = self.need_answers(state, gateway) {
            return match error.downcast_ref::<super::ClientProblem>() {
                Some(p) if p.0 == Problem::Upgrade => Ok(Given::Upgrade),
                _ => Ok(Given::Retry(error)),
            };
        }
        let sent = self.mailboxes.get(state, gateway)?.request(
            Operation::Answer {
                log: log.clone(),
                manage: manage.clone(),
                join_box: join_box.clone(),
                number,
                answer: answer.clone(),
            },
        );
        Ok(match sent {
            Ok(_) => Given::Done,
            Err(error) => match error.downcast_ref::<ServiceError>() {
                Some(ServiceError(Code::Unavailable | Code::Quota))
                | None => Given::Retry(error),
                Some(_) => Given::Final(error),
            },
        })
    }

    fn set_problem(
        &mut self,
        index: usize,
        problem: Problem,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            state.chats[index].problem = Some(problem);
            state.save(conn)
        })
    }

    fn drop_item(&mut self, position: usize) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            state.outbox.remove(position);
            state.save(conn)
        })
    }

    /// Queues one caps record for a ready chat that has sent none. The
    /// flag and the record change in the same transaction. An own leaf
    /// with old capabilities also gets an update next to the record.
    fn queue_caps(&mut self, id: &str) -> Result<()> {
        self.caps_record(id)?;
        let state = self.state()?;
        if !wants_update(&state, state.chat_index(id)?) {
            return Ok(());
        }
        // The next sync appends the commit after the caps record, so
        // that a joiner with no past epochs still reads the record.
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            if wants_update(&state, index)
                && start_update(conn, &mut state.chats[index])?
            {
                state.save(conn)?;
            }
            Ok(())
        })
    }

    fn caps_record(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        if !wants_caps(&state, state.chat_index(id)?) {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            if !wants_caps(&state, index) {
                return Ok(());
            }
            let caps = App::Caps {
                version: 1,
                caps: own_caps().map(str::to_owned).collect(),
            };
            // A stored proposal stops a seal until its commit; a later
            // sync tries again.
            let payload = match seal(conn, &state.chats[index], &caps) {
                Ok(payload) => payload,
                Err(error) if error.is::<rusqlite::Error>() => {
                    return Err(error);
                }
                Err(_) => return Ok(()),
            };
            state.outbox.push(Outgoing {
                chat: id.to_owned(),
                payload,
                purpose: Purpose::Caps,
                to: None,
                record_hash: None,
                attempted: false,
                joiner: None,
            });
            let chat = &mut state.chats[index];
            chat.caps_sent = true;
            chat.caps_names = own_caps().map(str::to_owned).collect();
            state.save(conn)
        })
    }

    /// Queues the held key list for a ready chat that did not get this
    /// counter yet. The counter and the record change in the same
    /// transaction.
    fn queue_keys(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        if wants_keys(&state, state.chat_index(id)?).is_none() {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            let Some(list) = wants_keys(&state, index) else {
                return Ok(());
            };
            let counter = list.counter;
            let keys = App::Keys { version: 1, list };
            let payload = match seal(conn, &state.chats[index], &keys) {
                Ok(payload) => payload,
                Err(error) if error.is::<rusqlite::Error>() => {
                    return Err(error);
                }
                Err(_) => return Ok(()),
            };
            state.outbox.push(Outgoing {
                chat: id.to_owned(),
                payload,
                purpose: Purpose::Keys,
                to: None,
                record_hash: None,
                attempted: false,
                joiner: None,
            });
            state.chats[index].keys_sent = counter;
            state.save(conn)
        })
    }

    /// Reads the key list of each gateway for which a peer told a
    /// newer one, once in a pass. A gateway that the list halts is no
    /// error of the pass: the halt is the result.
    fn refresh_told(&mut self) -> Result<()> {
        let state = self.state()?;
        let mut first = None;
        for entry in &state.gateways {
            if entry.told.is_none()
                || entry.halted.is_some()
                || entry.registration.is_none()
            {
                continue;
            }
            if let Err(error) = self.refresh_keys(entry.id) {
                if !super::tokens::halts(&error) {
                    first.get_or_insert(error);
                }
            }
        }
        first.map_or(Ok(()), Err)
    }

    /// At least one gateway gave a reply in the last `sync`.
    pub fn last_pass_answered(&self) -> bool {
        self.mailboxes.last_answered()
    }

    /// Sends waiting records and reads each chat log. The first network
    /// error is the result; the other chats still get their turn. A
    /// gateway that is down gets no more requests in this pass.
    /// Sends the waiting records now, with no read of the logs, so that
    /// a sent text does not wait for the next sync.
    pub fn push(&mut self) -> Result<()> {
        self.mailboxes.start_pass();
        let result = self.flush();
        self.status = self.mailboxes.end_pass();
        result
    }

    pub fn sync(&mut self) -> Result<()> {
        // a removed device stops: it may read only what it has
        if self.state()?.removed() {
            return Ok(());
        }
        self.mailboxes.start_pass();
        let result = self.pass();
        self.status = self.mailboxes.end_pass();
        result
    }

    fn pass(&mut self) -> Result<()> {
        #[cfg(feature = "test-hooks")]
        {
            self.self_offline = false;
        }
        // A self group that fails stops no chat. A profile that has
        // access and no self group makes it now (a failed first try
        // gets another).
        let _ = self.retry_self();
        let mut first = self.refresh_due().err();
        if let Err(error) = self.sync_self() {
            first.get_or_insert(error);
        }
        if let Err(error) = self.flush() {
            first.get_or_insert(error);
        }
        self.fetch_ready_logs()?;
        let ids: Vec<String> =
            self.state()?.chats.iter().map(|c| c.id.clone()).collect();
        for id in ids {
            if let Err(error) = self.sync_chat(&id) {
                first.get_or_insert(error);
            }
        }
        // The chats of a restored backup: the requests and the answers.
        if let Err(error) = self.comeback_at(now()?) {
            first.get_or_insert(error);
        }
        // The trees of large groups: the uploads of own adds, and the
        // trees that the welcomes of own devices wait for.
        if let Err(error) = self.upload_trees() {
            first.get_or_insert(error);
        }
        if let Err(error) = self.fetch_held_trees() {
            first.get_or_insert(error);
        }
        // A peer told a newer list: the gateway shows its own now.
        if let Err(error) = self.refresh_told() {
            first.get_or_insert(error);
        }
        // The history of the chats for an own device, and from the
        // primary to this device.
        if let Err(error) = self.upload_history() {
            first.get_or_insert(error);
        }
        if let Err(error) = self.download_history() {
            first.get_or_insert(error);
        }
        if let Err(error) = self.join_restored() {
            first.get_or_insert(error);
        }
        // The own data goes once after the update to stage 3b.
        if let Err(error) = self.first_data_sync() {
            first.get_or_insert(error);
        }
        // The copy of the roots follows the chats of this pass.
        if let Err(error) = self.refresh_key_copy() {
            first.get_or_insert(error);
        }
        // A read marker goes after a quiet time, with the welcomes.
        if let Err(error) = self.queue_reads(false) {
            first.get_or_insert(error);
        }
        // The welcomes of the adds in this sync.
        if let Err(error) = self.flush_self() {
            first.get_or_insert(error);
        }
        if first.is_none() {
            first = self.flush().err();
        }
        // Asks end by time or a leave; a grant to this device redeems.
        // It runs after the flush, so that a grant that cannot be
        // redeemed stops no record.
        if let Err(error) = self.sync_asks() {
            first.get_or_insert(error);
        }
        first.map_or(Ok(()), Err)
    }

    /// One chat in a pass. The first error is the result; each step gets
    /// its turn.
    pub(super) fn sync_chat(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let result = match chat.stage.clone() {
            Stage::Creating { .. } => self.accept_join(id),
            Stage::PreparingGroupJoin { .. } => self.resume_join(id),
            // A group attempt posts its saved request first, if the
            // server may not have it yet.
            Stage::Joining { expires_at, .. } => self
                .resume_join(id)
                .and_then(|()| self.await_welcome(id, expires_at)),
            // Saved messages have no log: notes go by the self group.
            Stage::Ready if chat.saved => Ok(()),
            Stage::Ready
                if chat.kind == crate::group::GroupKind::Group =>
            {
                self.sync_group(id)
            }
            Stage::Ready => self.sync_direct(id),
            Stage::Closed => Ok(()),
        };
        let mut first = result.err();
        for step in [Self::queue_caps, Self::queue_keys, Self::depart] {
            if let Err(error) = step(self, id) {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }

    /// The direct chat part of sync: a saved rotation, the waiting
    /// commit, and the log. A commit refused with an old write token
    /// waits for the new one, which comes in the log.
    fn sync_direct(&mut self, id: &str) -> Result<()> {
        // A busy or full service keeps the rotation for a later pass;
        // the log of the chat is read in this one.
        let rotated = self.rotate(id);
        if rotated.as_ref().is_err_and(|error| !busy(error)) {
            return rotated;
        }
        self.look_for_commit(id)?;
        match self.append_commit(id) {
            Err(error) if !super::devices::unauthorized(&error) => {
                return Err(error);
            }
            _ => {}
        }
        self.read_log(id)?;
        self.bring_back_due(id, now()?)?;
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let made = chat.pending_commit.as_ref().is_some_and(|pending| {
            pending.returned.is_some() && pending.seq.is_none()
        });
        if made {
            match self.append_commit(id) {
                Err(error) if !super::devices::unauthorized(&error) => {
                    return Err(error);
                }
                _ => {}
            }
            self.read_log(id)?;
        }
        // A commit that merged in this read can start a rotation.
        self.rotate(id).and(rotated)
    }

    fn accept_join(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = state.chats[index].clone();
        let Stage::Creating {
            join_box,
            secret,
            after,
            pending,
            expires_at,
        } = chat.stage.clone()
        else {
            return Ok(());
        };
        if let Some(pending) = pending {
            return self.finish_add(id, pending);
        }
        let log = chat.log.clone().ok_or_else(invalid)?;
        let manage = chat.manage.clone().ok_or_else(invalid)?;
        // The creator enforces the expiry, because a changed joiner can
        // skip its own check.
        let gateway = chat.gateway;
        if expires_at <= now()? {
            if let Ok(mailbox) = self.mailboxes.get(&state, gateway) {
                let _ = mailbox.request(Operation::CloseJoinBox {
                    log: log.log.clone(),
                    manage,
                    join_box,
                });
            }
            return self.close(index, None);
        }
        let Reply::Joins { requests } = self
            .mailboxes
            .get(&state, gateway)?
            .request(Operation::FetchJoins {
                log: log.log.clone(),
                manage,
                join_box: join_box.clone(),
                after,
            })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        for entry in requests {
            let added = self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let chat = &mut state.chats[index];
                let leaf = chat.own_leaf().clone();
                let Stage::Creating { after, pending, .. } =
                    &mut chat.stage
                else {
                    return Ok(None);
                };
                *after = entry.number;
                let request =
                    open_request(&secret.0, entry.request.data());
                let found = request.ok().and_then(|request| {
                    valid_package(&request.key_package)
                        .ok()
                        .map(|package| (package, entry.number))
                });
                let Some((package, number)) = found else {
                    state.save(conn)?;
                    return Ok(None);
                };
                let gid = chat.group.clone().ok_or_else(invalid)?;
                let signer = load_signer(conn, &leaf)?;
                let peer = member(
                    package.leaf_node().signature_key().as_slice(),
                )?;
                let Ok((commit, welcome)) =
                    chat_crypto::add_member(conn, &gid, &signer, &package)
                else {
                    state.save(conn)?;
                    return Ok(None);
                };
                let add = PendingAdd {
                    commit: Blob::new(commit)?,
                    welcome: Blob::new(welcome)?,
                    reply: Target::Answer {
                        join_box: join_box.clone(),
                        number,
                    },
                    peer,
                };
                *pending = Some(add.clone());
                state.save(conn)?;
                Ok(Some(add))
            })?;
            if let Some(add) = added {
                return self.finish_add(id, add);
            }
        }
        Ok(())
    }

    // Appends the commit, then gives the welcome to the joiner. A stop at
    // any point repeats only the steps that did not finish.
    fn finish_add(&mut self, id: &str, add: PendingAdd) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = state.chats[index].clone();
        let log = chat.log.clone().ok_or_else(invalid)?;
        // Before the commit goes out: an old server cannot take the
        // answer, and the add stays pending.
        if matches!(add.reply, Target::Answer { .. }) {
            self.need_answers(&state, chat.gateway)?;
        }
        let mailbox = self.mailboxes.get(&state, chat.gateway)?;
        let appended = mailbox.request(Operation::Append {
            log: log.log.clone(),
            write: log.write.clone(),
            record: add.commit.clone(),
            record_hash: None,
        });
        // A repeat after a stop stores the commit twice. Receivers skip
        // the second copy, because its epoch is already over.
        let seq = match appended {
            Ok(Reply::Appended { seq }) => seq,
            Ok(_) => return Err(anyhow!("unexpected service response")),
            Err(error) => return Err(error),
        };
        let welcome = match &add.reply {
            Target::Log(reply) => mailbox
                .request(Operation::Append {
                    log: reply.log.clone(),
                    write: reply.write.clone(),
                    record: add.welcome.clone(),
                    record_hash: None,
                })
                .map(|_| ()),
            Target::Answer { join_box, number } => {
                let manage = chat.manage.clone().ok_or_else(invalid)?;
                match self.give_answer(
                    &state,
                    chat.gateway,
                    &log.log,
                    &manage,
                    join_box,
                    *number,
                    &add.welcome,
                )? {
                    Given::Done => Ok(()),
                    Given::Upgrade => {
                        return self.close(index, Some(Problem::Upgrade));
                    }
                    Given::Final(error) => {
                        // The joiner cannot get the welcome, and a
                        // retry would repeat for ever.
                        return self
                            .close(index, Problem::from_error(&error));
                    }
                    Given::Retry(error) => return Err(error),
                }
            }
        };
        if let Err(error) = welcome {
            // A refused reply log is final.
            if !error.is::<ServiceError>() {
                return Err(error);
            }
            return self.close(index, Problem::from_error(&error));
        }
        let mailbox = self.mailboxes.get(&state, chat.gateway)?;
        if let (Stage::Creating { join_box, .. }, Some(manage)) =
            (&chat.stage, &chat.manage)
        {
            // A closed box stops later requests. A failure here only
            // leaves requests that no client will add.
            let _ = mailbox.request(Operation::CloseJoinBox {
                log: log.log.clone(),
                manage: manage.clone(),
                join_box: join_box.clone(),
            });
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let chat = &mut state.chats[index];
            let gid = chat.group.clone().ok_or_else(invalid)?;
            if chat_crypto::pending_commit(conn, &gid)? {
                chat_crypto::merge_pending(conn, &gid)?;
            }
            chat.peer = Some(add.peer.clone());
            chat.stage = Stage::Ready;
            chat.cursor = seq;
            chat.note_own_record(seq);
            state.save(conn)
        })
    }

    fn close(
        &mut self,
        index: usize,
        problem: Option<Problem>,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let chat = &mut state.chats[index];
            chat.stage = Stage::Closed;
            chat.problem = problem.or(chat.problem);
            state.save(conn)
        })
    }

    fn await_welcome(&mut self, id: &str, expires_at: u64) -> Result<()> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let gateway = chat.gateway;
        let Stage::Joining { answer, .. } = &chat.stage else {
            return Ok(());
        };
        // No number: the post is not stored yet.
        if answer.number == 0 {
            return Ok(());
        }
        let (join_box, number, read) =
            (answer.join_box.clone(), answer.number, answer.read.clone());
        // The join secret opens the tree reference of a welcome.
        let secret = chat
            .pending_join
            .as_ref()
            .map_or(super::tree_object::SELF_SECRET, |pending| {
                pending.secret.0
            });
        self.need_answers(&state, gateway)?;
        let fetched = self
            .mailboxes
            .get(&state, gateway)?
            .request(Operation::FetchAnswer { join_box, number, read });
        // An unknown number or a wrong token gets `unauthorized`: the
        // server dropped the request, so no answer will come. The
        // expiry below ends the wait.
        let records: Vec<Blob> = match fetched {
            Ok(Reply::Answer { answer }) => answer.into_iter().collect(),
            Ok(_) => return Err(anyhow!("unexpected service response")),
            Err(error)
                if matches!(
                    error.downcast_ref::<ServiceError>(),
                    Some(ServiceError(Code::Unauthorized))
                ) =>
            {
                Vec::new()
            }
            Err(error) => return Err(error),
        };
        // A welcome with its tree on the server: the tree comes first.
        // A tree that is gone ends the attempt with a reason.
        for payload in &records {
            let Some(tree) =
                super::tree_object::tree_ref(payload.data(), &secret)
            else {
                continue;
            };
            let have = self.vault.transaction(|conn| {
                super::tree_object::read_tree(conn, &tree)
            })?;
            if have.is_some() {
                continue;
            }
            match self.fetch_tree(gateway, &tree) {
                Ok(()) => {}
                Err(error)
                    if error.is::<super::tree_object::TreeGone>() =>
                {
                    return self.vault.transaction(|conn| {
                        let mut state = State::load(conn)?;
                        let index = state.chat_index(id)?;
                        let chat = &mut state.chats[index];
                        super::join::close_attempt(chat);
                        chat.problem = Some(Problem::GroupTreeMissing);
                        state.save(conn)
                    });
                }
                Err(error) => return Err(error),
            }
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            // The groups that open chats use; the others are left.
            let active: Vec<Vec<u8>> = state
                .chats
                .iter()
                .filter(|chat| !matches!(chat.stage, Stage::Closed))
                .filter_map(|chat| chat.group.clone())
                .collect();
            let chat = &mut state.chats[index];
            let group =
                matches!(chat.stage, Stage::Joining { group: true, .. });
            let expected = match &chat.stage {
                Stage::Joining { expected, .. } => expected.clone(),
                _ => None,
            };
            for payload in &records {
                // A refusal of a manager ends the attempt.
                let refused =
                    chat.pending_join.as_ref().and_then(|pending| {
                        open_refusal(
                            &pending.secret.0,
                            payload.data(),
                            pending.package.data(),
                        )
                    });
                if let Some(reason) = refused {
                    super::join::close_attempt(chat);
                    chat.problem = Some(match reason {
                        RefusalReason::Refused => Problem::RequestRefused,
                        RefusalReason::Full => Problem::GroupFull,
                    });
                    return state.save(conn);
                }
                if group {
                    let own = chat.own.clone();
                    if super::group::join_from_welcome(
                        conn,
                        chat,
                        payload.data(),
                        expected.as_ref(),
                        &active,
                        (&own, &own),
                    )?
                    .is_some()
                    {
                        return state.save(conn);
                    }
                    continue;
                }
                let own = chat.own.0.clone();
                let Ok((gid, creator)) =
                    chat_crypto::join(conn, payload.data(), &own)
                else {
                    continue;
                };
                let group = chat_crypto::state(conn, &gid)?;
                chat.group = Some(gid);
                chat.creator = Some(MemberId(creator.clone()));
                chat.peer = Some(MemberId(creator));
                chat.log = Some(LogRef {
                    log: group.log,
                    read: group.read,
                    write: group.write.ok_or_else(invalid)?,
                });
                chat.stage = Stage::Ready;
                return state.save(conn);
            }
            // The creator can answer until the code expires. After one
            // more day, the chat stops waiting.
            if expires_at + WELCOME_WAIT <= now()? {
                super::join::close_attempt(chat);
                chat.problem = Some(Problem::NoAnswer);
                state.save(conn)?;
            }
            Ok(())
        })
    }

    /// Sends the first fetch of each ready chat of a gateway together,
    /// so that a pass waits one round trip for each gateway, not one for
    /// each chat. `read_log` takes these replies.
    fn fetch_ready_logs(&mut self) -> Result<()> {
        let state = self.state()?;
        let mut logs: std::collections::BTreeMap<
            super::gateway::GatewayId,
            Vec<(im_wire::LogId, Token, u64)>,
        > = std::collections::BTreeMap::new();
        for chat in &state.chats {
            let (Stage::Ready, Some(log)) = (&chat.stage, &chat.log)
            else {
                continue;
            };
            logs.entry(chat.gateway).or_default().push((
                log.log.clone(),
                log.read.clone(),
                chat.cursor,
            ));
        }
        for (gateway, one) in super::comeback::logs(&state) {
            let log = (one.log, one.read, one.after);
            logs.entry(gateway).or_default().push(log);
        }
        for (gateway, logs) in logs {
            self.mailboxes.fetch_together(&state, gateway, &logs);
        }
        Ok(())
    }

    pub(super) fn read_log(&mut self, id: &str) -> Result<()> {
        loop {
            let state = self.state()?;
            let index = state.chat_index(id)?;
            let chat = &state.chats[index];
            let log = chat.log.clone().ok_or_else(invalid)?;
            let cursor = chat.cursor;
            let kept = self.mailboxes.take_fetched(
                chat.gateway,
                &log.log,
                cursor,
            );
            let reply = match kept {
                Some(reply) => reply,
                None => self
                    .mailboxes
                    .get(&state, chat.gateway)?
                    .request(Operation::Fetch {
                        log: log.log,
                        read: log.read,
                        after: cursor,
                        limit: MAX_FETCH,
                    })?,
            };
            let Reply::Records { records, oldest } = reply else {
                return Err(anyhow!("unexpected service response"));
            };
            let missed = cursor > 0 && oldest > cursor + 1;
            let count = records.len();
            // A reply with nothing new changes nothing: no save, so a
            // quiet pass does not serialize the whole state.
            if count == 0 && !missed && chat.unexplained.is_empty() {
                return Ok(());
            }
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let chat = &mut state.chats[index];
                let group = chat.kind == crate::group::GroupKind::Group;
                if missed && group {
                    // The chain has a hole, so this member stops history
                    // checks; the group goes on working for it.
                    chat.problem = Some(Problem::MissedHistory);
                    chat.chain_broken = true;
                } else if missed {
                    chat.problem = Some(Problem::RetentionExpired);
                }
                for record in &records {
                    if group {
                        super::chain::advance(
                            &mut state.chats[index],
                            record,
                        );
                    }
                    receive(conn, &mut state, index, record)?;
                }
                if group && count < MAX_FETCH as usize {
                    super::chain::settle(&mut state.chats[index]);
                }
                state.save(conn)
            })?;
            if count < MAX_FETCH as usize {
                return Ok(());
            }
        }
    }
}

use super::join::WELCOME_WAIT;

// The list that a chat should get now: the gateway of the chat is
// registered, and its list has a counter that the chat did not get.
fn wants_keys(state: &State, index: usize) -> Option<SignedKeyList> {
    let chat = &state.chats[index];
    let gateway = state.gateway(chat.gateway).ok()?;
    let list = gateway.list.as_ref()?;
    (may_send(chat)
        && gateway.registration.is_some()
        && list.counter > chat.keys_sent
        && state.outbox.len() < MAX_OUTBOX)
        .then(|| list.clone())
}

// Whether the service refused a request as busy or full.
fn busy(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Unavailable | Code::Quota))
    )
}

// Whether a writer can send to a chat now.
pub(super) fn may_send(chat: &Chat) -> bool {
    let group = chat.kind == crate::group::GroupKind::Group;
    chat.ready()
        && !chat.departing
        && !chat.lost
        && !chat.replaced
        && chat.candidate.is_none()
        && chat.log.is_some()
        && (!group || (chat.writable && chat.group_state.is_some()))
}

// Whether a chat is ready for its caps record and has sent none, or
// sent one that does not name each cap of this build.
fn wants_caps(state: &State, index: usize) -> bool {
    let chat = &state.chats[index];
    let sent = chat.caps_sent
        && own_caps().all(|name| chat.caps_names.contains(name));
    may_send(chat) && !sent && state.outbox.len() < MAX_OUTBOX
}

// Whether a chat can take an own commit now. A reader makes none.
fn wants_update(state: &State, index: usize) -> bool {
    let chat = &state.chats[index];
    may_send(chat) && chat.pending_commit.is_none()
}

// Saves an update of the own leaf as the pending commit when the leaf
// lacks `im.device.v1`. A lost commit is made again in a later sync.
fn start_update(
    conn: &rusqlite::Connection,
    chat: &mut Chat,
) -> Result<bool> {
    let gid = chat.group.clone().ok_or_else(invalid)?;
    if chat_crypto::own_leaf_ready(conn, &gid)? {
        return Ok(false);
    }
    let signer = load_signer(conn, chat.own_leaf())?;
    let made = if chat.kind == crate::group::GroupKind::Group {
        chat_crypto::update_group_capabilities(conn, &gid, &signer)
    } else {
        chat_crypto::update_capabilities(conn, &gid, &signer)
    };
    let commit = match made {
        Ok(commit) => commit,
        Err(error) if error.is::<rusqlite::Error>() => return Err(error),
        Err(_) => return Ok(false),
    };
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit)?,
        seq: None,
        welcome: None,
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(Vec::new()),
        device: None,
        rekey: None,
        returned: None,
        title: None,
    });
    Ok(true)
}

// Merges the own pending commit of a direct chat, which is this record
// of the log. With no pending commit it does nothing, so a second copy
// of the commit in the log changes nothing.
fn merge_own(
    conn: &rusqlite::Connection,
    state: &mut State,
    index: usize,
    record: &im_wire::Record,
) -> Result<()> {
    let chat = &mut state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    if chat.pending_commit.is_none()
        || !chat_crypto::pending_commit(conn, &gid)?
    {
        return Ok(());
    }
    let before = super::direct_tokens::leaves(conn, chat)?;
    chat_crypto::merge_pending(conn, &gid)?;
    let pending = chat.pending_commit.take().ok_or_else(invalid)?;
    let returned = pending.returned.as_ref();
    super::bring_back::after_commit(conn, chat, returned)?;
    chat.refresh_devices(conn)?;
    let after = super::direct_tokens::leaves(conn, chat)?;
    if returned.is_some() {
        super::direct_tokens::start_by_itself(state, index)?;
    } else if pending.rekey.is_none() && !before.is_subset(&after) {
        // A rekey changes the own leaf, but removes no device.
        super::direct_tokens::start(state, index)?;
    }
    // The log accepted the add, so the welcome can go.
    let at = (record.seq, record.stored_at);
    super::transfer::added(conn, state, index, &pending, at)?;
    super::bring_back::merged_return(conn, state, index, &pending, at)?;
    if let Some(leaf) = pending.rekey {
        super::adopt::rekeyed(conn, state, index, leaf)?;
    }
    Ok(())
}

// Handles one log record. A record that cannot be read is skipped, so
// that it cannot stop the records after it.
fn receive(
    conn: &rusqlite::Connection,
    state: &mut State,
    index: usize,
    record: &im_wire::Record,
) -> Result<()> {
    if state.chats[index].kind == crate::group::GroupKind::Group {
        return super::group::receive_group(conn, state, index, record);
    }
    let chat = &mut state.chats[index];
    chat.cursor = chat.cursor.max(record.seq);
    let (Some(gid), Some(peer), Some(creator)) =
        (chat.group.clone(), chat.peer.clone(), chat.creator.clone())
    else {
        return Ok(());
    };
    // After a peer key change, nothing from this chat counts as the peer.
    if chat.candidate.is_some() {
        return Ok(());
    }
    // An own commit merges only as the first valid commit of its epoch.
    if chat.is_pending_commit(record) {
        return merge_own(conn, state, index, record);
    }
    if chat.own_records.contains(&record.seq) {
        super::asks::own_record(chat, record.seq, record.stored_at);
        return Ok(());
    }
    let Some(payload) = &record.payload else {
        return Ok(());
    };
    if super::bring_back::note_record(conn, chat, record)? {
        return Ok(());
    }
    let opened = chat_crypto::open_devices(
        conn,
        &gid,
        &chat.own.0,
        &peer.0,
        &creator.0,
        payload.data(),
    );
    let sender = opened
        .as_ref()
        .map(|opened| opened.text.as_ref().map(|(_, from, _)| from));
    if super::comeback::judge(conn, state, index, record, sender)? {
        return Ok(());
    }
    let chat = &mut state.chats[index];
    let (plaintext, sender, leaf) = match opened {
        Ok(OpenedDirect { text: Some(text), .. }) => text,
        // MLS drops an own pending commit when another commit merges.
        Ok(OpenedDirect { text: None, devices, returned }) => {
            chat.pending_commit = None;
            super::bring_back::after_commit(
                conn,
                chat,
                returned.as_ref(),
            )?;
            chat.refresh_devices(conn)?;
            let commit = (record.seq, record.stored_at);
            if let Some(root) = &returned {
                chat.note_return(root, commit);
                return super::direct_tokens::start_by_itself(
                    state, index,
                );
            }
            chat.note_devices(&devices, commit, 0);
            // A removed device kept the tokens: the holder of the
            // manage token rotates them.
            if super::direct_tokens::lost_leaf(&devices) {
                super::direct_tokens::start(state, index)?;
            }
            return Ok(());
        }
        Err(error) if error.is::<chat_crypto::SelfRemoved>() => {
            // A removed device skips the commit, as any bad record.
            if super::transfer::detects_loss(state, index) {
                super::transfer::lost(state, index)?;
            }
            return Ok(());
        }
        Err(error) if error.is::<chat_crypto::ReplacedByReturn>() => {
            return super::transfer::replaced(conn, state, index);
        }
        Err(error) => {
            if let Some(change) = error.downcast_ref::<KeyChange>() {
                chat.candidate = Some(change.candidate.clone());
                chat.verified = None;
            }
            if error.is::<rusqlite::Error>() {
                return Err(error);
            }
            return Ok(());
        }
    };
    // A record of another device of this person.
    let mine = sender == chat.own;
    if is_newer(&plaintext) {
        chat.add_newer(sender, record.seq, record.stored_at);
        return Ok(());
    }
    match decode(&plaintext) {
        Ok(App::Text { version, message_id, text, timestamp, .. }) => {
            if !valid_text(version, &text) {
                return Ok(());
            }
            let id = message_id.encode();
            if chat.messages.iter().any(|message| message.id == id) {
                return Ok(());
            }
            chat.messages.push(History {
                id,
                outgoing: mine,
                text,
                timestamp,
                delivery: if mine {
                    Delivery::ServerAccepted
                } else {
                    Delivery::PeerReceived
                },
                sender: None,
                seq: Some(record.seq),
                record_token: None,
                deleted: false,
                event: None,
            });
            // The device that wrote the text needs no receipt.
            if mine {
                return Ok(());
            }
            // A failed receipt must not stop later records.
            let Ok(receipt) = seal(
                conn,
                chat,
                &App::Receipt { version: 1, acknowledged: message_id },
            ) else {
                return Ok(());
            };
            let chat_id = chat.id.clone();
            if state.outbox.len() < MAX_OUTBOX {
                state.outbox.push(Outgoing {
                    chat: chat_id,
                    payload: receipt,
                    purpose: Purpose::Receipt,
                    to: None,
                    record_hash: None,
                    attempted: false,
                    joiner: None,
                });
            }
        }
        // A receipt from an own device is no delivery.
        Ok(App::Receipt { acknowledged, .. }) if !mine => {
            let id = acknowledged.encode();
            // A change copies the entry and writes its chunk, so only a
            // new value goes in.
            let at = chat.messages.iter().position(|message| {
                message.outgoing
                    && message.id == id
                    && message.delivery != Delivery::PeerReceived
            });
            if let Some(at) = at {
                chat.messages.entry_mut(at).delivery =
                    Delivery::PeerReceived;
            }
        }
        Ok(App::Delete { message_id, .. }) => {
            super::delete::receive(
                chat,
                &message_id,
                if mine {
                    super::delete::Actor::Own
                } else {
                    super::delete::Actor::Peer
                },
            );
        }
        Ok(App::Left { version: 1 }) if chat.ready() && !mine => {
            chat.messages.push(History {
                id: format!("event-{}-0", record.seq),
                outgoing: false,
                text: String::new(),
                timestamp: record.stored_at,
                delivery: Delivery::PeerReceived,
                sender: None,
                seq: None,
                record_token: None,
                deleted: false,
                event: Some(GroupEvent::PeerLeft),
            });
            // The history stays until the person deletes the chat too.
            chat.stage = Stage::Closed;
            chat.problem = Some(Problem::PeerLeft);
            let chat_id = chat.id.clone();
            state.outbox.retain(|item| item.chat != chat_id);
        }
        Ok(App::Caps { version, caps }) => {
            if Some(&sender) == chat.peer.as_ref() {
                chat.note_caps(&sender, caps_support(version, &caps));
            }
        }
        Ok(App::Keys { version: 1, list }) if !mine => {
            let (chat_id, gateway) = (chat.id.clone(), chat.gateway);
            if let Some(entry) =
                state.gateways.iter_mut().find(|g| g.id == gateway)
            {
                super::keycheck::tell(entry, &chat_id, list);
            }
        }
        Ok(
            app @ (App::AccessAsk { .. }
            | App::AccessOffer { .. }
            | App::AccessGrant { .. }
            | App::AccessRefuse { .. }
            | App::AccessCancel { .. }),
        ) => {
            let ended = super::asks::receive(
                chat,
                &sender,
                &leaf,
                app,
                record.stored_at,
            )?;
            if let Some(ended) = ended {
                super::asks::drop_unsent(state, index, &ended);
            }
        }
        Ok(App::DirectAccess { version, to, sealed })
            if to == *chat.own_leaf() =>
        {
            super::direct_tokens::receive(
                conn,
                chat,
                &sender,
                version,
                sealed.data(),
            )?;
        }
        Ok(
            App::Access { .. }
            | App::DirectAccess { .. }
            | App::Left { .. }
            | App::Receipt { .. }
            | App::Keys { .. },
        )
        | Err(_) => {}
    }
    Ok(())
}

// The bounds of an incoming text, as for an own text.
pub(super) fn valid_text(version: u16, text: &str) -> bool {
    version == 1 && !text.is_empty() && text.len() <= MAX_TEXT
}

#[cfg(test)]
mod own_device;

#[cfg(test)]
mod tests {
    use super::valid_text;
    use crate::client::state::{caps_support, decode};
    use serde::Deserialize;

    // An old client: the same tag setup, but no `Caps` variant.
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    #[allow(dead_code)]
    enum OldApp {
        Left { version: u16 },
    }

    #[test]
    fn an_old_client_skips_caps() {
        let caps = br#"{"kind":"caps","version":1,"caps":["devices-v1"]}"#;
        // `receive` ignores a failed decode in its `Err(_)` arm.
        assert!(serde_json::from_slice::<OldApp>(caps).is_err());
        assert!(decode(caps).is_ok());
    }

    #[test]
    fn caps_with_too_many_names_are_skipped() {
        let names = |n: usize| vec!["devices-v1".to_owned(); n];
        assert!(caps_support(1, &names(16)).is_some());
        assert_eq!(caps_support(1, &names(17)), None);
        assert_eq!(caps_support(1, &["x".repeat(33)]), None);
        assert_eq!(caps_support(2, &names(1)), None);
        assert_eq!(
            caps_support(1, &["other".to_owned()]),
            Some(["other".to_owned()].into())
        );
    }

    #[test]
    fn incoming_text_must_be_version_one_and_in_bounds() {
        assert!(valid_text(1, "hello"));
        assert!(!valid_text(2, "hello"));
        assert!(!valid_text(1, ""));
        assert!(!valid_text(1, &"x".repeat(im_wire::MAX_TEXT + 1)));
        assert!(valid_text(1, &"x".repeat(im_wire::MAX_TEXT)));
    }
}
