//! Chat tokens: the stock of a gateway, payment of a new log, refill,
//! and the signed key list. The server is the guard of one use: a token
//! leaves the stock only after the server answers.

use super::{
    enrollment_error,
    gateway::{Gateway, GatewayId, MakingRight, SeenKey},
    hash,
    keycheck::{check_list, named_split},
    state::{now, token, Chat, Stage, State},
    transfer, AccessProblem, Client, ClientProblem, ConnectionInfo,
    Problem, RedeemProblem,
};
use crate::{
    group::{GroupKind, LogRef},
    mailbox::ServiceError,
};
use anyhow::{anyhow, ensure, Result};
use im_token::{blind, finalize_batch, BlindState};
use im_wire::{
    features, AccessRight, AccessToken, Blinded, Code, Evaluated, KeyId,
    Operation, Proof, PublicKey, Reply, Token, TokenKind,
};
use rand::rngs::OsRng;
use std::time::{Duration, Instant};

/// A refill starts when the stock is under this count.
const REFILL_UNDER: usize = 10;
/// A gateway that names a larger batch is not believed.
const MAX_BATCH: u32 = 500;
/// A log is paid again at most this many times.
const MORE_ROUNDS: usize = 3;

/// The life of the right of a personal invitation code.
pub const PERSONAL_LIFE: u64 = 24 * 3600;
/// The life of the right of a grant in a chat.
pub const GRANT_LIFE: u64 = 7 * 24 * 3600;
/// The longest life that `MakeRight` takes.
const MAX_LIFE: u64 = 30 * 24 * 3600;
/// A balance that is younger than this is not read again.
const BALANCE_FRESH: Duration = Duration::from_secs(3600);

/// The last `Balance` reply of a gateway and when it came.
pub(super) struct Balance {
    pub invite: u32,
    pub next_at: u64,
    /// The registration waits for its first invitation: the delay of
    /// a person who joined by an invitation.
    pub delayed: bool,
    at: Instant,
}

/// The key IDs that a right names.
pub(super) struct Named {
    pub chat: KeyId,
    pub invite: KeyId,
    pub chat_start: u64,
    pub invite_start: u64,
}

/// What pays for one new log.
pub(super) enum Pay {
    /// The first token of the stock. It stays there until the server
    /// answers.
    Token(AccessToken),
    Enrollment(Token),
}

fn invalid() -> anyhow::Error {
    ClientProblem(Problem::Invalid).into()
}

/// The error of a gateway that a key list halted.
fn halted() -> anyhow::Error {
    ClientProblem(Problem::NoAccess).into()
}

/// Whether the error says that a gateway is halted.
pub(super) fn halts(error: &anyhow::Error) -> bool {
    Problem::from_error(error) == Some(Problem::NoAccess)
}

fn unexpected() -> anyhow::Error {
    anyhow!("unexpected service response")
}

/// The code of an answer of the server, if the error is one.
fn code_of(error: &anyhow::Error) -> Option<Code> {
    error.downcast_ref::<ServiceError>().map(|error| error.0)
}

/// The listed chat key with the greatest start. The client clock does
/// not decide which key is current.
fn current(keys: &[SeenKey]) -> Option<&SeenKey> {
    current_of(keys, TokenKind::Chat)
}

/// The listed key of `kind` with the greatest start.
fn current_of(keys: &[SeenKey], kind: TokenKind) -> Option<&SeenKey> {
    keys.iter()
        .filter(|key| key.kind == kind)
        .max_by_key(|key| key.starts_at)
}

fn same(left: &AccessToken, right: &AccessToken) -> bool {
    left.key == right.key && left.token == right.token
}

fn blinds(count: usize) -> Result<(Vec<Blinded>, Vec<BlindState>)> {
    let mut blinded = Vec::with_capacity(count);
    let mut states = Vec::with_capacity(count);
    for _ in 0..count {
        let (one, state) = blind(&mut OsRng)?;
        blinded.push(one);
        states.push(state);
    }
    Ok((blinded, states))
}

/// What a request for a join box of a log carries. A log that a token
/// paid for takes boxes with no payment. A log of unknown payment
/// takes the enrollment; with no enrollment the server decides.
pub(super) fn box_payment(
    state: &State,
    gateway: GatewayId,
    paid: bool,
) -> Result<Option<Token>> {
    if paid {
        return Ok(None);
    }
    let entry = state.gateway(gateway)?;
    match (&entry.enrollment, &entry.registration) {
        (Some(enrollment), _) => Ok(Some(enrollment.clone())),
        (None, Some(_)) => Ok(None),
        (None, None) => state.enrollment(gateway).map(|e| Some(e.clone())),
    }
}

impl State {
    /// Fails when the profile has no way to pay on this gateway.
    pub fn access(&self, id: GatewayId) -> Result<()> {
        if self.gateway(id)?.registration.is_some() {
            return Ok(());
        }
        self.enrollment(id).map(|_| ())
    }
}

impl State {
    /// Fails when the profile cannot make invitations on this gateway:
    /// with no access at all, the no-access problem; with an enrollment
    /// only, the problem of a missing registration.
    pub fn registered(&self, id: GatewayId) -> Result<()> {
        self.access(id)?;
        ensure!(
            self.gateway(id)?.registration.is_some(),
            AccessProblem::NoRegistration
        );
        Ok(())
    }
}

impl Client {
    fn ask(
        &mut self,
        gateway: GatewayId,
        operation: Operation,
    ) -> Result<Reply> {
        let state = self.state()?;
        self.mailboxes.get(&state, gateway)?.request(operation)
    }

    fn update(
        &mut self,
        gateway: GatewayId,
        change: impl FnOnce(&mut Gateway),
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            change(state.gateway_mut(gateway)?);
            state.save(conn)
        })
    }

    /// Gives what pays for one new log. With a registration it fills
    /// the stock first when the stock is low.
    pub(super) fn pay(&mut self, gateway: GatewayId) -> Result<Pay> {
        let state = self.state()?;
        let entry = state.gateway(gateway)?;
        // A halted gateway takes no token, but its enrollment still pays.
        let halt = entry.halted.is_some();
        if entry.registration.is_none()
            || (halt && entry.enrollment.is_some())
        {
            return state
                .enrollment(gateway)
                .map(|enrollment| Pay::Enrollment(enrollment.clone()));
        }
        if halt {
            return Err(halted());
        }
        if entry.chat.len() < REFILL_UNDER {
            if let Err(error) = self.refill(gateway) {
                let state = self.state()?;
                let entry = state.gateway(gateway)?;
                // A halt in the refill stops the tokens, but the
                // enrollment still pays.
                if entry.halted.is_some() {
                    return match &entry.enrollment {
                        Some(enrollment) => {
                            Ok(Pay::Enrollment(enrollment.clone()))
                        }
                        None => Err(error),
                    };
                }
                // Any other error leaves the stock in use.
                if entry.chat.is_empty() {
                    return Err(error);
                }
            }
        }
        let state = self.state()?;
        match state.gateway(gateway)?.chat.first() {
            Some(token) => Ok(Pay::Token(token.clone())),
            None => Err(ClientProblem(Problem::ChatLimit).into()),
        }
    }

    /// Takes the answer of the server to a paid request into account.
    /// Gives true when the request should be paid again.
    pub(super) fn settle(
        &mut self,
        gateway: GatewayId,
        pay: &Pay,
        result: &Result<Reply>,
    ) -> Result<bool> {
        let Pay::Token(spent) = pay else {
            return Ok(false);
        };
        let code = result.as_ref().err().and_then(code_of);
        // A network error or `Unavailable` keeps the token: the server
        // may not have spent it.
        let dead = matches!(
            code,
            Some(Code::Conflict | Code::Unauthorized | Code::Expired)
        );
        if result.is_ok() || dead {
            self.update(gateway, |entry| {
                entry.chat.retain(|token| !same(token, spent));
            })?;
        }
        if code == Some(Code::Expired) {
            self.refresh_keys(gateway)?;
        }
        Ok(dead)
    }

    /// Creates a server log. The client keeps the tokens and the server
    /// keeps only their hashes. The last value tells if a token paid.
    pub(super) fn create_log(
        &mut self,
        gateway: GatewayId,
        kind: im_wire::LogKind,
    ) -> Result<(LogRef, Token, bool)> {
        let read = token()?;
        let write = token()?;
        let manage = token()?;
        let mut round = 0;
        loop {
            let pay = self.pay(gateway)?;
            let (enrollment, paid) = match &pay {
                Pay::Token(paid) => (None, Some(paid.clone())),
                Pay::Enrollment(enrollment) => {
                    (Some(enrollment.clone()), None)
                }
            };
            let result = self.ask(
                gateway,
                Operation::CreateLog {
                    enrollment,
                    token: paid,
                    read_hash: hash(&read),
                    write_hash: hash(&write),
                    manage_hash: hash(&manage),
                    // A chat log has the frame of before.
                    kind: (kind != im_wire::LogKind::Chat).then_some(kind),
                },
            );
            let again = self.settle(gateway, &pay, &result)?;
            round += 1;
            if again && round <= MORE_ROUNDS {
                continue;
            }
            let paid = matches!(pay, Pay::Token(_));
            let reply = if paid && again {
                // The tokens of the rounds were all refused.
                return Err(invalid());
            } else if paid {
                result?
            } else {
                result.map_err(enrollment_error)?
            };
            let Reply::Log { log } = reply else {
                return Err(unexpected());
            };
            return Ok((LogRef { log, read, write }, manage, paid));
        }
    }

    /// Reads the signed key list. `check_list` decides: the list must
    /// be signed by the certificate of the pin, each public key must
    /// hash to its ID, and the list must agree with the held list and
    /// with the lists that peers told. A list that does not halts the
    /// gateway. Tokens of keys that are gone leave the stock; tokens of
    /// old keys are exchanged for tokens of the current key.
    pub(super) fn refresh_keys(
        &mut self,
        gateway: GatewayId,
    ) -> Result<()> {
        if self.state()?.gateway(gateway)?.halted.is_some() {
            return Err(halted());
        }
        let reply = self.ask(gateway, Operation::TokenKeys {})?;
        // The halt is saved even when the list is refused.
        let result = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let entry = state.gateway_mut(gateway)?;
            let result = read_keys(reply, entry).map(|batch| {
                let seen = entry.keys.clone();
                entry.chat.retain(|token| {
                    seen.iter().any(|key| {
                        key.kind == TokenKind::Chat && key.id == token.key
                    })
                });
                entry.invite.retain(|token| {
                    seen.iter().any(|key| {
                        key.kind == TokenKind::Invite
                            && key.id == token.key
                    })
                });
                entry.batch = batch;
            });
            state.save(conn)?;
            Ok(result)
        })?;
        result?;
        self.keyed.insert(gateway);
        self.exchange_old(gateway)
    }

    /// Lifts the halt of a gateway and drops the held and told lists.
    /// The next key list of the gateway is the new base. A person does
    /// this when a gateway came back from a backup, so that its counter
    /// went down.
    pub fn resume_gateway(&mut self, id: GatewayId) -> Result<()> {
        // The chats tell the new list, whatever its counter.
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let entry = state.gateway_mut(id)?;
            entry.halted = None;
            entry.list = None;
            entry.told = None;
            for chat in &mut state.chats {
                if chat.gateway == id {
                    chat.keys_sent = 0;
                }
            }
            state.save(conn)
        })?;
        self.keyed.remove(&id);
        Ok(())
    }

    /// Exchanges the tokens of listed keys that are not current.
    fn exchange_old(&mut self, gateway: GatewayId) -> Result<()> {
        let state = self.state()?;
        let entry = state.gateway(gateway)?;
        if entry.halted.is_some() {
            return Ok(());
        }
        let Some(latest) = current(&entry.keys).map(|key| key.id) else {
            return Ok(());
        };
        let old: Vec<AccessToken> = entry
            .chat
            .iter()
            .filter(|token| token.key != latest)
            .cloned()
            .collect();
        for part in old.chunks(entry.batch.max(1) as usize) {
            self.exchange(gateway, part)?;
        }
        Ok(())
    }

    fn exchange(
        &mut self,
        gateway: GatewayId,
        old: &[AccessToken],
    ) -> Result<()> {
        let (blinded, states) = blinds(old.len())?;
        let result = self.ask(
            gateway,
            Operation::Exchange {
                kind: TokenKind::Chat,
                tokens: old.to_vec(),
                blinded,
            },
        );
        let (evaluated, proof, key) = match result {
            Ok(Reply::Issued { evaluated, proof, key }) => {
                (evaluated, proof, key)
            }
            Ok(_) => return Err(unexpected()),
            // A token that the server spent before (a lost reply) fails
            // the whole exchange: test each token alone, and drop the
            // ones that the server refuses.
            Err(error)
                if matches!(
                    code_of(&error),
                    Some(
                        Code::Conflict
                            | Code::Unauthorized
                            | Code::Expired
                    )
                ) =>
            {
                if let [dead] = old {
                    return self.update(gateway, |entry| {
                        entry.chat.retain(|token| !same(token, dead));
                    });
                }
                return old.iter().try_for_each(|one| {
                    self.exchange(gateway, std::slice::from_ref(one))
                });
            }
            Err(error) => return Err(error),
        };
        let state = self.state()?;
        let public = current(&state.gateway(gateway)?.keys)
            .filter(|current| current.id == key)
            .map(|current| current.public.clone())
            .ok_or_else(invalid)?;
        let fresh = open(states, &evaluated, &proof, &public, key)?;
        self.update(gateway, |entry| {
            entry
                .chat
                .retain(|token| !old.iter().any(|gone| same(token, gone)));
            entry.chat.extend(fresh);
        })
    }

    /// The public key of the current chat key, if `key` is it.
    fn current_public(
        &self,
        gateway: GatewayId,
        key: KeyId,
    ) -> Result<Option<PublicKey>> {
        let state = self.state()?;
        Ok(current(&state.gateway(gateway)?.keys)
            .filter(|current| current.id == key)
            .map(|current| current.public.clone()))
    }

    /// Asks for a batch of new chat tokens. A budget that is too small
    /// for the batch halves the batch; a refusal of one token ends the
    /// attempts for this process.
    pub(super) fn refill(&mut self, gateway: GatewayId) -> Result<()> {
        if self.dry.contains(&gateway) {
            return Ok(());
        }
        if self.state()?.gateway(gateway)?.halted.is_some() {
            return Err(halted());
        }
        let Some(secret) =
            self.state()?.gateway(gateway)?.registration.clone()
        else {
            return Err(ClientProblem(Problem::NoAccess).into());
        };
        if !self.keyed.contains(&gateway) {
            self.refresh_keys(gateway)?;
        }
        let mut count = self.state()?.gateway(gateway)?.batch.max(1);
        loop {
            let (blinded, states) = blinds(count as usize)?;
            let result = self.ask(
                gateway,
                Operation::Issue {
                    secret: secret.clone(),
                    kind: TokenKind::Chat,
                    blinded,
                },
            );
            match result {
                Ok(Reply::Issued { evaluated, proof, key }) => {
                    let mut public = self.current_public(gateway, key)?;
                    if public.is_none() {
                        self.refresh_keys(gateway)?;
                        public = self.current_public(gateway, key)?;
                    }
                    let public = public.ok_or_else(invalid)?;
                    let fresh =
                        open(states, &evaluated, &proof, &public, key)?;
                    return self.update(gateway, |entry| {
                        entry.chat.extend(fresh)
                    });
                }
                Ok(_) => return Err(unexpected()),
                Err(error) if code_of(&error) == Some(Code::Quota) => {
                    if count <= 1 {
                        self.dry.insert(gateway);
                        return Ok(());
                    }
                    count /= 2;
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Deletes the log of a chat on its gateway and puts the token that
    /// the gateway gives back into the stock. It runs on the device
    /// that deletes the chat, and only when this device paid the log
    /// and holds its manage token, the gateway has a registration and
    /// is not halted, and nobody else reads the log. Otherwise the log
    /// lives on and no place returns. Gives true when a token came
    /// back.
    pub(super) fn refund(&mut self, chat: &Chat) -> Result<bool> {
        let (true, Some(log), Some(manage)) =
            (chat.paid, &chat.log, &chat.manage)
        else {
            return Ok(false);
        };
        let alone = match (&chat.group_state, chat.kind) {
            (Some(group), kind) if kind != GroupKind::Direct => {
                group.roles.keys().all(|member| *member == chat.own)
            }
            _ => {
                matches!(chat.stage, Stage::Creating { .. })
                    || chat.problem == Some(Problem::PeerLeft)
            }
        };
        if !alone || chat.devices_of(&chat.own) > 1 {
            return Ok(false);
        }
        self.delete_log(chat.gateway, log, manage)
    }

    /// Deletes a log and puts the token that the gateway gives back
    /// into the stock. Gives false, with no request, when the gateway
    /// has no registration or is halted: the log lives on then.
    pub(super) fn delete_log(
        &mut self,
        gateway: GatewayId,
        log: &LogRef,
        manage: &Token,
    ) -> Result<bool> {
        let state = self.state()?;
        let entry = state.gateway(gateway)?;
        if entry.registration.is_none() || entry.halted.is_some() {
            return Ok(false);
        }
        let (mut blinded, states) = blinds(1)?;
        let reply = self.ask(
            gateway,
            Operation::DeleteLog {
                log: log.log.clone(),
                manage: manage.clone(),
                blinded: blinded.remove(0),
            },
        )?;
        let Reply::Refunded { evaluated, proof, key } = reply else {
            return Err(unexpected());
        };
        let mut public = self.current_public(gateway, key)?;
        if public.is_none() {
            self.refresh_keys(gateway)?;
            public = self.current_public(gateway, key)?;
        }
        let public = public.ok_or_else(invalid)?;
        let fresh = open(states, &[evaluated], &proof, &public, key)?;
        self.update(gateway, |entry| entry.chat.extend(fresh))?;
        Ok(true)
    }

    /// Takes back a log that a token paid and that no chat holds,
    /// because the request after it failed. It is best effort: the
    /// error of the request stays the error of the caller, and a
    /// failure here changes nothing. A crash before this point still
    /// loses the place.
    pub(super) fn drop_new_log(
        &mut self,
        gateway: GatewayId,
        log: &LogRef,
        manage: &Token,
        paid: bool,
    ) {
        if paid {
            let _ = self.delete_log(gateway, log, manage);
        }
    }

    /// Refreshes the key list of each registered gateway whose current
    /// chat key ended by the client clock.
    pub(super) fn refresh_due(&mut self) -> Result<()> {
        let state = self.state()?;
        let now = now()?;
        let mut first = None;
        for entry in &state.gateways {
            let ended =
                current(&entry.keys).is_some_and(|key| now > key.ends_at);
            if entry.registration.is_none()
                || entry.halted.is_some()
                || !ended
            {
                continue;
            }
            // A halt is the result of a refresh, not an error of a pass.
            if let Err(error) = self.refresh_keys(entry.id) {
                if !halts(&error) {
                    first.get_or_insert(error);
                }
            }
        }
        first.map_or(Ok(()), Err)
    }
}

/// Checks the answer to `TokenKeys` and puts the list in `gateway`
/// when `check_list` takes it. Gives the batch size. A list that the
/// check refuses halts `gateway`.
fn read_keys(reply: Reply, gateway: &mut Gateway) -> Result<u32> {
    let Reply::TokenKeys { list, publics, batch } = reply else {
        return Err(unexpected());
    };
    if batch == 0 || batch > MAX_BATCH {
        return Err(invalid());
    }
    check_list(gateway, list, &publics).map_err(|_| halted())?;
    Ok(batch)
}

/// What a gateway gave for a voucher. It holds the secret of the
/// registration, so it has no `Debug`.
struct Redeemed {
    secret: Token,
    /// The gateway after `check_list` took the list.
    checked: Gateway,
    batch: u32,
    tokens: Vec<AccessToken>,
}

impl Redeemed {
    /// Puts the registration, the keys, and the stock in a gateway.
    /// The secret is no longer pending.
    fn apply(self, gateway: &mut Gateway) {
        gateway.registration = Some(self.secret);
        gateway.pending = None;
        gateway.chat = self.tokens;
        gateway.list = self.checked.list;
        gateway.told = self.checked.told;
        gateway.keys = self.checked.keys;
        gateway.batch = self.batch;
    }
}

/// The key list of a gateway, read on a copy before a right is used.
struct Keys {
    checked: Gateway,
    batch: u32,
    public: SeenKey,
}

impl Keys {
    fn redeemed(
        &self,
        secret: Token,
        tokens: Vec<AccessToken>,
    ) -> Redeemed {
        Redeemed {
            secret,
            checked: self.checked.clone(),
            batch: self.batch,
            tokens,
        }
    }
}

/// The problem of a refused `Redeem`.
fn redeem_error(error: anyhow::Error) -> anyhow::Error {
    match code_of(&error) {
        Some(Code::Unauthorized) => RedeemProblem::Invalid.into(),
        Some(Code::Conflict) => RedeemProblem::Used.into(),
        Some(Code::Quota) => RedeemProblem::Full.into(),
        Some(Code::Expired) => RedeemProblem::Ended.into(),
        // The reply did not come: the server may have used the right.
        None => RedeemProblem::Lost.into(),
        _ => error,
    }
}

impl Client {
    /// Uses a voucher right on the gateway `id` of `state`. The state
    /// may hold the gateway only in memory. The secret of the
    /// registration is saved as `pending` before `Redeem` leaves, so a
    /// lost reply keeps the registration: the next try proves it with
    /// `Issue` and does not send the right. `extra` asks for one more
    /// token, for the self group. With `apart`, the `Redeem` and the
    /// `Issue` probe (they carry the secret of the registration) each go
    /// on a new connection that carries no other request, so that the
    /// server cannot link the registration to the chat traffic of the
    /// person by a connection. The first start passes false: no chat
    /// traffic exists on its shared connection yet.
    pub(super) fn redeem_voucher(
        &mut self,
        state: &State,
        id: GatewayId,
        right: Token,
        extra: bool,
        named: Option<&Named>,
        apart: bool,
    ) -> Result<()> {
        let keys = self.redeem_keys(state, id)?;
        if let Some(named) = named {
            // A right names the keys its maker saw. Another key of the
            // same kind and period is a split. The right is unsigned:
            // this stops the redeem and halts nothing.
            let split = named_split(
                &keys.checked,
                TokenKind::Chat,
                named.chat,
                named.chat_start,
            ) || named_split(
                &keys.checked,
                TokenKind::Invite,
                named.invite,
                named.invite_start,
            );
            if split {
                return Err(RedeemProblem::Split.into());
            }
        }
        let secret = match keys.checked.pending.clone() {
            Some(pending) => {
                if let Some(done) =
                    self.probe(state, id, &keys, &pending, apart)?
                {
                    return self.finish(state, id, done);
                }
                // The server does not know it: it is no registration.
                pending
            }
            None => {
                let secret = token()?;
                self.set_pending(state, id, Some(secret.clone()))?;
                secret
            }
        };
        let count = keys.batch as usize + usize::from(extra);
        let (blinded, states) = blinds(count)?;
        let operation =
            Operation::Redeem { right, secret: secret.clone(), blinded };
        let reply = self.secret_request(state, id, apart, operation);
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                return self.redeem_refused(
                    state, id, &keys, secret, error, apart,
                )
            }
        };
        let Reply::Registered { evaluated, proof, key } = reply else {
            return Err(unexpected());
        };
        // From here the registration exists: a failure keeps `pending`.
        if keys.public.id != key {
            return Err(invalid());
        }
        let tokens =
            open(states, &evaluated, &proof, &keys.public.public, key)?;
        self.finish(state, id, keys.redeemed(secret, tokens))
    }

    /// Reads and checks the key list on a copy. With no gateway entry
    /// yet, or before a right is spent, a bad list leaves no halt and
    /// no state, and the person sees `Invalid`.
    fn redeem_keys(
        &mut self,
        state: &State,
        id: GatewayId,
    ) -> Result<Keys> {
        let mut checked = state.gateway(id)?.clone();
        let mailbox = self.mailboxes.get(state, id)?;
        let batch = read_keys(
            mailbox.request(Operation::TokenKeys {})?,
            &mut checked,
        )
        .map_err(|error| {
            if checked.halted.is_some() {
                invalid()
            } else {
                error
            }
        })?;
        let public = current(&checked.keys).ok_or_else(invalid)?.clone();
        Ok(Keys { checked, batch, public })
    }

    /// Asks whether `secret` is a registration of the server, with an
    /// `Issue`. A good reply or `Quota` says yes: the result holds the
    /// batch, or no tokens when the budget is used. `Unauthorized`
    /// says no. Another error stops with its problem.
    fn probe(
        &mut self,
        state: &State,
        id: GatewayId,
        keys: &Keys,
        secret: &Token,
        apart: bool,
    ) -> Result<Option<Redeemed>> {
        let (blinded, states) = blinds(keys.batch as usize)?;
        let operation = Operation::Issue {
            secret: secret.clone(),
            kind: TokenKind::Chat,
            blinded,
        };
        let reply = self.secret_request(state, id, apart, operation);
        match reply {
            Ok(Reply::Issued { evaluated, proof, key }) => {
                if keys.public.id != key {
                    return Err(invalid());
                }
                let tokens = open(
                    states,
                    &evaluated,
                    &proof,
                    &keys.public.public,
                    key,
                )?;
                Ok(Some(keys.redeemed(secret.clone(), tokens)))
            }
            Ok(_) => Err(unexpected()),
            Err(error) => match code_of(&error) {
                Some(Code::Quota) => {
                    Ok(Some(keys.redeemed(secret.clone(), Vec::new())))
                }
                Some(Code::Unauthorized) => Ok(None),
                _ => Err(redeem_error(error)),
            },
        }
    }

    /// One request that carries the secret of a registration: on a new
    /// connection with `apart`, else on the shared one.
    fn secret_request(
        &mut self,
        state: &State,
        id: GatewayId,
        apart: bool,
        operation: Operation,
    ) -> Result<Reply> {
        if apart {
            self.mailboxes.apart(state, id)?.request(operation)
        } else {
            self.mailboxes.get(state, id)?.request(operation)
        }
    }

    /// The error of `Redeem`. `Conflict` may be our own earlier try.
    /// `Unauthorized` and `Quota` show that the server took nothing.
    fn redeem_refused(
        &mut self,
        state: &State,
        id: GatewayId,
        keys: &Keys,
        secret: Token,
        error: anyhow::Error,
        apart: bool,
    ) -> Result<()> {
        match code_of(&error) {
            Some(Code::Conflict) => {
                match self.probe(state, id, keys, &secret, apart)? {
                    Some(done) => self.finish(state, id, done),
                    None => {
                        self.set_pending(state, id, None)?;
                        Err(RedeemProblem::Used.into())
                    }
                }
            }
            Some(Code::Unauthorized | Code::Quota | Code::Expired) => {
                // Without this save the next try only asks once more.
                let _ = self.set_pending(state, id, None);
                Err(redeem_error(error))
            }
            _ => Err(redeem_error(error)),
        }
    }

    /// Saves `pending` of a gateway, and the gateway if it is new.
    fn set_pending(
        &mut self,
        state: &State,
        id: GatewayId,
        pending: Option<Token>,
    ) -> Result<()> {
        let connection = state.gateway(id)?.connection.clone();
        self.vault.transaction(|conn| {
            let mut stored = State::load(conn)?;
            ensure!(
                stored.add_gateway(connection)? == id,
                "gateway changed"
            );
            stored.gateway_mut(id)?.pending = pending;
            stored.save(conn)
        })
    }

    /// Saves the registration, the tokens, the keys, and the end of
    /// `pending` in one transaction.
    fn finish(
        &mut self,
        state: &State,
        id: GatewayId,
        redeemed: Redeemed,
    ) -> Result<()> {
        let pin = state.gateway(id)?.connection.pin.clone();
        self.vault.transaction(|conn| {
            let mut stored = State::load(conn)?;
            ensure!(
                stored.gateway_by_pin(&pin) == Some(id),
                "gateway changed"
            );
            redeemed.apply(stored.gateway_mut(id)?);
            // The other devices take the gateway and the registration.
            transfer::queue_gateway(&mut stored, id)?;
            stored.save(conn)
        })
    }
}

impl Client {
    /// Makes a one-time right on the gateway `gateway` that ends in
    /// `life` seconds. One invitation token pays. The secret of the
    /// right is saved before `MakeRight` leaves, so a restart after a
    /// lost reply sends the same hash and the same token. The right
    /// holds a secret, so the caller keeps it as a secret.
    pub fn make_right(
        &mut self,
        gateway: GatewayId,
        life: u64,
    ) -> Result<AccessRight> {
        ensure!(life > 0 && life <= MAX_LIFE, invalid());
        let state = self.state()?;
        self.need_feature(&state, gateway, features::MAKE_RIGHT)?;
        let entry = state.gateway(gateway)?;
        if entry.halted.is_some() {
            return Err(halted());
        }
        state.registered(gateway)?;
        if !self.keyed.contains(&gateway) {
            self.refresh_keys(gateway)?;
        }
        let at = now()?;
        // A right that ended is of no use to anyone: the server may
        // have deleted it.
        // A right of a grant in the outbox is not ours to drop.
        self.update(gateway, |entry| {
            entry
                .rights
                .retain(|made| made.ask.is_some() || made.expires_at > at)
        })?;
        let rights = self.state()?.gateway(gateway)?.rights.clone();
        // The right of the same life that an earlier call left: it is
        // settled first, then given out. A right of another life stays
        // until its own call, and is settled too, so that the budget of
        // an unknown reply is not spent twice.
        let mut own = None;
        for made in rights.into_iter().filter(|made| made.ask.is_none()) {
            let mut made = made;
            if !made.stored {
                self.send_right(gateway, &made, true)?;
                made.stored = true;
                let secret = made.secret.clone();
                self.update(gateway, |entry| {
                    for kept in &mut entry.rights {
                        if kept.secret == secret {
                            kept.stored = true;
                        }
                    }
                })?;
            }
            if own.is_none() && reusable(&made, life, at) {
                own = Some(made);
            }
        }
        let made = match own {
            Some(made) => made,
            None => {
                let made = MakingRight {
                    secret: token()?,
                    expires_at: at + life,
                    life,
                    stored: false,
                    ask: None,
                };
                let saved = made.clone();
                self.update(gateway, |entry| entry.rights.push(saved))?;
                self.send_right(gateway, &made, false)?;
                made
            }
        };
        let secret = made.secret.clone();
        self.update(gateway, |entry| {
            entry.rights.retain(|kept| kept.secret != secret)
        })?;
        // The balance changed.
        self.balances.remove(&gateway);
        let state = self.state()?;
        right_of(state.gateway(gateway)?, &made)
    }

    /// Saves a right for the grant of the ask `ask`, and with it, in
    /// the same transaction, what `hold` puts in the state: the grant
    /// in the outbox. So a restart finds both, and the grant goes out
    /// only after the server holds the right (`settle_grant`). A kept
    /// right of the grant life with at least half of its life left is
    /// used again; else a new one is made.
    pub(super) fn begin_grant(
        &mut self,
        gateway: GatewayId,
        ask: &Token,
        hold: impl FnOnce(
            &rusqlite::Connection,
            &mut State,
            &AccessRight,
        ) -> Result<()>,
    ) -> Result<()> {
        let state = self.state()?;
        self.need_feature(&state, gateway, features::MAKE_RIGHT)?;
        let entry = state.gateway(gateway)?;
        if entry.halted.is_some() {
            return Err(halted());
        }
        state.registered(gateway)?;
        if !self.keyed.contains(&gateway) {
            self.refresh_keys(gateway)?;
        }
        let at = now()?;
        let state = self.state()?;
        let entry = state.gateway(gateway)?;
        let kept = entry.rights.iter().find(|made| {
            made.ask.is_none()
                && made.stored
                && reusable(made, GRANT_LIFE, at)
        });
        let made = match kept {
            Some(kept) => {
                MakingRight { ask: Some(ask.clone()), ..kept.clone() }
            }
            None => MakingRight {
                secret: token()?,
                expires_at: at + GRANT_LIFE,
                life: GRANT_LIFE,
                stored: false,
                ask: Some(ask.clone()),
            },
        };
        let right = right_of(entry, &made)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let entry = state.gateway_mut(gateway)?;
            entry.rights.retain(|kept| kept.secret != made.secret);
            entry.rights.push(made);
            hold(conn, &mut state, &right)?;
            state.save(conn)
        })
    }

    /// Makes sure that the server holds the right of the grant of
    /// `ask`. False when the right is gone or ended: the grant then has
    /// nothing to give. A lost reply is sent again with the same hash.
    pub(super) fn settle_grant(
        &mut self,
        gateway: GatewayId,
        ask: &Token,
    ) -> Result<bool> {
        let state = self.state()?;
        let Some(made) = state
            .gateway(gateway)?
            .rights
            .iter()
            .find(|made| made.ask.as_ref() == Some(ask))
            .cloned()
        else {
            return Ok(false);
        };
        if made.expires_at <= now()? {
            self.update(gateway, |entry| {
                entry.rights.retain(|kept| kept.secret != made.secret)
            })?;
            return Ok(false);
        }
        if made.stored {
            return Ok(true);
        }
        if state.gateway(gateway)?.halted.is_some() {
            return Err(halted());
        }
        // A first try may have reached the server before a restart.
        self.send_right(gateway, &made, true)?;
        self.balances.remove(&gateway);
        self.update(gateway, |entry| {
            for kept in &mut entry.rights {
                if kept.secret == made.secret {
                    kept.stored = true;
                }
            }
        })?;
        Ok(true)
    }

    /// Sends `MakeRight` for a saved right until the server holds it.
    /// `resumed` is true when an earlier try may have reached the
    /// server: a `conflict` then shows our own right. Each try is on a
    /// connection of its own, so that no connection carries both a
    /// request with the registration secret and the hash of the right.
    fn send_right(
        &mut self,
        gateway: GatewayId,
        made: &MakingRight,
        mut resumed: bool,
    ) -> Result<()> {
        let mut round = 0;
        loop {
            let paid = self.invite_token(gateway)?;
            let state = self.state()?;
            let result = self.mailboxes.apart(&state, gateway)?.request(
                Operation::MakeRight {
                    token: paid.clone(),
                    right_hash: hash(&made.secret),
                    expires_at: made.expires_at,
                },
            );
            // A token stays in the stock until the server answers.
            let code = result.as_ref().err().and_then(code_of);
            let done = match (&result, code) {
                (Ok(Reply::Done), _) => true,
                (Ok(_), _) => return Err(unexpected()),
                // A resumed try may be our own earlier one.
                (_, Some(Code::Conflict)) if resumed => true,
                (
                    _,
                    Some(
                        Code::Conflict
                        | Code::Unauthorized
                        | Code::Expired,
                    ),
                ) => false,
                // The gateway refused the right: say so, not "rejected".
                (Err(_), Some(Code::Invalid)) => {
                    return Err(AccessProblem::Refused.into())
                }
                (Err(_), _) => {
                    return Err(result.err().unwrap_or_else(unexpected))
                }
            };
            let expired = code == Some(Code::Expired);
            self.update(gateway, |entry| {
                entry.invite.retain(|token| !same(token, &paid));
            })?;
            if done {
                return Ok(());
            }
            resumed = false;
            if expired {
                self.refresh_keys(gateway)?;
            }
            round += 1;
            ensure!(round <= MORE_ROUNDS, AccessProblem::Refused);
        }
    }

    /// The first invitation token of the stock. With an empty stock it
    /// issues one, on a connection of its own.
    fn invite_token(&mut self, gateway: GatewayId) -> Result<AccessToken> {
        let state = self.state()?;
        if let Some(first) = state.gateway(gateway)?.invite.first() {
            return Ok(first.clone());
        }
        let entry = state.gateway(gateway)?;
        let secret = entry
            .registration
            .clone()
            .ok_or(ClientProblem(Problem::NoAccess))?;
        let public = current_of(&entry.keys, TokenKind::Invite)
            .ok_or_else(invalid)?
            .clone();
        let (blinded, states) = blinds(1)?;
        let reply = self.mailboxes.apart(&state, gateway)?.request(
            Operation::Issue { secret, kind: TokenKind::Invite, blinded },
        );
        // The gateway refuses a token when the budget is spent.
        if reply.as_ref().err().and_then(code_of) == Some(Code::Quota) {
            return Err(AccessProblem::NoBudget.into());
        }
        let Reply::Issued { evaluated, proof, key } = reply? else {
            return Err(unexpected());
        };
        if public.id != key {
            return Err(invalid());
        }
        let fresh = open(states, &evaluated, &proof, &public.public, key)?;
        self.update(gateway, |entry| entry.invite.extend(fresh))?;
        let state = self.state()?;
        state
            .gateway(gateway)?
            .invite
            .first()
            .cloned()
            .ok_or_else(unexpected)
    }

    /// Stops with `NoBudget` when the profile has no invitation left on
    /// the gateway: the stock of invitation tokens, or else the balance
    /// of the gateway, is read. Nothing is saved.
    pub(super) fn need_invitation(
        &mut self,
        gateway: GatewayId,
    ) -> Result<()> {
        let state = self.state()?;
        state.registered(gateway)?;
        if state.gateway(gateway)?.invite.is_empty() {
            let (left, _) = self.balance(gateway)?;
            ensure!(left > 0, AccessProblem::NoBudget);
        }
        Ok(())
    }

    /// Asks the gateway for the invitation balance of this profile and
    /// keeps the reply in memory for the screens.
    pub fn balance(&mut self, gateway: GatewayId) -> Result<(u32, u64)> {
        let state = self.state()?;
        self.need_feature(&state, gateway, features::BALANCE)?;
        let secret = state
            .gateway(gateway)?
            .registration
            .clone()
            .ok_or(ClientProblem(Problem::NoAccess))?;
        // a gateway that names `invite_state` also tells the delay;
        // an older one gets the `Balance` that it knows.
        let detail = self
            .need_feature(&state, gateway, features::INVITE_STATE)
            .is_ok();
        let (invite, next_at, delayed) = if detail {
            let reply =
                self.ask(gateway, Operation::InviteState { secret })?;
            let Reply::InviteState { invite, next_at, delayed } = reply
            else {
                return Err(unexpected());
            };
            (invite, next_at, delayed)
        } else {
            let reply =
                self.ask(gateway, Operation::Balance { secret })?;
            let Reply::Balance { invite, next_at } = reply else {
                return Err(unexpected());
            };
            (invite, next_at, false)
        };
        self.balances.insert(
            gateway,
            Balance { invite, next_at, delayed, at: Instant::now() },
        );
        Ok((invite, next_at))
    }

    /// The kept balance of a gateway came with the delay of a new
    /// member.
    pub(super) fn delayed(&self, gateway: GatewayId) -> bool {
        self.balances.get(&gateway).is_some_and(|b| b.delayed)
    }

    /// The balance for a screen: the kept one when it is under an hour
    /// old, else a new read. None for a gateway with no registration.
    pub fn refresh_balance(
        &mut self,
        gateway: GatewayId,
    ) -> Result<Option<(u32, u64)>> {
        if let Some(kept) = self.balances.get(&gateway) {
            if kept.at.elapsed() < BALANCE_FRESH {
                return Ok(Some((kept.invite, kept.next_at)));
            }
        }
        if self.state()?.gateway(gateway)?.registration.is_none() {
            return Ok(None);
        }
        self.balance(gateway).map(Some)
    }

    /// Uses a right on the gateway of the right: finds the gateway by
    /// the pin or adds it, checks the key IDs that the right names,
    /// then does the redeem of a voucher with its `pending` secret.
    /// The self group follows when the profile has none.
    pub fn redeem_right(
        &mut self,
        right: &AccessRight,
    ) -> Result<GatewayId> {
        let connection = ConnectionInfo {
            endpoint: right.endpoint.clone(),
            pin: right.pin.clone(),
        };
        let named = Named {
            chat: right.chat_key,
            invite: right.invite_key,
            chat_start: right.chat_start,
            invite_start: right.invite_start,
        };
        self.redeem_on(connection, right.right.clone(), Some(named))
    }
}

/// A kept right is handed out again only when it has the life asked
/// and at least half of that life left: the receiver gets the original
/// expiry, so a right near its end would be of no use.
fn reusable(made: &MakingRight, life: u64, at: u64) -> bool {
    made.life == life && made.expires_at >= at + life / 2
}

/// The right that a caller gives out for a saved right: the gateway,
/// the secret, and the current keys that a receiver checks.
fn right_of(entry: &Gateway, made: &MakingRight) -> Result<AccessRight> {
    let chat = current(&entry.keys).ok_or_else(invalid)?;
    let invite =
        current_of(&entry.keys, TokenKind::Invite).ok_or_else(invalid)?;
    Ok(AccessRight {
        endpoint: entry.connection.endpoint.clone(),
        pin: entry.connection.pin.clone(),
        right: made.secret.clone(),
        expires_at: made.expires_at,
        chat_key: chat.id,
        invite_key: invite.id,
        chat_start: chat.starts_at,
        invite_start: invite.starts_at,
    })
}

/// Checks the proof of a batch and gives the tokens of `key`.
fn open(
    states: Vec<BlindState>,
    evaluated: &[Evaluated],
    proof: &Proof,
    public: &PublicKey,
    key: KeyId,
) -> Result<Vec<AccessToken>> {
    let tokens = finalize_batch(states, evaluated, proof, public)
        .map_err(|_| invalid())?;
    Ok(tokens
        .into_iter()
        .map(|token| AccessToken { key, token })
        .collect())
}

/// A kept balance still shows the delay only until the end that it
/// named: after that the delay is over, also before the next read.
pub(super) fn delay_runs(delayed: bool, next_at: u64, now: u64) -> bool {
    delayed && now < next_at
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_delay_ends_at_its_time() {
        use super::delay_runs;
        assert!(delay_runs(true, 200, 100));
        // the kept balance is older than the end of the delay
        assert!(!delay_runs(true, 200, 200));
        assert!(!delay_runs(true, 200, 300));
        assert!(!delay_runs(false, 200, 100));
    }

    use super::*;

    fn seen(kind: TokenKind, byte: u8, starts_at: u64) -> SeenKey {
        let public = im_token::IssuerKey::generate(&mut OsRng).public();
        SeenKey {
            kind,
            id: KeyId([byte; 32]),
            public,
            starts_at,
            ends_at: starts_at + 10,
        }
    }

    #[test]
    fn the_current_key_is_the_newest_chat_key() {
        let keys = [
            seen(TokenKind::Chat, 1, 5),
            seen(TokenKind::Chat, 2, 20),
            seen(TokenKind::Invite, 3, 30),
        ];
        assert_eq!(current(&keys).map(|key| key.id), Some(KeyId([2; 32])));
        assert!(current(&keys[2..]).is_none());
    }

    #[test]
    fn a_list_with_other_kinds_only_has_no_chat_key() {
        assert!(current(&[]).is_none());
    }
}
