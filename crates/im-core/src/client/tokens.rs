//! Chat tokens: the stock of a gateway, payment of a new log, refill,
//! and the signed key list. The server is the guard of one use: a token
//! leaves the stock only after the server answers.

use super::gateways::Mailboxes;
use super::{
    enrollment_error,
    gateway::{Gateway, GatewayId, SeenKey},
    hash,
    state::{now, token, State},
    Client, ClientProblem, Problem, RedeemProblem,
};
use crate::{group::LogRef, mailbox::ServiceError};
use anyhow::{anyhow, Result};
use im_token::{blind, finalize_batch, BlindState};
use im_wire::{
    AccessToken, Blinded, Code, Evaluated, KeyId, Operation, Proof,
    PublicKey, Reply, SignedKeyList, Token, TokenKind,
};
use rand::rngs::OsRng;

/// A refill starts when the stock is under this count.
const REFILL_UNDER: usize = 10;
/// A gateway that names a larger batch is not believed.
const MAX_BATCH: u32 = 500;
/// A log is paid again at most this many times.
const MORE_ROUNDS: usize = 3;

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
    keys.iter()
        .filter(|key| key.kind == TokenKind::Chat)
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
        if entry.registration.is_none() {
            return state
                .enrollment(gateway)
                .map(|enrollment| Pay::Enrollment(enrollment.clone()));
        }
        if entry.halted.is_some() {
            return Err(ClientProblem(Problem::NoAccess).into());
        }
        if entry.chat.len() < REFILL_UNDER {
            self.refill(gateway)?;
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
                },
            );
            let again = self.settle(gateway, &pay, &result)?;
            round += 1;
            if again && round <= MORE_ROUNDS {
                continue;
            }
            let paid = matches!(pay, Pay::Token(_));
            let reply = if paid {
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

    /// Reads the signed key list. The list must be signed by the
    /// certificate of the pin, and each public key must hash to its
    /// ID. Tokens of keys that are gone leave the stock; tokens of old
    /// keys are exchanged for tokens of the current key.
    pub(super) fn refresh_keys(
        &mut self,
        gateway: GatewayId,
    ) -> Result<()> {
        let pin = self.state()?.gateway(gateway)?.connection.pin.clone();
        let reply = self.ask(gateway, Operation::TokenKeys {})?;
        let Keys { list, keys, batch } = read_keys(reply, &pin)?;
        let seen = keys.clone();
        self.update(gateway, |entry| {
            entry.chat.retain(|token| {
                seen.iter().any(|key| {
                    key.kind == TokenKind::Chat && key.id == token.key
                })
            });
            entry.list = Some(list);
            entry.keys = seen;
            entry.batch = batch;
        })?;
        self.keyed.insert(gateway);
        self.exchange_old(gateway)
    }

    /// Exchanges the tokens of listed keys that are not current.
    fn exchange_old(&mut self, gateway: GatewayId) -> Result<()> {
        let state = self.state()?;
        let entry = state.gateway(gateway)?;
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

    /// Refreshes the key list of each registered gateway whose current
    /// chat key ended by the client clock.
    pub(super) fn refresh_due(&mut self) -> Result<()> {
        let state = self.state()?;
        let now = now()?;
        let mut first = None;
        for entry in &state.gateways {
            let ended =
                current(&entry.keys).is_some_and(|key| now > key.ends_at);
            if entry.registration.is_none() || !ended {
                continue;
            }
            if let Err(error) = self.refresh_keys(entry.id) {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }
}

/// A checked answer to `TokenKeys`.
struct Keys {
    list: SignedKeyList,
    keys: Vec<SeenKey>,
    batch: u32,
}

/// Checks the answer to `TokenKeys`: the list must be signed by the
/// certificate of the pin, and each public key must hash to its ID.
fn read_keys(reply: Reply, pin: &Token) -> Result<Keys> {
    let Reply::TokenKeys { list, publics, batch } = reply else {
        return Err(unexpected());
    };
    if list.verify(pin).is_err()
        || publics.len() != list.keys.len()
        || batch == 0
        || batch > MAX_BATCH
    {
        return Err(invalid());
    }
    let mut keys = Vec::with_capacity(publics.len());
    for (listed, public) in list.keys.iter().zip(publics) {
        if public.id() != listed.id {
            return Err(invalid());
        }
        keys.push(SeenKey {
            kind: listed.kind,
            id: listed.id,
            public,
            starts_at: listed.starts_at,
            ends_at: listed.ends_at,
        });
    }
    Ok(Keys { list, keys, batch })
}

/// What a gateway gave for a voucher. It holds the secret of the
/// registration, so it has no `Debug`.
pub(super) struct Redeemed {
    secret: Token,
    keys: Keys,
    tokens: Vec<AccessToken>,
}

impl Redeemed {
    /// Puts the registration, the keys, and the stock in a gateway.
    pub(super) fn apply(self, gateway: &mut Gateway) {
        gateway.registration = Some(self.secret);
        gateway.chat = self.tokens;
        gateway.list = Some(self.keys.list);
        gateway.keys = self.keys.keys;
        gateway.batch = self.keys.batch;
    }
}

/// The problem of a refused `Redeem`.
fn redeem_error(error: anyhow::Error) -> anyhow::Error {
    match code_of(&error) {
        Some(Code::Unauthorized) => RedeemProblem::Invalid.into(),
        Some(Code::Conflict) => RedeemProblem::Used.into(),
        Some(Code::Quota) => RedeemProblem::Full.into(),
        _ => error,
    }
}

/// Reads the keys of a gateway and uses a right on it. It reads and
/// writes no stored state: the caller saves the result after the
/// reply. `extra` asks for one more token, for the self group.
pub(super) fn redeem_right(
    mailboxes: &mut Mailboxes,
    state: &State,
    gateway: GatewayId,
    right: Token,
    extra: bool,
) -> Result<Redeemed> {
    let pin = state.gateway(gateway)?.connection.pin.clone();
    let mailbox = mailboxes.get(state, gateway)?;
    let keys = read_keys(mailbox.request(Operation::TokenKeys {})?, &pin)?;
    let public = current(&keys.keys).ok_or_else(invalid)?.clone();
    let secret = token()?;
    let count = keys.batch as usize + usize::from(extra);
    let (blinded, states) = blinds(count)?;
    let reply = mailbox
        .request(Operation::Redeem {
            right,
            secret: secret.clone(),
            blinded,
        })
        .map_err(redeem_error)?;
    let Reply::Registered { evaluated, proof, key } = reply else {
        return Err(unexpected());
    };
    if public.id != key {
        return Err(invalid());
    }
    let tokens = open(states, &evaluated, &proof, &public.public, key)?;
    Ok(Redeemed { secret, keys, tokens })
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

#[cfg(test)]
mod tests {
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
