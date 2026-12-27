//! Asks for access inside a chat. A member with no access asks one
//! person of the chat for a right; that person grants it, sealed to
//! the one-time key of the ask, or refuses. A member with access can
//! offer first: a yes to the offer sends a new ask.

use super::state::*;
use super::{
    gateway::{AccessProblem, GatewayId},
    names, ClientProblem, Problem,
};
use super::{Client, GroupProblem};
use crate::group::{
    link_code::{new_reply_key, open_grant, seal_grant, MAX_GRANT},
    GroupKind, MemberId,
};
use anyhow::{ensure, Result};
use im_wire::{AccessRight, Blob, Code, Token};
use serde::{Deserialize, Serialize};

/// Safe context for an access answer whose cause has no public text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessFailure {
    Closed,
    ReadRequest,
    CheckInvitation,
    PrepareGrant,
    CreateAccess,
    RefreshStatus,
    SaveRequest,
}

impl AccessFailure {
    pub fn description(self) -> &'static str {
        match self {
            Self::Closed => concat!(
                "This access request is no longer open; ",
                "ask for a new request"
            ),
            Self::ReadRequest => {
                "Could not read the access request from this profile"
            }
            Self::CheckInvitation => {
                "Could not check the invitation balance; try again"
            }
            Self::PrepareGrant => {
                "Could not prepare the access invitation; try again"
            }
            Self::CreateAccess => {
                "Access is pending; the app will retry automatically"
            }
            Self::RefreshStatus => {
                "Answer saved; could not refresh the profile status"
            }
            Self::SaveRequest => {
                "Could not update the access request in this profile"
            }
        }
    }

    fn wrap(self, error: anyhow::Error) -> anyhow::Error {
        if Problem::from_error(&error).is_some()
            || error.is::<GroupProblem>()
            || error.is::<Self>()
        {
            error
        } else {
            error.context(self)
        }
    }
}

impl std::fmt::Display for AccessFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for AccessFailure {}

/// An ask that gets no answer in this time ends.
pub const ASK_LIFE: u64 = super::tokens::GRANT_LIFE;
/// The most asks that a chat keeps; the oldest ended ones go first.
const MAX_ASKS: usize = 64;

/// The private HPKE key of an own ask. It stays on the device that
/// asked: no transfer, welcome, or chat offer carries the asks of a
/// chat. The token zeroizes on drop; this type has no `Debug`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct AskSecret(Token);

/// How an ask ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskEnd {
    Granted,
    Refused,
    Cancelled,
    Expired,
    /// The asker or the asked person left the chat.
    Left,
    /// A grant came, but the right could not be used: it ended or the
    /// server refused it.
    Unusable,
}

/// One ask for access, or one offer to this person (`offer`).
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ask {
    /// The ID of the ask; a local ID for an offer.
    pub id: Token,
    /// The asker (the root); for an offer, the person who offers.
    pub from: MemberId,
    /// The asked person (the root); for an offer, this person.
    pub to: MemberId,
    /// The gateway of the right; none is the gateway of the chat.
    #[serde(default)]
    pub pin: Option<Token>,
    pub made_at: u64,
    /// The private key, on the asking device only.
    #[serde(default)]
    pub mine: Option<AskSecret>,
    #[serde(default)]
    pub end: Option<AskEnd>,
    /// The one-time public key of the ask.
    #[serde(default)]
    pub reply_key: Option<Token>,
    /// The leaf of the asking device: the grant is bound to it.
    #[serde(default)]
    pub leaf: Option<MemberId>,
    #[serde(default)]
    pub offer: bool,
    /// A grant that the asking device did not redeem yet. It opens
    /// only with `mine`; both go after the redeem.
    #[serde(default)]
    pub grant: Option<Blob>,
    /// The log number of the own ask record, until the device reads
    /// the time of that record (`made_at`).
    #[serde(default)]
    pub seq: Option<u64>,
}

/// One ask or offer, as the screens show it.
#[derive(Clone, Debug)]
pub struct AskView {
    pub id: Token,
    pub from: MemberId,
    pub to: MemberId,
    pub from_name: String,
    pub to_name: String,
    pub pin: Option<Token>,
    pub end: Option<AskEnd>,
    /// This person asked (or, for an offer, this person got it).
    pub mine: bool,
    /// An offer to this person: a yes sends an ask.
    pub offer: bool,
    pub made_at: u64,
}

/// A grant, a refuse, or a cancel that a record gave to an ask.
pub(super) struct Ended {
    pub ask: Token,
    pub end: AskEnd,
}

/// Whether `member` is a person of the chat now.
fn person(chat: &Chat, member: &MemberId) -> bool {
    if !chat.ready() {
        return false;
    }
    match &chat.group_state {
        Some(group) if chat.kind == GroupKind::Group => {
            group.roles.contains_key(member)
        }
        _ => *member == chat.own || chat.peer.as_ref() == Some(member),
    }
}

fn finish(ask: &mut Ask, end: AskEnd) {
    ask.end = Some(end);
    // A grant that waits for its redeem keeps the key until then.
    if ask.grant.is_none() {
        ask.mine = None;
    }
}

fn expired(ask: &Ask, at: u64) -> bool {
    at >= ask.made_at.saturating_add(ASK_LIFE)
}

/// Ends each open ask that is too old or whose asker or asked person
/// left, and keeps at most `MAX_ASKS`.
pub(super) fn tidy(chat: &mut Chat, at: u64) {
    for index in 0..chat.asks.len() {
        let ask = &chat.asks[index];
        if ask.end.is_some() {
            continue;
        }
        let end = if expired(ask, at) {
            AskEnd::Expired
        } else if !person(chat, &ask.from) || !person(chat, &ask.to) {
            AskEnd::Left
        } else {
            continue;
        };
        finish(&mut chat.asks[index], end);
    }
    // An own ask with its key and a grant that waits are never
    // removed; the oldest ended ask goes first, then the oldest open.
    while chat.asks.len() > MAX_ASKS {
        let free = |ask: &Ask| ask.mine.is_none() && ask.grant.is_none();
        let Some(first) = chat
            .asks
            .iter()
            .position(|ask| ask.end.is_some() && free(ask))
            .or_else(|| chat.asks.iter().position(free))
        else {
            break;
        };
        chat.asks.remove(first);
    }
}

/// The device read its own record at `seq`: an own ask takes the time
/// of the log, as each receiver does.
pub(super) fn own_record(chat: &mut Chat, seq: u64, stored_at: u64) {
    for ask in &mut chat.asks {
        if ask.seq == Some(seq) {
            ask.made_at = stored_at;
            ask.seq = None;
        }
    }
}

/// The own ask record `id` is in the log at `seq`.
pub(super) fn sent(chat: &mut Chat, id: &Token, seq: u64) {
    let own = chat.own.clone();
    if let Some(ask) = chat.asks.iter_mut().find(|ask| {
        ask.id == *id && !ask.offer && ask.from == own && ask.end.is_none()
    }) {
        ask.seq = Some(seq);
    }
}

/// Takes one access record of the person `from`, sent by its device
/// `leaf`. Only asks of this person or to this person are kept.
pub(super) fn receive(
    chat: &mut Chat,
    from: &MemberId,
    leaf: &MemberId,
    app: App,
    at: u64,
) -> Result<Option<Ended>> {
    if !person(chat, from) {
        return Ok(None);
    }
    let own = chat.own.clone();
    match app {
        App::AccessAsk { version: 1, id, to, pin, reply_key } => {
            // An old ask of the same person that ended by time or a
            // leave must not hide the new one.
            tidy(chat, at);
            let known = chat.asks.iter().any(|ask| {
                ask.id == id
                    || (!ask.offer
                        && ask.end.is_none()
                        && ask.from == *from)
            });
            // One open ask for each asker in a chat.
            if known
                || *from == to
                || !person(chat, &to)
                || (*from != own && to != own)
            {
                return Ok(None);
            }
            // Another own device asked: the offers of `to` are done.
            if *from == own {
                chat.asks.retain(|ask| {
                    !(ask.offer && ask.end.is_none() && ask.from == to)
                });
            }
            chat.asks.push(Ask {
                id,
                from: from.clone(),
                to,
                pin,
                made_at: at,
                mine: None,
                end: None,
                reply_key: Some(reply_key),
                leaf: Some(leaf.clone()),
                offer: false,
                grant: None,
                seq: None,
            });
            tidy(chat, at);
            Ok(None)
        }
        App::AccessOffer { version: 1, to, pin } => {
            let open = chat.asks.iter().any(|ask| {
                ask.offer && ask.end.is_none() && ask.from == *from
            });
            if *from == own || to != own || open {
                return Ok(None);
            }
            chat.asks.push(Ask {
                id: token()?,
                from: from.clone(),
                to,
                pin,
                made_at: at,
                mine: None,
                end: None,
                reply_key: None,
                leaf: None,
                offer: true,
                grant: None,
                seq: None,
            });
            tidy(chat, at);
            Ok(None)
        }
        App::AccessGrant { version: 1, ask, to, sealed } => {
            if sealed.data().len() > MAX_GRANT {
                return Ok(None);
            }
            Ok(answered(chat, from, &ask, &to, Some(sealed)))
        }
        App::AccessRefuse { version: 1, ask, to } => {
            Ok(answered(chat, from, &ask, &to, None))
        }
        App::AccessCancel { version: 1, ask } => {
            let Some(entry) = chat.asks.iter_mut().find(|entry| {
                !entry.offer && entry.id == ask && entry.from == *from
            }) else {
                return Ok(None);
            };
            if entry.end.is_none() {
                finish(entry, AskEnd::Cancelled);
            }
            Ok(Some(Ended { ask, end: AskEnd::Cancelled }))
        }
        _ => Ok(None),
    }
}

/// A grant or a refuse counts only from the asked person and to the
/// asker. The first one ends the ask; a later one changes nothing. A
/// grant is kept only on the device that holds the key of the ask.
fn answered(
    chat: &mut Chat,
    from: &MemberId,
    ask: &Token,
    to: &MemberId,
    sealed: Option<Blob>,
) -> Option<Ended> {
    let entry = chat
        .asks
        .iter_mut()
        .find(|entry| !entry.offer && entry.id == *ask)?;
    if entry.to != *from || entry.from != *to {
        return None;
    }
    let end =
        if sealed.is_some() { AskEnd::Granted } else { AskEnd::Refused };
    if entry.end.is_none() {
        if entry.mine.is_some() {
            entry.grant = sealed;
        }
        finish(entry, end);
    }
    Some(Ended { ask: ask.clone(), end })
}

/// Another own device answered an ask to this person first: this
/// device drops its answer that did not go out, and gives the right
/// of a dropped grant back to the kept rights.
pub(super) fn drop_unsent(state: &mut State, index: usize, ended: &Ended) {
    let chat = &state.chats[index];
    let Some(at) =
        chat.asks.iter().position(|ask| !ask.offer && ask.id == ended.ask)
    else {
        return;
    };
    if chat.asks[at].to != chat.own {
        return;
    }
    let id = chat.id.clone();
    let mut dropped = false;
    let mut gateways = Vec::new();
    state.outbox.retain(|item| {
        let answer = item.chat == id
            && !item.attempted
            && match &item.purpose {
                Purpose::AccessGrant { ask, gateway, .. } => {
                    let same = *ask == ended.ask;
                    if same {
                        gateways.push(*gateway);
                    }
                    same
                }
                Purpose::AccessAsk { ask: Some(ask) } => *ask == ended.ask,
                _ => false,
            };
        dropped |= answer;
        !answer
    });
    if dropped {
        state.chats[index].asks[at].end = Some(ended.end);
    }
    for gateway in gateways {
        if let Ok(entry) = state.gateway_mut(gateway) {
            for made in &mut entry.rights {
                if made.ask.as_ref() == Some(&ended.ask) {
                    made.ask = None;
                }
            }
        }
    }
}

/// The asks of a chat for the screens.
pub(super) fn views(chat: &Chat, at: u64) -> Vec<AskView> {
    chat.asks
        .iter()
        .map(|ask| AskView {
            id: ask.id.clone(),
            from: ask.from.clone(),
            to: ask.to.clone(),
            from_name: names::shown(chat, &ask.from),
            to_name: names::shown(chat, &ask.to),
            pin: ask.pin.clone(),
            end: ask
                .end
                .or_else(|| expired(ask, at).then_some(AskEnd::Expired)),
            mine: if ask.offer {
                ask.to == chat.own
            } else {
                ask.from == chat.own
            },
            offer: ask.offer,
            made_at: ask.made_at,
        })
        .collect()
}

/// Opens a grant on the asking device and checks that it names the
/// gateway that the ask named.
fn open_right(
    state: &State,
    chat: &Chat,
    ask: &Ask,
) -> Option<AccessRight> {
    let (Some(AskSecret(key)), Some(grant)) = (&ask.mine, &ask.grant)
    else {
        return None;
    };
    let plain = open_grant(grant.data(), &key.0, chat.own_leaf()).ok()?;
    let right = AccessRight::decode_bytes(&plain)?;
    let pin = match &ask.pin {
        Some(pin) => pin.clone(),
        None => state.gateway(chat.gateway).ok()?.connection.pin.clone(),
    };
    (right.pin == pin).then_some(right)
}

/// An error of the network or of a gateway that is down: the same
/// step can go again later. Each other error is final.
pub(super) fn transient(error: &anyhow::Error) -> bool {
    if error.is::<ClientProblem>() || error.is::<AccessProblem>() {
        return false;
    }
    match error.downcast_ref::<crate::mailbox::ServiceError>() {
        Some(crate::mailbox::ServiceError(code)) => {
            *code == Code::Unavailable
        }
        None => true,
    }
}

/// A redeem error after which the same right can be tried again.
fn retry(error: &anyhow::Error) -> bool {
    if let Some(problem) = error.downcast_ref::<super::RedeemProblem>() {
        return *problem == super::RedeemProblem::Lost;
    }
    if error.is::<ClientProblem>() {
        return false;
    }
    match error.downcast_ref::<crate::mailbox::ServiceError>() {
        Some(crate::mailbox::ServiceError(code)) => {
            *code == Code::Unavailable
        }
        // A network error.
        None => true,
    }
}

/// Whether the person can send a record to the chat now.
fn writes(chat: &Chat) -> bool {
    let group = chat.kind == GroupKind::Group;
    chat.ready()
        && !chat.departing
        && chat.candidate.is_none()
        && chat.log.is_some()
        && (!group || (chat.writable && chat.group_state.is_some()))
}

/// A lost chat sends nothing, so an ask or a grant would wait for ever.
fn not_lost(state: &State, index: usize) -> Result<()> {
    ensure!(
        !state.chats[index].lost,
        ClientProblem(super::transfer::lost_problem(
            state,
            &state.chats[index]
        ))
    );
    Ok(())
}

fn not_open() -> anyhow::Error {
    AccessFailure::Closed.into()
}

impl Client {
    /// Asks the person `to` of a chat for a right on the gateway `pin`,
    /// or on the gateway of the chat. A person may hold one open ask in
    /// a chat; a cancel lets it ask another.
    pub fn ask_access(
        &mut self,
        chat: &str,
        to: &MemberId,
        pin: Option<Token>,
    ) -> Result<()> {
        let at = now()?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            ensure!(
                state.outbox.len() < MAX_OUTBOX,
                ClientProblem(Problem::OutboxFull)
            );
            let index = state.chat_index(chat)?;
            not_lost(&state, index)?;
            // A grant for a gateway where the asker is registered
            // would spend an invitation of the asked person for
            // nothing.
            let target = match &pin {
                Some(pin) => state.gateway_by_pin(pin),
                None => Some(state.chats[index].gateway),
            };
            let registered = target.is_some_and(|id| {
                state
                    .gateway(id)
                    .is_ok_and(|gateway| gateway.registration.is_some())
            });
            ensure!(!registered, AccessProblem::HasAccess);
            let entry = &mut state.chats[index];
            tidy(entry, at);
            ensure!(writes(entry), "chat is not ready");
            ensure!(
                *to != entry.own && person(entry, to),
                GroupProblem::NotAllowed
            );
            let named = entry
                .caps
                .get(to)
                .is_some_and(|names| names.contains(ACCESS_V1));
            ensure!(named, AccessProblem::OldPeer);
            let own = entry.own.clone();
            let open = entry.asks.iter().any(|ask| {
                !ask.offer && ask.end.is_none() && ask.from == own
            });
            ensure!(!open, "an ask is open in this chat");
            let (private, public) = new_reply_key()?;
            let id = token()?;
            let payload = seal(
                conn,
                entry,
                &App::AccessAsk {
                    version: 1,
                    id: id.clone(),
                    to: to.clone(),
                    pin: pin.clone(),
                    reply_key: public.clone(),
                },
            )?;
            entry.asks.retain(|ask| {
                !(ask.offer && ask.end.is_none() && ask.from == *to)
            });
            entry.asks.push(Ask {
                id: id.clone(),
                from: own,
                to: to.clone(),
                pin,
                made_at: at,
                mine: Some(AskSecret(private)),
                end: None,
                reply_key: Some(public),
                leaf: Some(entry.own_leaf().clone()),
                offer: false,
                grant: None,
                seq: None,
            });
            tidy(entry, at);
            push(&mut state, chat, payload, Some(id));
            state.save(conn)
        })
    }

    /// Offers the person `to` a right on the gateway `pin`, or on the
    /// gateway of the chat. Its client asks the person; a yes sends an
    /// ask with a fresh key.
    pub fn offer_access(
        &mut self,
        chat: &str,
        to: &MemberId,
        pin: Option<Token>,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            ensure!(
                state.outbox.len() < MAX_OUTBOX,
                ClientProblem(Problem::OutboxFull)
            );
            let index = state.chat_index(chat)?;
            not_lost(&state, index)?;
            let gateway = own_gateway(&state, index, pin.as_ref())?;
            state.registered(gateway)?;
            let entry = &state.chats[index];
            ensure!(writes(entry), "chat is not ready");
            ensure!(
                *to != entry.own && person(entry, to),
                GroupProblem::NotAllowed
            );
            let named = entry
                .caps
                .get(to)
                .is_some_and(|names| names.contains(ACCESS_V1));
            ensure!(named, AccessProblem::OldPeer);
            let payload = seal(
                conn,
                entry,
                &App::AccessOffer { version: 1, to: to.clone(), pin },
            )?;
            push(&mut state, chat, payload, None);
            state.save(conn)
        })
    }

    /// Answers an ask to this person, or an offer to this person. A
    /// yes to an ask makes a right and sends it sealed to the key of
    /// the ask; a yes to an offer sends an ask.
    pub fn answer_ask(
        &mut self,
        chat: &str,
        ask: &Token,
        accept: bool,
    ) -> Result<()> {
        let at = now()?;
        let state = self
            .state()
            .map_err(|error| AccessFailure::ReadRequest.wrap(error))?;
        let index = state
            .chat_index(chat)
            .map_err(|error| AccessFailure::ReadRequest.wrap(error))?;
        let entry = state.chats[index]
            .asks
            .iter()
            .find(|entry| entry.id == *ask)
            .cloned()
            .ok_or_else(not_open)?;
        let open = entry.end.is_none() && !expired(&entry, at);
        ensure!(open, not_open());
        if accept || !entry.offer {
            not_lost(&state, index)?;
        }
        if entry.offer {
            if accept {
                return self.ask_access(chat, &entry.from, entry.pin);
            }
            return self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let index = state.chat_index(chat)?;
                if let Some(offer) = state.chats[index]
                    .asks
                    .iter_mut()
                    .find(|offer| offer.id == *ask)
                {
                    finish(offer, AskEnd::Refused);
                }
                state.save(conn)
            });
        }
        let own = state.chats[index].own.clone();
        ensure!(entry.to == own && entry.from != own, not_open());
        if !accept {
            return self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let index = state.chat_index(chat)?;
                let app = App::AccessRefuse {
                    version: 1,
                    ask: ask.clone(),
                    to: entry.from.clone(),
                };
                let payload = answer(conn, &mut state, index, ask, &app)?;
                finish_ask(&mut state, index, ask, AskEnd::Refused);
                push(&mut state, chat, payload, Some(ask.clone()));
                state.save(conn)
            });
        }
        let gateway = own_gateway(&state, index, entry.pin.as_ref())?;
        // A grant spends one invitation: with none left, it is refused
        // now and nothing waits in the outbox.
        self.need_invitation(gateway)
            .map_err(|error| AccessFailure::CheckInvitation.wrap(error))?;
        let (Some(reply_key), Some(leaf)) =
            (&entry.reply_key, &entry.leaf)
        else {
            return Err(not_open());
        };
        self.begin_grant(gateway, ask, |_, state, right| {
            let index = state.chat_index(chat)?;
            // Nothing ended the ask since the read above.
            ensure!(
                state.outbox.len() < MAX_OUTBOX,
                ClientProblem(Problem::OutboxFull)
            );
            ensure!(is_open(&state.chats[index], ask), not_open());
            let plain = zeroize::Zeroizing::new(right.encode_bytes());
            let sealed = Blob::new(seal_grant(&plain, reply_key, leaf)?)?;
            finish_ask(state, index, ask, AskEnd::Granted);
            state.outbox.push(Outgoing {
                chat: chat.to_owned(),
                payload: Blob::new(Vec::new())?,
                purpose: Purpose::AccessGrant {
                    ask: ask.clone(),
                    gateway,
                    to: entry.from.clone(),
                    sealed,
                },
                to: None,
                record_hash: None,
                attempted: false,
                joiner: None,
            });
            Ok(())
        })
        .map_err(|error| AccessFailure::PrepareGrant.wrap(error))?;
        // The next sync sends the grant; a lost reply waits for it.
        match self.settle_grant(gateway, ask) {
            Ok(_) => Ok(()),
            Err(error) => {
                if !transient(&error) {
                    self.fail_grant(chat, ask, &error).map_err(
                        |error| AccessFailure::SaveRequest.wrap(error),
                    )?;
                }
                Err(AccessFailure::CreateAccess.wrap(error))
            }
        }
    }

    /// `MakeRight` of a grant failed for good: the grant and its right
    /// go, the ask is open again, and the chat shows the problem.
    pub(super) fn fail_grant(
        &mut self,
        chat: &str,
        ask: &Token,
        error: &anyhow::Error,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            state.outbox.retain(|item| {
                !(item.chat == chat
                    && matches!(&item.purpose,
                        Purpose::AccessGrant { ask: one, .. } if one == ask))
            });
            for entry in &mut state.gateways {
                entry.rights.retain(|made| made.ask.as_ref() != Some(ask));
            }
            let index = state.chat_index(chat)?;
            let entry = &mut state.chats[index];
            if let Some(open) = entry
                .asks
                .iter_mut()
                .find(|one| one.id == *ask && !one.offer)
            {
                open.end = None;
            }
            entry.problem =
                Some(Problem::from_error(error).unwrap_or(Problem::Invalid));
            state.save(conn)
        })
    }

    /// Ends an open own ask.
    pub fn cancel_ask(&mut self, chat: &str, ask: &Token) -> Result<()> {
        let at = now()?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(chat)?;
            tidy(&mut state.chats[index], at);
            let own = state.chats[index].own.clone();
            let mine = state.chats[index].asks.iter().any(|entry| {
                entry.id == *ask
                    && !entry.offer
                    && entry.end.is_none()
                    && entry.from == own
            });
            ensure!(mine, not_open());
            let app = App::AccessCancel { version: 1, ask: ask.clone() };
            let payload = answer(conn, &mut state, index, ask, &app)?;
            finish_ask(&mut state, index, ask, AskEnd::Cancelled);
            push(&mut state, chat, payload, Some(ask.clone()));
            state.save(conn)
        })
    }

    /// The part of a sync for asks: ends old asks, gives the rights of
    /// lost grants back, and redeems each grant that this device can
    /// open.
    pub(super) fn sync_asks(&mut self) -> Result<()> {
        let at = now()?;
        // With no ask and no right kept for one there is nothing to
        // tidy, and no save of the whole state.
        let state = self.state()?;
        let busy = state.chats.iter().any(|chat| !chat.asks.is_empty())
            || state.gateways.iter().any(|entry| {
                entry.rights.iter().any(|made| made.ask.is_some())
            });
        drop(state);
        if busy {
            self.tidy_asks(at)?;
        }
        self.redeem_grants(at)
    }

    fn tidy_asks(&mut self, at: u64) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            for chat in &mut state.chats {
                tidy(chat, at);
            }
            // A right whose grant left the outbox with no send is kept
            // for a later grant.
            let held: Vec<Token> = state
                .outbox
                .iter()
                .filter_map(|item| match &item.purpose {
                    Purpose::AccessGrant { ask, .. } => Some(ask.clone()),
                    _ => None,
                })
                .collect();
            for entry in &mut state.gateways {
                for made in &mut entry.rights {
                    if made
                        .ask
                        .as_ref()
                        .is_some_and(|ask| !held.contains(ask))
                    {
                        made.ask = None;
                    }
                }
            }
            state.save(conn)
        })
    }

    /// Redeems each grant that came to this device.
    fn redeem_grants(&mut self, at: u64) -> Result<()> {
        let state = self.state()?;
        let mut first = None;
        for chat in &state.chats {
            for ask in chat.asks.iter().filter(|ask| ask.grant.is_some()) {
                // A grant is tried until its right ends, and at most
                // until the last end that an honest grant can have.
                let last = ask.made_at.saturating_add(2 * ASK_LIFE);
                let right = open_right(&state, chat, ask)
                    .filter(|right| at < right.expires_at.min(last));
                let result = match &right {
                    Some(right) => self.redeem_right(right).map(Some),
                    None => Ok(None),
                };
                let again = result.as_ref().err().is_some_and(retry);
                let failed = right.is_none() || result.is_err();
                // A good redeem tells the person once: the line goes in
                // with the end of the grant, in one transaction. The
                // date of the first invitation is read once; a failed
                // read leaves the line without it.
                let line = match &result {
                    Ok(Some(gateway)) => {
                        let gateway = *gateway;
                        let server =
                            self.state()?.gateway(gateway)?.name.clone();
                        let invite_from = self
                            .balance(gateway)
                            .ok()
                            .filter(|_| self.delayed(gateway))
                            .map(|(_, next_at)| next_at);
                        Some(GroupEvent::Access { server, invite_from })
                    }
                    _ => None,
                };
                if !again {
                    let (chat_id, id) = (chat.id.clone(), ask.id.clone());
                    self.vault.transaction(|conn| {
                        let mut state = State::load(conn)?;
                        let index = state.chat_index(&chat_id)?;
                        if let Some(ask) = state.chats[index]
                            .asks
                            .iter_mut()
                            .find(|ask| ask.id == id)
                        {
                            ask.grant = None;
                            ask.mine = None;
                            // The asker sees that the right is lost.
                            if failed {
                                ask.end = Some(AskEnd::Unusable);
                            }
                        }
                        if let Some(line) = line.clone() {
                            state.chats[index].add_local_line(line, at);
                        }
                        state.save(conn)
                    })?;
                }
                if let (true, Err(error)) = (again, result.map(drop)) {
                    first.get_or_insert(error);
                }
            }
        }
        first.map_or(Ok(()), Err)
    }
}

/// Seals an answer record for an ask that is still open.
fn answer(
    conn: &rusqlite::Connection,
    state: &mut State,
    index: usize,
    ask: &Token,
    app: &App,
) -> Result<Blob> {
    ensure!(
        state.outbox.len() < MAX_OUTBOX,
        ClientProblem(Problem::OutboxFull)
    );
    let chat = &state.chats[index];
    ensure!(is_open(chat, ask), not_open());
    ensure!(writes(chat), "chat is not ready");
    seal(conn, chat, app)
}

fn is_open(chat: &Chat, ask: &Token) -> bool {
    chat.asks.iter().any(|entry| {
        entry.id == *ask && !entry.offer && entry.end.is_none()
    })
}

fn finish_ask(state: &mut State, index: usize, ask: &Token, end: AskEnd) {
    if let Some(entry) = state.chats[index]
        .asks
        .iter_mut()
        .find(|entry| entry.id == *ask && !entry.offer)
    {
        finish(entry, end);
    }
}

fn push(state: &mut State, chat: &str, payload: Blob, ask: Option<Token>) {
    state.outbox.push(Outgoing {
        chat: chat.to_owned(),
        payload,
        purpose: Purpose::AccessAsk { ask },
        to: None,
        record_hash: None,
        attempted: false,
        joiner: None,
    });
}

/// The own gateway of a right: the one with `pin`, or the gateway of
/// the chat.
fn own_gateway(
    state: &State,
    index: usize,
    pin: Option<&Token>,
) -> Result<GatewayId> {
    match pin {
        None => Ok(state.chats[index].gateway),
        Some(pin) => state
            .gateways
            .iter()
            .find(|entry| entry.connection.pin == *pin)
            .map(|entry| entry.id)
            .ok_or_else(|| AccessProblem::NoAccess.into()),
    }
}

/// Seals the record of the grant at `position` of the outbox and keeps
/// it there, so that each later try sends the same bytes. False when
/// the chat cannot seal now.
pub(super) fn seal_grant_item(
    conn: &rusqlite::Connection,
    position: usize,
) -> Result<bool> {
    let mut state = State::load(conn)?;
    let item = &state.outbox[position];
    let Purpose::AccessGrant { ask, to, sealed, .. } = &item.purpose
    else {
        return Ok(false);
    };
    let index = state.chat_index(&item.chat)?;
    let app = App::AccessGrant {
        version: 1,
        ask: ask.clone(),
        to: to.clone(),
        sealed: sealed.clone(),
    };
    let payload = match seal(conn, &state.chats[index], &app) {
        Ok(payload) => payload,
        Err(error) if error.is::<rusqlite::Error>() => return Err(error),
        Err(_) => return Ok(false),
    };
    state.outbox[position].payload = payload;
    state.save(conn)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::Fixed;

    fn member(byte: u8) -> MemberId {
        MemberId(Fixed([byte; 32]))
    }

    /// A ready direct chat of person 1 with peer 2.
    fn chat() -> Chat {
        let mut chat = Chat::new(member(1), Stage::Ready, 0).unwrap();
        chat.peer = Some(member(2));
        chat
    }

    fn ask_record(id: u8, to: MemberId, key: &Token) -> App {
        App::AccessAsk {
            version: 1,
            id: Fixed([id; 32]),
            to,
            pin: None,
            reply_key: key.clone(),
        }
    }

    fn right() -> AccessRight {
        AccessRight {
            endpoint: "127.0.0.1:7000".into(),
            pin: Fixed([7; 32]),
            right: Fixed([8; 32]),
            expires_at: 99,
            chat_key: im_wire::KeyId([1; 32]),
            chat_start: 1,
            invite_key: im_wire::KeyId([2; 32]),
            invite_start: 2,
        }
    }

    #[test]
    fn a_grant_opens_only_with_its_key_and_leaf() {
        let (private, public) = new_reply_key().unwrap();
        let (other, _) = new_reply_key().unwrap();
        let plain = right().encode_bytes();
        let sealed = seal_grant(&plain, &public, &member(3)).unwrap();
        let opened = open_grant(&sealed, &private.0, &member(3)).unwrap();
        assert_eq!(opened.as_slice(), plain.as_slice());
        assert!(open_grant(&sealed, &other.0, &member(3)).is_err());
        assert!(open_grant(&sealed, &private.0, &member(4)).is_err());
    }

    #[test]
    fn an_ask_to_this_person_is_kept_and_others_are_not() {
        let (_, key) = new_reply_key().unwrap();
        let mut chat = chat();
        // the peer asks this person
        let got = receive(
            &mut chat,
            &member(2),
            &member(9),
            ask_record(1, member(1), &key),
            5,
        )
        .unwrap();
        assert!(got.is_none());
        assert_eq!(chat.asks.len(), 1);
        assert_eq!(chat.asks[0].leaf, Some(member(9)));
        assert!(chat.asks[0].mine.is_none());
        // the same ID again, an ask to itself, or of a stranger: nothing
        for (id, from, to) in [(1, 2, 1), (2, 2, 2), (3, 5, 1)] {
            let record = ask_record(id, member(to), &key);
            receive(&mut chat, &member(from), &member(9), record, 5)
                .unwrap();
        }
        assert_eq!(chat.asks.len(), 1);
    }

    #[test]
    fn a_grant_for_an_ask_of_another_device_is_not_kept() {
        let (_, key) = new_reply_key().unwrap();
        let mut chat = chat();
        // another own device asked the peer
        receive(
            &mut chat,
            &member(1),
            &member(9),
            ask_record(1, member(2), &key),
            5,
        )
        .unwrap();
        let grant = |to: u8| App::AccessGrant {
            version: 1,
            ask: Fixed([1; 32]),
            to: member(to),
            sealed: Blob::new(vec![1; 40]).unwrap(),
        };
        // a grant of someone else than the asked person counts nothing
        assert!(receive(&mut chat, &member(1), &member(9), grant(1), 6)
            .unwrap()
            .is_none());
        assert!(chat.asks[0].end.is_none());
        // the grant of the asked person ends it, with no grant kept
        let ended =
            receive(&mut chat, &member(2), &member(8), grant(1), 6)
                .unwrap();
        assert_eq!(ended.map(|e| e.end), Some(AskEnd::Granted));
        assert_eq!(chat.asks[0].end, Some(AskEnd::Granted));
        assert!(chat.asks[0].grant.is_none());
        // an unknown ask: nothing
        let other = App::AccessGrant {
            version: 1,
            ask: Fixed([4; 32]),
            to: member(1),
            sealed: Blob::new(vec![1; 40]).unwrap(),
        };
        assert!(receive(&mut chat, &member(2), &member(8), other, 6)
            .unwrap()
            .is_none());
    }

    #[test]
    fn an_own_ask_keeps_its_grant_until_the_redeem() {
        let (private, public) = new_reply_key().unwrap();
        let mut chat = chat();
        chat.asks.push(Ask {
            id: Fixed([1; 32]),
            from: member(1),
            to: member(2),
            pin: None,
            made_at: 5,
            mine: Some(AskSecret(private)),
            end: None,
            reply_key: Some(public),
            leaf: Some(member(1)),
            offer: false,
            grant: None,
            seq: None,
        });
        let grant = App::AccessGrant {
            version: 1,
            ask: Fixed([1; 32]),
            to: member(1),
            sealed: Blob::new(vec![1; 40]).unwrap(),
        };
        receive(&mut chat, &member(2), &member(8), grant, 6).unwrap();
        assert_eq!(chat.asks[0].end, Some(AskEnd::Granted));
        assert!(
            chat.asks[0].grant.is_some() && chat.asks[0].mine.is_some()
        );
        // a refuse after the grant changes nothing
        let refuse = App::AccessRefuse {
            version: 1,
            ask: Fixed([1; 32]),
            to: member(1),
        };
        receive(&mut chat, &member(2), &member(8), refuse, 7).unwrap();
        assert_eq!(chat.asks[0].end, Some(AskEnd::Granted));
    }

    #[test]
    fn an_ask_ends_by_time_and_by_a_leave() {
        let (_, key) = new_reply_key().unwrap();
        let mut chat = chat();
        receive(
            &mut chat,
            &member(2),
            &member(9),
            ask_record(1, member(1), &key),
            5,
        )
        .unwrap();
        tidy(&mut chat, 5 + ASK_LIFE - 1);
        assert!(chat.asks[0].end.is_none());
        tidy(&mut chat, 5 + ASK_LIFE);
        assert_eq!(chat.asks[0].end, Some(AskEnd::Expired));
        receive(
            &mut chat,
            &member(2),
            &member(9),
            ask_record(2, member(1), &key),
            9,
        )
        .unwrap();
        chat.stage = Stage::Closed;
        tidy(&mut chat, 10);
        assert_eq!(chat.asks[1].end, Some(AskEnd::Left));
    }

    #[test]
    fn an_old_chat_loads_with_no_asks_and_an_ask_round_trips() {
        let (private, public) = new_reply_key().unwrap();
        let mut chat = chat();
        let mut value = serde_json::to_value(&chat).unwrap();
        value.as_object_mut().unwrap().remove("asks");
        let old: Chat = serde_json::from_value(value).unwrap();
        assert!(old.asks.is_empty());
        chat.asks.push(Ask {
            id: Fixed([1; 32]),
            from: member(1),
            to: member(2),
            pin: Some(Fixed([3; 32])),
            made_at: 5,
            mine: Some(AskSecret(private)),
            end: Some(AskEnd::Granted),
            reply_key: Some(public),
            leaf: None,
            offer: false,
            grant: None,
            seq: None,
        });
        let text = serde_json::to_string(&chat).unwrap();
        let back: Chat = serde_json::from_str(&text).unwrap();
        assert_eq!(back.asks[0].end, Some(AskEnd::Granted));
        assert!(back.asks[0].mine.is_some());
        // an old outbox item and an old right load
        let item: Outgoing = serde_json::from_value(serde_json::json!({
            "chat": "c",
            "payload": "",
            "purpose": {"kind": "caps"},
        }))
        .unwrap();
        assert!(matches!(item.purpose, Purpose::Caps));
    }

    #[test]
    fn a_flood_of_asks_keeps_the_own_ask_and_a_waiting_grant() {
        let (private, public) = new_reply_key().unwrap();
        let mut chat = chat();
        let own = |id: u8, grant: Option<Blob>| Ask {
            id: Fixed([id; 32]),
            from: member(1),
            to: member(2),
            pin: None,
            made_at: 1,
            mine: Some(AskSecret(private.clone())),
            end: grant.as_ref().map(|_| AskEnd::Granted),
            reply_key: Some(public.clone()),
            leaf: None,
            offer: false,
            grant,
            seq: None,
        };
        chat.asks.push(own(200, Some(Blob::new(vec![1; 40]).unwrap())));
        chat.asks.push(own(201, None));
        // the peer may hold one open ask: a second one is skipped
        receive(
            &mut chat,
            &member(2),
            &member(9),
            ask_record(1, member(1), &public),
            5,
        )
        .unwrap();
        receive(
            &mut chat,
            &member(2),
            &member(9),
            ask_record(2, member(1), &public),
            5,
        )
        .unwrap();
        assert_eq!(chat.asks.len(), 3);
        // ask, cancel, ask again: many times
        for id in 3..120u8 {
            let cancel = App::AccessCancel {
                version: 1,
                ask: chat.asks.last().unwrap().id.clone(),
            };
            receive(&mut chat, &member(2), &member(9), cancel, 6).unwrap();
            receive(
                &mut chat,
                &member(2),
                &member(9),
                ask_record(id, member(1), &public),
                6,
            )
            .unwrap();
        }
        assert_eq!(chat.asks.len(), MAX_ASKS);
        assert!(chat.asks.iter().any(|ask| ask.id == Fixed([200; 32])));
        assert!(chat.asks.iter().any(|ask| ask.id == Fixed([201; 32])));
        assert!(chat.asks.iter().any(|ask| ask.id == Fixed([119; 32])));
    }

    #[test]
    fn a_new_ask_after_an_unseen_expiry_is_kept() {
        let (_, key) = new_reply_key().unwrap();
        let mut chat = chat();
        let first = ask_record(1, member(1), &key);
        receive(&mut chat, &member(2), &member(9), first, 5).unwrap();
        // no sync ran between: the first ask is still open here
        assert!(chat.asks[0].end.is_none());
        let second = ask_record(2, member(1), &key);
        receive(&mut chat, &member(2), &member(9), second, 5 + ASK_LIFE)
            .unwrap();
        assert_eq!(chat.asks.len(), 2);
        assert_eq!(chat.asks[0].end, Some(AskEnd::Expired));
        assert!(chat.asks[1].end.is_none());
        // before the end, a second ask of the same person is skipped
        let third = ask_record(3, member(1), &key);
        receive(&mut chat, &member(2), &member(9), third, 6 + ASK_LIFE)
            .unwrap();
        assert_eq!(chat.asks.len(), 2);
    }

    #[test]
    fn an_own_ask_takes_the_time_of_its_record() {
        let (private, public) = new_reply_key().unwrap();
        let mut chat = chat();
        chat.asks.push(Ask {
            id: Fixed([1; 32]),
            from: member(1),
            to: member(2),
            pin: None,
            made_at: 1000,
            mine: Some(AskSecret(private)),
            end: None,
            reply_key: Some(public),
            leaf: None,
            offer: false,
            grant: None,
            seq: None,
        });
        sent(&mut chat, &Fixed([1; 32]), 7);
        own_record(&mut chat, 6, 5);
        assert_eq!(chat.asks[0].made_at, 1000);
        own_record(&mut chat, 7, 990);
        assert_eq!(chat.asks[0].made_at, 990);
        assert_eq!(chat.asks[0].seq, None);
    }

    #[test]
    fn an_old_client_skips_the_access_records() {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        #[allow(dead_code)]
        enum OldApp {
            Caps { version: u16, caps: Vec<String> },
        }
        let record = serde_json::to_vec(&App::AccessCancel {
            version: 1,
            ask: Fixed([1; 32]),
        })
        .unwrap();
        assert!(serde_json::from_slice::<OldApp>(&record).is_err());
        assert!(decode(&record).is_ok());
    }
}
